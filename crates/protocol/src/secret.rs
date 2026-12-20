use std::fmt;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A password, token or invite code: a plain string in JSON. In Rust, `Debug` hides it so that
/// logging a request or frame cannot leak it.
///
/// `==` is not constant-time, so never use it to check a credential.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct Secret(String);

impl Secret {
    /// Returns the real value. Never log it.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl From<String> for Secret {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for Secret {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[hidden]")
    }
}
