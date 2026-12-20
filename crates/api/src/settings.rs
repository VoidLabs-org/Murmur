use std::time::Duration;

use murmur_common::config::RedisSettings;

/// Timings and limits, passed in at startup so that tests can shorten them.
#[derive(Debug, Clone)]
pub struct Settings {
    pub redis: RedisSettings,
    pub access_token_lifetime: Duration,
    /// Counted from the session's last refresh.
    pub session_lifetime: Duration,
    pub login_limit_per_email_and_ip: RateLimit,
    pub login_limit_per_ip: RateLimit,
    pub register_limit_per_ip: RateLimit,
    pub refresh_limit_per_ip: RateLimit,
}

impl Settings {
    /// The default timings and limits.
    pub fn new(redis: RedisSettings) -> Self {
        Self {
            redis,
            access_token_lifetime: Duration::from_mins(15),
            session_lifetime: Duration::from_hours(30 * 24),
            login_limit_per_email_and_ip: RateLimit::new(10, Duration::from_mins(15)),
            login_limit_per_ip: RateLimit::new(50, Duration::from_mins(15)),
            register_limit_per_ip: RateLimit::new(5, Duration::from_hours(1)),
            refresh_limit_per_ip: RateLimit::new(30, Duration::from_mins(1)),
        }
    }
}

/// At most `requests` in each `period`.
#[derive(Debug, Clone, Copy)]
pub struct RateLimit {
    pub requests: u32,
    pub period: Duration,
}

impl RateLimit {
    pub fn new(requests: u32, period: Duration) -> Self {
        Self { requests, period }
    }
}
