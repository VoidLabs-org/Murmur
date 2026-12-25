use std::{
    collections::{BTreeMap, HashSet},
    convert::Infallible,
    sync::Arc,
    time::Duration,
};

use anyhow::anyhow;
use axum::{
    extract::{
        Query, State, WebSocketUpgrade,
        rejection::QueryRejection,
        ws::{CloseFrame, Message, WebSocket, close_code, rejection::WebSocketUpgradeRejection},
    },
    response::Response,
};
use murmur_common::{
    error::ApiError,
    events::{Listener, Topic},
};
use murmur_db::{
    PgPool,
    permissions::{ChannelPermissions, ServerRole},
    servers, users,
};
use murmur_protocol::{
    ClientFrame, ClientOp, CloseCode, ErrorCode, GatewayFrame, GatewayOp, Secret,
};
use serde::Deserialize;
use tokio::time::{Instant, timeout, timeout_at};
use uuid::Uuid;

use crate::AppState;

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
        .on_upgrade(async move |socket| run(socket, &state).await))
}

async fn run(mut socket: WebSocket, state: &AppState) {
    let Err(end) = serve(&mut socket, state).await;
    let (code, reason) = match end {
        End::ClientLeft => return,
        // The name, for a person reading the client's logs.
        End::Close(code) => (code.into(), format!("{code:?}")),
        End::Failed(error) => {
            tracing::error!("connection failed: {error:#}");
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
    /// Something failed on our side.
    Failed(anyhow::Error),
}

impl From<murmur_db::Error> for End {
    fn from(error: murmur_db::Error) -> Self {
        Self::Failed(error.into())
    }
}

/// Takes the client through the whole protocol until the connection has to end.
async fn serve(socket: &mut WebSocket, state: &AppState) -> Result<Infallible, End> {
    let settings = &state.settings;
    let identified = greet(socket, settings.heartbeat_interval);
    // One deadline for everything before identifying, so that no frame can extend it.
    let token = timeout(settings.identify_timeout, identified)
        .await
        .unwrap_or(Err(End::Close(CloseCode::NotIdentified)))?;
    // Checked only here, so a token that expires or a logout later does not close the connection.
    // The socket is not read meanwhile, so a stalled database must not hold the connection.
    let (ready, user_id, mut events) =
        timeout(settings.ready_timeout, prepare_ready(state, &token))
            .await
            .unwrap_or_else(|_| Err(End::Failed(anyhow!("preparing READY took too long"))))?;
    drop(token);

    let mut deadline = Instant::now() + settings.heartbeat_timeout;
    // `READY` is the first event of the gateway session.
    let mut seq = 1;
    before(deadline, send(socket, Some(seq), ready)).await?;
    loop {
        let heartbeat =
            pass_on_events_until_heartbeat(socket, &state.db, user_id, &mut events, &mut seq);
        before(deadline, heartbeat).await?;
        deadline = Instant::now() + settings.heartbeat_timeout;
    }
}

/// Ends the connection if `step` is not done when the next heartbeat is due.
///
/// Sending counts too, so a client that does not read cannot keep its connection open.
async fn before<T>(
    deadline: Instant,
    step: impl Future<Output = Result<T, End>>,
) -> Result<T, End> {
    timeout_at(deadline, step)
        .await
        .unwrap_or(Err(End::Close(CloseCode::HeartbeatTimeout)))
}

/// Says hello, then waits for the client to identify. Returns its access token, unchecked.
async fn greet(socket: &mut WebSocket, heartbeat_interval: Duration) -> Result<Secret, End> {
    let hello = GatewayOp::Hello {
        heartbeat_interval_ms: heartbeat_interval
            .as_millis()
            .try_into()
            .unwrap_or(u32::MAX),
    };
    send(socket, None, hello).await?;
    loop {
        match receive(socket).await? {
            ClientOp::Identify { token } => return Ok(token),
            // No gateway session outlives its connection yet.
            ClientOp::Resume { .. } => send(socket, None, GatewayOp::InvalidSession {}).await?,
            ClientOp::Heartbeat { .. }
            | ClientOp::Typing { .. }
            | ClientOp::PresenceUpdate { .. } => {
                return Err(End::Close(CloseCode::NotIdentified));
            }
        }
    }
}

/// Checks an access token and its session, then collects what its user needs to start. The listener
/// holds every event since before that was read, so that none is lost before `READY` is sent.
/// Also returns the user's ID.
async fn prepare_ready(
    state: &AppState,
    token: &Secret,
) -> Result<(GatewayOp, Uuid, Listener), End> {
    let access = state
        .access_tokens
        .check(token.expose())
        .ok_or(End::Close(CloseCode::BadToken))?;
    let mut events = state.events.listen();
    let mut topics = readable_topics(&state.db, access.user_id).await?;
    loop {
        // Before reading anything that `READY` holds. An event that comes in between is then sent
        // after it, instead of being lost.
        events.follow(topics.clone()).await.map_err(End::Failed)?;
        let user = users::find_by_session(&state.db, access.user_id, access.session_id)
            .await?
            // A token can outlive its session and its account.
            .ok_or(End::Close(CloseCode::BadToken))?;
        let servers = servers::list_with_channels_for_member(&state.db, user.id).await?;
        let topics_now = readable_topics(&state.db, user.id).await?;
        if topics_now == topics {
            let user_id = user.id;
            let ready = GatewayOp::Ready {
                gateway_session_id: Uuid::now_v7(),
                user,
                servers,
            };
            return Ok((ready, user_id, events));
        }
        // The user's channels changed meanwhile, so `READY` could hold one that is not followed.
        topics = topics_now;
    }
}

/// Returns what the user may receive events about: their own, their servers, and the channels they
/// can read.
async fn readable_topics(db: &PgPool, user_id: Uuid) -> murmur_db::Result<HashSet<Topic>> {
    let servers = ServerRole::servers_of(db, user_id).await?;
    let channels = ChannelPermissions::readable_channels(db, user_id).await?;
    let mut topics: HashSet<_> = channels.into_iter().map(Topic::Channel).collect();
    topics.extend(servers.into_iter().map(Topic::Server));
    topics.insert(Topic::User(user_id));
    Ok(topics)
}

/// Sends events until the next heartbeat, then acknowledges it. `seq` is the last one used.
async fn pass_on_events_until_heartbeat(
    socket: &mut WebSocket,
    db: &PgPool,
    user_id: Uuid,
    events: &mut Listener,
    seq: &mut u64,
) -> Result<(), End> {
    loop {
        // Neither loses anything when the other one is first.
        let received = tokio::select! {
            op = receive(socket) => op?,
            event = events.next() => {
                let mut event =
                    event.ok_or_else(|| End::Failed(anyhow!("live events were lost")))?;
                // Follow what the user can read now, before the client hears of the change.
                // Messages sent between the commit and now are only in the history.
                match &event {
                    // The user created or joined a server. The database decides which channels
                    // to follow, not the event.
                    GatewayOp::ServerCreate(_) => {
                        let topics = readable_topics(db, user_id).await?;
                        events.follow(topics).await.map_err(End::Failed)?;
                    }
                    // Only this channel changes, so only it is checked. Every member of a big
                    // server hears of it at once, and reading all their channels again would
                    // flood the database.
                    GatewayOp::ChannelCreate { channel, .. } => {
                        let readable = ChannelPermissions::find(db, channel.id, user_id)
                            .await?
                            .is_some_and(ChannelPermissions::can_read_messages);
                        if readable {
                            let mut topics = events.topics().clone();
                            topics.insert(Topic::Channel(channel.id));
                            events.follow(topics).await.map_err(End::Failed)?;
                        }
                    }
                    GatewayOp::ChannelDelete { channel_id, .. } => {
                        let mut topics = events.topics().clone();
                        if topics.remove(&Topic::Channel(*channel_id)) {
                            events.follow(topics).await.map_err(End::Failed)?;
                        }
                    }
                    _ => {}
                }
                if let GatewayOp::ServerCreate(server) = &event {
                    // Its channels may have changed after the event was published and before this
                    // connection followed the server. Read them again, now that no change can be
                    // missed. A later event may then repeat a change that this already holds.
                    let mut connection = db.acquire().await?;
                    let fresh = servers::find_with_channels(&mut connection, server.server.id);
                    if let Some(fresh) = fresh.await? {
                        event = GatewayOp::ServerCreate(fresh);
                    }
                }
                *seq += 1;
                send(socket, Some(*seq), event).await?;
                continue;
            }
        };
        match received {
            ClientOp::Heartbeat { .. } => {
                return send(socket, None, GatewayOp::HeartbeatAck {}).await;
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

/// Sends a frame. Only an event of a gateway session has a `seq`.
async fn send(socket: &mut WebSocket, seq: Option<u64>, op: GatewayOp) -> Result<(), End> {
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
