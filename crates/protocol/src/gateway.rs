//! Frames and close codes of the WebSocket at `/gateway?v=1`.
//!
//! Every frame is `{ "op": "<name>", "seq": <number or null>, "d": { ... } }`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::{CurrentUser, Secret, ServerWithChannels};

/// A frame the client sends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct ClientFrame {
    /// Always null: only the gateway numbers its frames.
    pub seq: Option<u64>,
    #[serde(flatten)]
    pub op: ClientOp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "op", content = "d", rename_all = "SCREAMING_SNAKE_CASE")]
#[ts(export, export_to = "index.ts")]
pub enum ClientOp {
    /// Starts a gateway session.
    Identify {
        /// An access token.
        token: Secret,
    },
    /// Asks for the events missed since `last_seq`.
    Resume {
        /// An access token.
        token: Secret,
        gateway_session_id: Uuid,
        last_seq: u64,
    },
    /// Keeps the connection open.
    Heartbeat {
        /// The last `seq` the client received.
        last_seq: u64,
    },
}

/// A frame the gateway sends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct GatewayFrame {
    /// Counts the events of a gateway session, starting with `READY` at 1. Null on `HELLO`,
    /// `INVALID_SESSION` and `HEARTBEAT_ACK`, which a resume never replays.
    pub seq: Option<u64>,
    #[serde(flatten)]
    pub op: GatewayOp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "op", content = "d", rename_all = "SCREAMING_SNAKE_CASE")]
#[ts(export, export_to = "index.ts")]
pub enum GatewayOp {
    /// The first frame on every connection.
    Hello {
        heartbeat_interval_ms: u32,
    },
    /// Answers `IDENTIFY` with everything needed to draw the main layout.
    Ready {
        gateway_session_id: Uuid,
        user: CurrentUser,
        servers: Vec<ServerWithChannels>,
    },
    /// The gateway session cannot be resumed. Identify again on the same connection.
    InvalidSession {},
    HeartbeatAck {},
}

/// Why the gateway closed the connection. Codes are stable: never renumber or reuse one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, TS)]
#[ts(export, export_to = "index.ts", repr(enum))]
#[repr(u16)]
pub enum CloseCode {
    /// A frame was malformed or too large.
    BadFrame = 4000,
    /// The client did not identify in time, or sent a frame that needs a gateway session first.
    NotIdentified = 4001,
    /// The access token is invalid or expired, or its session has ended.
    BadToken = 4002,
    /// The client identified twice.
    AlreadyIdentified = 4003,
    /// No heartbeat arrived in time.
    HeartbeatTimeout = 4004,
}

impl From<CloseCode> for u16 {
    fn from(code: CloseCode) -> Self {
        code as u16
    }
}
