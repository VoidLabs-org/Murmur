use std::time::Duration;

use murmur_protocol::Secret;

/// Timings, passed in at startup so that tests can shorten them.
#[derive(Debug, Clone)]
pub struct Settings {
    /// Checks access tokens. The API must have the same one.
    pub signing_secret: Secret,
    /// How often a client is told to send a heartbeat.
    pub heartbeat_interval: Duration,
    /// How long a connection may go without a heartbeat before it is closed.
    pub heartbeat_timeout: Duration,
    /// How long a new connection may take to identify before it is closed.
    pub identify_timeout: Duration,
    /// How long checking an access token and collecting what `READY` holds may take before the
    /// connection is closed.
    pub ready_timeout: Duration,
}

impl Settings {
    /// The default timings.
    pub fn new(signing_secret: Secret) -> Self {
        Self {
            signing_secret,
            heartbeat_interval: Duration::from_secs(30),
            heartbeat_timeout: Duration::from_secs(60),
            identify_timeout: Duration::from_secs(10),
            ready_timeout: Duration::from_secs(5),
        }
    }
}
