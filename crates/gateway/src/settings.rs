use std::time::Duration;

/// Timings, passed in at startup so that tests can shorten them.
#[derive(Debug, Clone)]
pub struct Settings {
    /// How often a client is told to send a heartbeat.
    pub heartbeat_interval: Duration,
    /// How long a connection may go without a heartbeat before it is closed.
    pub heartbeat_timeout: Duration,
    /// How long a new connection may take to identify before it is closed.
    pub identify_timeout: Duration,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            heartbeat_interval: Duration::from_secs(30),
            heartbeat_timeout: Duration::from_secs(60),
            identify_timeout: Duration::from_secs(10),
        }
    }
}
