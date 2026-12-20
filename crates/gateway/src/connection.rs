use std::{collections::BTreeMap, sync::Arc, time::Duration};

use axum::{
    Error,
    extract::{
        Query, State, WebSocketUpgrade,
        rejection::QueryRejection,
        ws::{CloseFrame, Message, WebSocket, rejection::WebSocketUpgradeRejection},
    },
    response::Response,
};
use murmur_common::error::ApiError;
use murmur_protocol::{ClientFrame, ClientOp, CloseCode, ErrorCode, GatewayFrame, GatewayOp};
use serde::Deserialize;
use tokio::time::timeout;

use crate::Settings;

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
    State(settings): State<Arc<Settings>>,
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
        .on_upgrade(async move |socket| run(socket, &settings).await))
}

async fn run(mut socket: WebSocket, settings: &Settings) {
    let greeted = greet(&mut socket, settings.heartbeat_interval);
    // One deadline for everything before identifying, so that no frame can extend it.
    let end = timeout(settings.identify_timeout, greeted)
        .await
        .unwrap_or(End::Close(CloseCode::NotIdentified));
    if let End::Close(code) = end {
        // A client that does not read must not keep its connection open.
        let _ = timeout(CLOSE_LIMIT, close(socket, code)).await;
    }
}

/// Why a connection ends.
enum End {
    /// The client closed it, or it broke.
    ClientLeft,
    Close(CloseCode),
}

/// Says hello, then answers the client until the connection has to end.
async fn greet(socket: &mut WebSocket, heartbeat_interval: Duration) -> End {
    let hello = GatewayOp::Hello {
        heartbeat_interval_ms: heartbeat_interval
            .as_millis()
            .try_into()
            .unwrap_or(u32::MAX),
    };
    if send(socket, hello).await.is_err() {
        return End::ClientLeft;
    }
    loop {
        let op = match receive(socket).await {
            Ok(op) => op,
            Err(end) => return end,
        };
        match op {
            // Not supported until #15, so the client still counts as not identified.
            ClientOp::Identify { .. } => {}
            // No gateway session outlives its connection yet.
            ClientOp::Resume { .. } => {
                if send(socket, GatewayOp::InvalidSession {}).await.is_err() {
                    return End::ClientLeft;
                }
            }
            ClientOp::Heartbeat { .. } => return End::Close(CloseCode::NotIdentified),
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

/// Sends a frame that is not an event, so it has no number.
async fn send(socket: &mut WebSocket, op: GatewayOp) -> Result<(), Error> {
    let frame = serde_json::to_string(&GatewayFrame { seq: None, op }).map_err(Error::new)?;
    socket.send(Message::text(frame)).await
}

/// Sends the close code, then keeps the connection open until the client has answered.
///
/// Dropping it while the client is still sending can make the client lose the code.
async fn close(mut socket: WebSocket, code: CloseCode) {
    let frame = CloseFrame {
        code: code.into(),
        // The name, for a person reading the client's logs.
        reason: format!("{code:?}").into(),
    };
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
