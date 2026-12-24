//! Frames and close codes of the WebSocket at `/gateway?v=1`.
//!
//! Every frame is `{ "op": "<name>", "seq": <number or null>, "d": { ... } }`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::{
    Channel, CurrentUser, Member, Message, Presence, Secret, Server, ServerWithChannels, User,
};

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
    Typing {
        channel_id: Uuid,
    },
    PresenceUpdate {
        presence: ActivePresence,
    },
}

/// What a client can say about its user. Only the gateway decides that someone is offline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export, export_to = "index.ts")]
pub enum ActivePresence {
    Online,
    Idle,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct GatewayFrame {
    /// Counts the events of a gateway session, starting with `READY` at 1. Null on `HELLO`,
    /// `INVALID_SESSION`, `HEARTBEAT_ACK` and `TYPING_START`, which a resume never replays.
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
    /// Messages sent at the same moment can arrive in another order than their IDs. Sort by ID, and
    /// never use the last one received as an `after` cursor: an older one may still be on its way.
    MessageCreate(Message),
    /// The message was edited. This is all of it, not only what changed. Replies to it get no event
    /// of their own, so update their previews too.
    ///
    /// Edits made at the same moment can arrive in the wrong order. Keep the one with the highest
    /// `edited_at_ms`. The same goes for the preview in a reply, which has its own.
    MessageUpdate(Message),
    /// The message was deleted. Replies to it get no event of their own, so remove the original
    /// from their previews too.
    ///
    /// An event sent at the same moment can arrive after this one and still hold the text. Never
    /// show a deleted message or its preview again.
    MessageDelete {
        channel_id: Uuid,
        message_id: Uuid,
    },
    TypingStart {
        channel_id: Uuid,
        user: User,
    },
    /// Sent once per user, however many servers they share with the receiver.
    PresenceUpdate {
        user_id: Uuid,
        presence: Presence,
    },
    /// The user created or joined this server.
    ServerCreate(ServerWithChannels),
    ServerUpdate(Server),
    /// The server was deleted, or the user left it.
    ServerDelete {
        server_id: Uuid,
    },
    ChannelCreate {
        server_id: Uuid,
        channel: Channel,
    },
    ChannelUpdate {
        server_id: Uuid,
        channel: Channel,
    },
    ChannelDelete {
        server_id: Uuid,
        channel_id: Uuid,
    },
    MemberJoin {
        server_id: Uuid,
        member: Member,
    },
    MemberLeave {
        server_id: Uuid,
        user_id: Uuid,
    },
    /// The member's display name changed. Presence has its own event.
    MemberUpdate {
        server_id: Uuid,
        user: User,
    },
    /// The user changed their own profile, perhaps on another computer.
    UserUpdate(CurrentUser),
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
    /// The session ended, for example because the user logged out of it.
    SessionEnded = 4005,
    /// Too many events were waiting to be sent to this client.
    TooSlow = 4006,
}

impl From<CloseCode> for u16 {
    fn from(code: CloseCode) -> Self {
        code as u16
    }
}
