use std::fmt;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// What someone wrote in a message: a plain string in JSON. In Rust, `Debug` hides it so that
/// logging a request or frame cannot leak it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "index.ts")]
pub struct MessageText(String);

impl MessageText {
    /// Returns the real text. Never log it.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl From<String> for MessageText {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for MessageText {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl fmt::Debug for MessageText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[hidden]")
    }
}
