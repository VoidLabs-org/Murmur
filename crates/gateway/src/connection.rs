use std::{collections::BTreeMap, convert::Infallible, future::ready, sync::Arc, time::Duration};

use anyhow::anyhow;
use axum::{
    extract::{
        Query, State, WebSocketUpgrade,
        rejection::QueryRejection,
        ws::{CloseFrame, Message, WebSocket, close_code, rejection::WebSocketUpgradeRejection},
    },
    response::Response,
};
use murmur_auth::AccessClaims;
use murmur_common::{error::ApiError, events::EventsLost};
use murmur_db::{PgPool, servers, users};
use murmur_protocol::{
    ClientFrame, ClientOp, CloseCode, CurrentUser, ErrorCode, GatewayFrame, GatewayOp, Secret,
};
use serde::Deserialize;
use tokio::time::{Instant, timeout, timeout_at};
use uuid::Uuid;

use crate::{
    AppState,
    gateway_session::{self, Events, GatewaySession, READY_SEQ, readable_topics},
};

const PROTOCOL_VERSION: &str = "1";
const MAX_FRAME_BYTES: usize = 16 * 1024;

/// Every open connection holds a buffer of this size. The library's default is 128 KiB, and most
/// connections are idle. A larger frame is read in several steps.
const READ_BUFFER_BYTES: usize = 4 * 1024;

/// How long a client may take to receive the close code before the connection is dropped.
const CLOSE_LIMIT: Duration = Duration::from_secs(1);

#[derive(Deserialize)]
pub struct ConnectQuery {
    v: Option<String>,
}

