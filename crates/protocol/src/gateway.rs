//! Frames and close codes of the WebSocket at `/gateway?v=1`.
//!
//! Every frame is `{ "op": "<name>", "seq": <number or null>, "d": { ... } }`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::{CurrentUser, Secret, ServerWithChannels};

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
    Identify {
        /// An access token.
        token: Secret,
    },
    Resume {
        token: Secret,
        gateway_session_id: Uuid,
        last_seq: u64,
    },
    Heartbeat {
        last_seq: u64,
    },
}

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
    Hello {
        heartbeat_interval_ms: u32,
    },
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
    AlreadyIdentified = 4003,
    HeartbeatTimeout = 4004,
}

impl From<CloseCode> for u16 {
    fn from(code: CloseCode) -> Self {
        code as u16
    }
}
