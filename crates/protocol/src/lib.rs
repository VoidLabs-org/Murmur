//! Types shared by the server and the client.
//!
//! This crate is the source of truth: `just gen-types` writes the matching TypeScript to
//! `packages/protocol-ts`. It must not depend on any other workspace crate.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

mod gateway;
mod message_text;
mod rest;
mod secret;

pub use gateway::*;
pub use message_text::MessageText;
pub use rest::*;
pub use secret::Secret;

/// Reply of `GET /health` on every HTTP service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct HealthResponse {
    pub status: HealthStatus,
    /// Which service answered, for example `api`.
    pub service: String,
    pub version: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export, export_to = "index.ts")]
pub enum HealthStatus {
    Ok,
}

/// The one JSON shape every REST error uses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct ErrorResponse {
    pub code: ErrorCode,
    pub message: String,
    /// For `validation_failed`, maps each invalid field to its message. Otherwise empty.
    pub details: BTreeMap<String, String>,
}

/// Says what went wrong in a REST request. Codes are stable: never rename or reuse one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "index.ts")]
pub enum ErrorCode {
    NotFound,
    MethodNotAllowed,
    /// The request is malformed or breaks an input rule.
    ValidationFailed,
    EmailTaken,
    UsernameTaken,
    /// Login failed. It never says whether the email or the password was wrong.
    InvalidCredentials,
    /// The access token or refresh token is missing, invalid, expired or revoked.
    Unauthorized,
    /// The user can see this, but may not do it. What they cannot see is `not_found` instead.
    Forbidden,
    /// The user is a member of as many servers as allowed.
    ServerLimitReached,
    /// The server already has as many members as allowed.
    ServerFull,
    /// The invite code is unknown, expired or used up. It never says which.
    InvalidInvite,
    /// The owner can only delete their server, not leave it.
    OwnerCannotLeave,
    /// Another channel of the server has this name.
    ChannelNameTaken,
    /// The server already has as many channels as allowed.
    ChannelLimitReached,
    /// Too many requests. When the wait is known, the `Retry-After` header holds it in seconds.
    RateLimited,
    /// Something failed on our side. The cause is only in the logs.
    InternalError,
}
