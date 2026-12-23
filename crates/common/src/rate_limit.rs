use std::time::Duration;

use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};

use crate::{config::RedisSettings, redis_connection::RedisConnection};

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

/// Counts requests in Redis, so that every instance of a service shares the counts.
pub struct RateLimiter {
    redis: RedisConnection,
    key_prefix: String,
}

impl RateLimiter {
    /// Connects on first use, so a service can start while Redis is down.
    pub fn new(settings: &RedisSettings) -> anyhow::Result<Self> {
        Ok(Self {
            redis: RedisConnection::new(settings)?,
            key_prefix: settings.key_prefix.clone(),
        })
    }

    /// Counts a request and returns whether it is within the limit.
    ///
    /// `name` tells limits apart, and `subject` is who or what is limited. A period starts with the
    /// first request, and refused requests do not extend it. If Redis fails, this logs an error and
    /// allows the request.
    pub async fn allow(&self, name: &str, subject: &str, limit: RateLimit) -> bool {
        match self.count(name, subject, limit.period).await {
            Ok(count) => count <= u64::from(limit.requests),
            Err(error) => {
                tracing::error!(%error, limit = name, "cannot count requests, so allowing this one");
                true
            }
        }
    }

    async fn count(&self, name: &str, subject: &str, period: Duration) -> anyhow::Result<u64> {
        // Hashed because a subject can hold an email, and be as large as a request body.
        let subject = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(subject));
        let key = format!("{}rate_limit:{name}:{subject}", self.key_prefix);
        let period = u64::try_from(period.as_millis()).unwrap_or(u64::MAX);
        // One transaction, so that a counter can never be left without an expiry.
        let mut commands = redis::pipe();
        commands
            .atomic()
            .cmd("SET")
            .arg(&key)
            .arg(0)
            .arg("PX")
            .arg(period)
            .arg("NX")
            .ignore()
            .cmd("INCR")
            .arg(&key);
        let (count,) = self.redis.query(&commands).await?;
        Ok(count)
    }
}
