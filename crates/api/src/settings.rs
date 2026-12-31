use std::time::Duration;

use murmur_common::{config::RedisSettings, rate_limit::RateLimit};
use murmur_protocol::Secret;

/// Timings and limits, passed in at startup so that tests can shorten them.
#[derive(Debug, Clone)]
pub struct Settings {
    /// Signs access tokens. The gateway must have the same one.
    pub signing_secret: Secret,
    pub redis: RedisSettings,
    pub access_token_lifetime: Duration,
    /// Counted from the session's last refresh.
    pub session_lifetime: Duration,
    pub login_limit_per_email_and_ip: RateLimit,
    pub login_limit_per_ip: RateLimit,
    pub register_limit_per_ip: RateLimit,
    pub refresh_limit_per_ip: RateLimit,
    /// Counts the messages a user sends in all channels together.
    pub message_limit_per_user: RateLimit,
    /// How many servers a user can be a member of, owned and joined together.
    pub max_servers_per_user: u32,
    /// How many members a server can have, its owner included.
    pub max_members_per_server: u32,
    /// How many channels a server can have.
    pub max_channels_per_server: u32,
}

impl Settings {
    /// The default timings and limits.
    pub fn new(signing_secret: Secret, redis: RedisSettings) -> Self {
        Self {
            signing_secret,
            redis,
            access_token_lifetime: Duration::from_mins(15),
            session_lifetime: Duration::from_hours(30 * 24),
            login_limit_per_email_and_ip: RateLimit::new(10, Duration::from_mins(15)),
            login_limit_per_ip: RateLimit::new(50, Duration::from_mins(15)),
            register_limit_per_ip: RateLimit::new(5, Duration::from_hours(1)),
            refresh_limit_per_ip: RateLimit::new(30, Duration::from_mins(1)),
            message_limit_per_user: RateLimit::new(10, Duration::from_secs(10)),
            max_servers_per_user: 100,
            max_members_per_server: 1000,
            max_channels_per_server: 100,
        }
    }
}
