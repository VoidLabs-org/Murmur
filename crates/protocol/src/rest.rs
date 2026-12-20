//! Bodies of the REST routes.
//!
//! | Route                    | Request             | Reply                   |
//! | ------------------------ | ------------------- | ----------------------- |
//! | `POST /v1/auth/register` | [`RegisterRequest`] | [`AuthResponse`]        |
//! | `POST /v1/auth/login`    | [`LoginRequest`]    | [`AuthResponse`]        |
//! | `POST /v1/auth/refresh`  | [`RefreshRequest`]  | [`RefreshResponse`]     |
//! | `POST /v1/auth/logout`   | none                | none                    |
//! | `GET /v1/users/@me`      | none                | [`CurrentUser`]         |
//! | `POST /v1/servers`       | [`CreateServerRequest`] | [`ServerWithChannels`] |
//! | `GET /v1/servers`        | [`PageQuery`] in the URL | [`ServerList`]     |

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::Secret;

/// Body of `POST /v1/auth/register`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct RegisterRequest {
    pub username: String,
    pub display_name: String,
    pub email: String,
    pub password: Secret,
}

/// Body of `POST /v1/auth/login`.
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

/// Body of `POST /v1/auth/refresh`.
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

/// Body of `POST /v1/servers`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct CreateServerRequest {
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

/// Reply of `GET /v1/servers`: one page of the servers the user is a member of.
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

/// A server and its channels, as sent in `READY` and in the reply of `POST /v1/servers`.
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export, export_to = "index.ts")]
pub enum ChannelType {
    Text,
}
