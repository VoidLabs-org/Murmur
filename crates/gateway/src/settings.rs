use std::time::Duration;

use murmur_common::config::RedisSettings;
use murmur_protocol::Secret;

/// Secrets, addresses and timings, passed in at startup so that tests can change them.
#[derive(Debug, Clone)]
pub struct Settings {
    /// Checks access tokens. The API must have the same one.
    pub signing_secret: Secret,
    /// Carries live events. The API must use the same Redis and key prefix.
    pub redis: RedisSettings,
    /// How often to check that Redis still answers. If not, every client is disconnected.
    pub redis_check_interval: Duration,
    /// How often a client is told to send a heartbeat.
    pub heartbeat_interval: Duration,
    /// How long a connection may go without a heartbeat before it is closed.
    pub heartbeat_timeout: Duration,
    /// How long a new connection may take to identify before it is closed.
    pub identify_timeout: Duration,
    /// How long starting or resuming a gateway session may take, from checking the access token
    /// until it is ready, before the connection is closed.
    pub ready_timeout: Duration,
    /// How long a gateway session is kept after its connection drops, so that the client can resume.
    pub resume_window: Duration,
    /// How many events a client may miss and still resume. At least 1.
    pub resume_events: usize,
    /// How many gateway sessions without a connection are kept for one user. Beyond it, the one that
    /// dropped first is forgotten, so that connecting over and over cannot fill the memory.
    pub kept_sessions_per_user: usize,
    /// How many new events may wait for a client that is not taking in what it is sent. At this
    /// many it is disconnected, so that it cannot fill the memory. A replay does not count.
    pub max_waiting_events: usize,
}

impl Settings {
    /// The default timings.
    pub fn new(signing_secret: Secret, redis: RedisSettings) -> Self {
        Self {
            signing_secret,
            redis,
            redis_check_interval: Duration::from_secs(10),
            heartbeat_interval: Duration::from_secs(30),
            heartbeat_timeout: Duration::from_secs(60),
            identify_timeout: Duration::from_secs(10),
            ready_timeout: Duration::from_secs(5),
            resume_window: Duration::from_secs(2 * 60),
            resume_events: 1000,
            kept_sessions_per_user: 10,
            max_waiting_events: 256,
        }
    }
}
