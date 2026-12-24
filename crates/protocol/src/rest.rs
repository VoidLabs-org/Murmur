//! Bodies of the REST routes.
//!
//! | Route                                     | Request                  | Reply                  |
//! | ----------------------------------------- | ------------------------ | ---------------------- |
//! | `POST /v1/auth/register`                  | [`RegisterRequest`]      | [`AuthResponse`]       |
//! | `POST /v1/auth/login`                     | [`LoginRequest`]         | [`AuthResponse`]       |
//! | `POST /v1/auth/refresh`                   | [`RefreshRequest`]       | [`RefreshResponse`]    |
//! | `POST /v1/auth/logout`                    | none                     | none                   |
//! | `GET /v1/users/@me`                       | none                     | [`CurrentUser`]        |
//! | `PATCH /v1/users/@me`                     | [`UpdateUserRequest`]    | [`CurrentUser`]        |
//! | `POST /v1/servers`                        | [`CreateServerRequest`]  | [`ServerWithChannels`] |
//! | `GET /v1/servers`                         | [`PageQuery`] in the URL | [`ServerList`]         |
//! | `PATCH /v1/servers/{id}`                  | [`UpdateServerRequest`]  | [`Server`]             |
//! | `DELETE /v1/servers/{id}`                 | none                     | none                   |
//! | `DELETE /v1/servers/{id}/members/@me`     | none                     | none                   |
//! | `GET /v1/servers/{id}/members`            | [`PageQuery`] in the URL | [`MemberList`]         |
//! | `GET /v1/servers/{id}/channels`           | none                     | [`ChannelList`]        |
//! | `POST /v1/servers/{id}/channels`          | [`CreateChannelRequest`] | [`Channel`]            |
//! | `PATCH /v1/channels/{id}`                 | [`UpdateChannelRequest`] | [`Channel`]            |
//! | `DELETE /v1/channels/{id}`                | none                     | none                   |
//! | `GET /v1/channels/{id}/messages`          | [`PageQuery`] in the URL | [`MessageList`]        |
//! | `POST /v1/channels/{id}/messages`         | [`SendMessageRequest`]   | [`Message`]            |
//! | `PATCH /v1/channels/{id}/messages/{mid}`  | [`EditMessageRequest`]   | [`Message`]            |
//! | `DELETE /v1/channels/{id}/messages/{mid}` | none                     | none                   |
//! | `POST /v1/servers/{id}/invites`           | [`CreateInviteRequest`]  | [`Invite`]             |
//! | `POST /v1/invites/{code}/accept`          | none                     | [`ServerWithChannels`] |

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::{MessageText, Secret};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct RegisterRequest {
    pub username: String,
    pub display_name: String,
    pub email: String,
    pub password: Secret,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct LoginRequest {
    pub email: String,
    pub password: Secret,
}

/// Reply of `POST /v1/auth/register` and `POST /v1/auth/login`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct AuthResponse {
    pub user: CurrentUser,
    pub access_token: Secret,
    pub refresh_token: Secret,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct RefreshRequest {
    pub refresh_token: Secret,
}

/// Reply of `POST /v1/auth/refresh`. Both tokens are new and the old refresh token stops working.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct RefreshResponse {
    pub access_token: Secret,
    pub refresh_token: Secret,
}

/// The logged-in user. It includes their email, so never use it to describe anyone else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct CurrentUser {
    pub id: Uuid,
    pub username: String,
    pub display_name: String,
    pub email: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct UpdateUserRequest {
    pub display_name: String,
}

/// Anyone, as others see them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct User {
    pub id: Uuid,
    pub username: String,
    pub display_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct CreateServerRequest {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct UpdateServerRequest {
    pub name: String,
}

/// Query string of every paginated route.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts", optional_fields)]
pub struct PageQuery {
    /// Only items older than this ID.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<Uuid>,
    /// Only items newer than this ID.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<Uuid>,
    /// Page size: 50 when left out, at most 100.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct ServerList {
    pub servers: Vec<Server>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct Server {
    pub id: Uuid,
    pub owner_id: Uuid,
    pub name: String,
}

/// A server and all its channels, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct ServerWithChannels {
    #[serde(flatten)]
    pub server: Server,
    pub channels: Vec<Channel>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct Channel {
    pub id: Uuid,
    #[serde(rename = "type")]
    pub kind: ChannelType,
    pub name: String,
    /// Empty when the channel has no topic.
    pub topic: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export, export_to = "index.ts")]
pub enum ChannelType {
    Text,
}

/// Every channel of a server, oldest first. It has no pages, because their number is limited.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct ChannelList {
    pub channels: Vec<Channel>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct CreateChannelRequest {
    pub name: String,
}

/// Changes only the fields it has.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts", optional_fields)]
pub struct UpdateChannelRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// An empty string removes the topic.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
}

/// One page of a server's members, lowest user ID first. To get the next page, pass the last
/// member's user ID as `after`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct MemberList {
    pub members: Vec<Member>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct Member {
    pub user: User,
    pub presence: Presence,
}

/// It is the same in every server the user belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export, export_to = "index.ts")]
pub enum Presence {
    Online,
    Idle,
    Offline,
}

/// One page of a channel's messages, always newest first. Deleted messages are left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct MessageList {
    pub messages: Vec<Message>,
}

/// A message. Its ID is a UUIDv7, which holds the time it was sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct Message {
    pub id: Uuid,
    pub channel_id: Uuid,
    /// The author may have left the server, so do not expect to find them among its members.
    pub author: User,
    pub content: MessageText,
    /// The value the author's client sent, so that it recognises its own message.
    pub nonce: Uuid,
    /// When it was last edited, in milliseconds since 1970. Null if it never was.
    pub edited_at_ms: Option<i64>,
    /// Null if this is not a reply.
    pub reply_to: Option<ReplyPreview>,
}

/// The message that a reply refers to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct ReplyPreview {
    pub message_id: Uuid,
    /// Null once the original was deleted.
    pub original: Option<OriginalMessage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct OriginalMessage {
    pub author: User,
    /// The first 200 characters of the text.
    pub content: MessageText,
    /// When the original was last edited, in milliseconds since 1970. Null if it never was. It
    /// tells which of two previews is newer.
    pub edited_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts", optional_fields)]
pub struct SendMessageRequest {
    /// 1 to 4,000 characters, not all of them spaces. A character is a code point, which is what
    /// `Array.from(text).length` counts.
    pub content: MessageText,
    /// A random UUID for each new message. Trying again with the same one never sends it twice:
    /// the reply is then 200 with the saved message, instead of 201. If that message was deleted
    /// since, the reply is "not found".
    pub nonce: Uuid,
    /// A message in the same channel that is not deleted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_to_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct EditMessageRequest {
    /// The whole new text, by the same rules as a new message.
    pub content: MessageText,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts", optional_fields)]
pub struct CreateInviteRequest {
    /// Seven days when left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_in: Option<InviteExpiry>,
    /// 1, 10 or 100. Unlimited when left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_uses: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "index.ts")]
pub enum InviteExpiry {
    OneDay,
    SevenDays,
    Never,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct Invite {
    pub code: Secret,
    /// In milliseconds since 1970. Null if it never expires.
    pub expires_at_ms: Option<i64>,
    /// Null if it can be used any number of times.
    pub max_uses: Option<u32>,
}
