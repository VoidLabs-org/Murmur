//! Types shared by the server and the client.
//!
//! This crate is the source of truth: `just gen-types` writes the matching TypeScript to
//! `packages/protocol-ts`. It must not depend on any other workspace crate.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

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
    /// Stable machine-readable code, for example `not_found`.
    pub code: String,
    pub message: String,
    pub details: BTreeMap<String, String>,
}