/// Opens a WebSocket for a client that speaks a supported version of the protocol.
pub async fn connect(
    State(state): State<Arc<AppState>>,
    query: Result<Query<ConnectQuery>, QueryRejection>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response, ApiError> {
    let version = query.ok().and_then(|Query(query)| query.v);
    if version.as_deref() != Some(PROTOCOL_VERSION) {
        return Err(ApiError::validation_failed(BTreeMap::from([(
            "v".to_owned(),
            format!("Use version {PROTOCOL_VERSION}."),
        )])));
    }
    let upgrade = upgrade.map_err(|rejection| {
        ApiError::new(
            rejection.status(),
            ErrorCode::ValidationFailed,
            "Connect to this address with a WebSocket.",
        )
    })?;
    Ok(upgrade
        .read_buffer_size(READ_BUFFER_BYTES)
        .max_frame_size(MAX_FRAME_BYTES)
        // A message can be split over several WebSocket frames.
        .max_message_size(MAX_FRAME_BYTES)
        .on_upgrade(move |socket| run(socket, state)))
}

async fn run(mut socket: WebSocket, state: Arc<AppState>) {
    let end = match start(&mut socket, &state).await {
        Ok((session, last_seq)) => serve(&mut socket, state, session, last_seq).await,
        Err(end) => end,
    };
    let (code, reason) = match end {
        End::ClientLeft => return,
        // The name, for a person reading the client's logs.
        End::Close(code) => (code.into(), format!("{code:?}")),
        End::Resumed => (close_code::NORMAL, "Resumed".to_owned()),
        End::Failed(error) => {
            if !error.is::<EventsLost>() {
                tracing::error!("connection failed: {error:#}");
            }
            (close_code::ERROR, "InternalError".to_owned())
        }
    };
    let frame = CloseFrame {
        code,
        reason: reason.into(),
    };
    // A client that does not read must not keep its connection open.
    let _ = timeout(CLOSE_LIMIT, close(socket, frame)).await;
}

/// Why a connection ends.
enum End {
    /// The client closed it, or it broke.
    ClientLeft,
    Close(CloseCode),
    /// Another connection resumed the gateway session.
    Resumed,
    /// Something failed on our side.
    Failed(anyhow::Error),
}

impl From<EventsLost> for End {
    fn from(error: EventsLost) -> Self {
        Self::Failed(error.into())
    }
}

impl From<murmur_db::Error> for End {
    fn from(error: murmur_db::Error) -> Self {
        Self::Failed(error.into())
    }
}

/// Says hello, then starts or resumes a gateway session. Also returns the `seq` of the last event
/// that the client has.
async fn start(socket: &mut WebSocket, state: &AppState) -> Result<(GatewaySession, u64), End> {
    let settings = &state.settings;
    // One deadline for every frame before identifying, so that none can extend it.
    let deadline = Instant::now() + settings.identify_timeout;
    let hello = GatewayOp::Hello {
        heartbeat_interval_ms: settings
            .heartbeat_interval
            .as_millis()
            .try_into()
            .unwrap_or(u32::MAX),
    };
    before(
        deadline,
        CloseCode::NotIdentified,
        send(socket, None, &hello),
    )
    .await?;
    loop {
        // The access token is checked only here, so one that expires or a logout later does not
        // close the connection. The socket is not read meanwhile, so a stalled database must not
        // hold the connection.
        match before(deadline, CloseCode::NotIdentified, receive(socket)).await? {
            ClientOp::Identify { token } => {
                let prepared = timeout(settings.ready_timeout, prepare_ready(state, &token));
                let (ready, session) = prepared.await.unwrap_or_else(|_| {
                    Err(End::Failed(anyhow!("preparing READY took too long")))
                })?;
                // Until the client has `READY`, it cannot resume, so nothing is kept if this fails.
                let deadline = Instant::now() + settings.heartbeat_timeout;
                let sent = send_unless_too_slow(socket, Some(READY_SEQ), &ready, &session.events);
                before(deadline, CloseCode::HeartbeatTimeout, sent).await?;
                return Ok((session, READY_SEQ));
            }
            ClientOp::Resume {
                token,
                gateway_session_id,
                last_seq,
            } => {
                let resumed = timeout(
                    settings.ready_timeout,
                    resume(state, &token, gateway_session_id, last_seq),
                );
                let resumed = resumed
                    .await
                    .unwrap_or_else(|_| Err(End::Failed(anyhow!("resuming took too long"))))?;
                if let Some(session) = resumed {
                    return Ok((session, last_seq));
                }
                let refusal = send(socket, None, &GatewayOp::InvalidSession {});
                before(deadline, CloseCode::NotIdentified, refusal).await?;
            }
            ClientOp::Heartbeat { .. }
            | ClientOp::Typing { .. }
            | ClientOp::PresenceUpdate { .. } => {
                return Err(End::Close(CloseCode::NotIdentified));
            }
        }
    }
}

/// Closes the connection with this code if `step` is not done in time.
///
/// Sending counts too, so a client that does not read cannot keep its connection open.
async fn before<T>(
    deadline: Instant,
    code: CloseCode,
    step: impl Future<Output = Result<T, End>>,
) -> Result<T, End> {
    timeout_at(deadline, step)
        .await
        .unwrap_or(Err(End::Close(code)))
}

/// Checks an access token and its session, then collects what its user needs to start. The gateway
/// session holds every event since before that was read, so that none is lost before `READY` is
/// sent.
async fn prepare_ready(
    state: &AppState,
    token: &Secret,
) -> Result<(GatewayOp, GatewaySession), End> {
    let access = state
        .access_tokens
        .check(token.expose())
        .ok_or(End::Close(CloseCode::BadToken))?;
    let mut listener = state.events.listen();
    let mut topics = readable_topics(&state.db, access.user_id).await?;
    loop {
        // Before reading anything that `READY` holds. An event that comes in between is then sent
        // after it, instead of being lost.
        listener.follow(topics.clone()).await?;
        let user = find_user(state, access).await?;
        let servers = servers::list_with_channels_for_member(&state.db, user.id).await?;
        let topics_now = readable_topics(&state.db, user.id).await?;
        if topics_now == topics {
            let id = Uuid::now_v7();
            let mut events = Events::new(user.id, listener, &state.settings);
            // The client is not to blame for what arrived meanwhile, so replay it after `READY`.
            events
                .record_waiting(&state.db)
                .await
                .map_err(End::Failed)?;
            if !events.can_resume_after(READY_SEQ) {
                return Err(End::Failed(anyhow!(
                    "too many events arrived while preparing READY"
                )));
            }
            let session = state
                .gateway_sessions
                .register(id, access.session_id, events);
            let ready = GatewayOp::Ready {
                gateway_session_id: id,
                user,
                servers,
            };
            return Ok((ready, session));
        }
        // The user's channels changed meanwhile, so `READY` could hold one that is not followed.
        topics = topics_now;
    }
}

/// Takes over a gateway session. Returns `None` if the client has to identify again.
async fn resume(
    state: &AppState,
    token: &Secret,
    id: Uuid,
    last_seq: u64,
) -> Result<Option<GatewaySession>, End> {
    let sessions = &state.gateway_sessions;
    let Some(started_by) = sessions.started_by(id) else {
        return Ok(None);
    };
    let access = state
        .access_tokens
        .check(token.expose())
        .ok_or(End::Close(CloseCode::BadToken))?;
    // Before taking it, so that nobody can end the connection of another session.
    if access.session_id != started_by {
        return Ok(None);
    }
    find_user(state, access).await?;
    let Some(mut gateway_session) = sessions.take(id).await else {
        return Ok(None);
    };
    let events = &mut gateway_session.events;
    // What arrived before now was missed, so it belongs to the replay. Otherwise it could make the
    // new connection count as too slow at once.
    events
        .record_waiting(&state.db)
        .await
        .map_err(End::Failed)?;
    if !events.can_resume_after(last_seq) {
        // Its client can only start again, so forget it.
        return Ok(None);
    }
    events.confirm(last_seq);
    events.check_access(&state.db).await.map_err(End::Failed)?;
    Ok(Some(gateway_session))
}

/// Finds the user of a session, which must not have ended. A token can outlive its session and its
/// account.
async fn find_user(state: &AppState, access: AccessClaims) -> Result<CurrentUser, End> {
    users::find_by_session(&state.db, access.user_id, access.session_id)
        .await?
        .ok_or(End::Close(CloseCode::BadToken))
}

/// Serves the client until the connection has to end, then keeps the gateway session for a resume.
/// `last_seq` is the last event that the client has.
async fn serve(
    socket: &mut WebSocket,
    state: Arc<AppState>,
    mut session: GatewaySession,
    last_seq: u64,
) -> End {
    let end = tokio::select! {
        Err(end) = pass_on_events(socket, &state, &mut session.events, last_seq) => end,
        // Even while this connection is stuck, because the client may have left it long ago.
        Some(handover) = session.handovers.recv() => {
            if let Err(kept) = handover.send(session) {
                // Whoever asked has given up. A frame may be half sent here, so only a new
                // connection can carry on.
                tokio::spawn(gateway_session::keep(state, kept));
            }
            return End::Resumed;
        }
    };
    // After a failure on our side events may be missing, so the client has to start again.
    if !matches!(end, End::Failed(_)) {
        // In a task of its own, so that closing the connection does not delay a resume.
        tokio::spawn(gateway_session::keep(state, session));
    }
    end
}

/// Sends every event after `last_seq`, as long as heartbeats arrive in time.
async fn pass_on_events(
    socket: &mut WebSocket,
    state: &AppState,
    events: &mut Events,
    mut last_seq: u64,
) -> Result<Infallible, End> {
    loop {
        let deadline = Instant::now() + state.settings.heartbeat_timeout;
        let heartbeat = pass_on_events_until_heartbeat(socket, &state.db, events, &mut last_seq);
        before(deadline, CloseCode::HeartbeatTimeout, heartbeat).await?;
    }
}

/// Sends events until the next heartbeat, then acknowledges it. `last_seq` is the last one sent.
async fn pass_on_events_until_heartbeat(
    socket: &mut WebSocket,
    db: &PgPool,
    events: &mut Events,
    last_seq: &mut u64,
) -> Result<(), End> {
    loop {
        // After a resume these are the missed events. New ones are recorded only once they are sent.
        let unsent = events.after(*last_seq);
        // Dropping any of these futures loses nothing.
        let received = tokio::select! {
            // The client's frames go first, so that a long replay does not hold up its heartbeats.
            biased;
            op = receive(socket) => op?,
            Some((seq, op)) = ready(unsent) => {
                send_unless_too_slow(socket, Some(seq), &op, events).await?;
                *last_seq = seq;
                continue;
            }
            waited = events.wait() => {
                waited?;
                events.record(db).await.map_err(End::Failed)?;
                continue;
            }
        };
        match received {
            ClientOp::Heartbeat {
                last_seq: confirmed,
            } => {
                // Never more than was sent, or the rest of a replay would be lost.
                events.confirm(confirmed.min(*last_seq));
                let ack = GatewayOp::HeartbeatAck {};
                return send_unless_too_slow(socket, None, &ack, events).await;
            }
            // Nobody is told about these yet. They do not count as a heartbeat.
            ClientOp::Typing { .. } | ClientOp::PresenceUpdate { .. } => {}
            // Both start a gateway session, and this connection already has one.
            ClientOp::Identify { .. } | ClientOp::Resume { .. } => {
                return Err(End::Close(CloseCode::AlreadyIdentified));
            }
        }
    }
}

/// Waits for the client's next frame.
async fn receive(socket: &mut WebSocket) -> Result<ClientOp, End> {
    loop {
        match socket.recv().await {
            Some(Ok(Message::Text(text))) => {
                // The parse error can quote the frame, which may hold a token, so it is dropped.
                return serde_json::from_str::<ClientFrame>(&text)
                    .map(|frame| frame.op)
                    .map_err(|_| End::Close(CloseCode::BadFrame));
            }
            // The socket answers pings and closes itself, on the next read.
            Some(Ok(Message::Ping(_) | Message::Pong(_) | Message::Close(_))) => {}
            // An error is a frame that is too large or breaks the WebSocket protocol, or a broken
            // connection, where sending the close code does nothing.
            Some(Ok(Message::Binary(_)) | Err(_)) => return Err(End::Close(CloseCode::BadFrame)),
            None => return Err(End::ClientLeft),
        }
    }
}

/// Sends a frame, unless too many new events are waiting before the client has taken it in. Missed
/// events that are being replayed do not count.
async fn send_unless_too_slow(
    socket: &mut WebSocket,
    seq: Option<u64>,
    op: &GatewayOp,
    events: &Events,
) -> Result<(), End> {
    tokio::select! {
        // A client that takes the frame at once is not slow, however many events are waiting.
        biased;
        sent = send(socket, seq, op) => sent,
        () = events.wait_until_too_many() => Err(End::Close(CloseCode::TooSlow)),
    }
}

/// Sends a frame. Only an event of a gateway session has a `seq`.
async fn send(socket: &mut WebSocket, seq: Option<u64>, op: &GatewayOp) -> Result<(), End> {
    let op = op.clone();
    let frame = serde_json::to_string(&GatewayFrame { seq, op })
        .map_err(|error| End::Failed(error.into()))?;
    let sent = socket.send(Message::text(frame)).await;
    sent.map_err(|_| End::ClientLeft)
}

/// Sends the close code, then keeps the connection open until the client has answered.
///
/// Dropping it while the client is still sending can make the client lose the code.
async fn close(mut socket: WebSocket, frame: CloseFrame) {
    if socket.send(Message::Close(Some(frame))).await.is_err() {
        return;
    }
    while let Some(Ok(message)) = socket.recv().await {
        if matches!(message, Message::Close(_)) {
            return;
        }
    }
    // After a frame that is too large, the socket can no longer be read, so the client's answer
    // never shows. The caller's time limit ends the wait.
    std::future::pending::<()>().await;
}
