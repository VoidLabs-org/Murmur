use std::{
    collections::HashSet,
    sync::{Mutex, PoisonError},
    time::Duration,
};

use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};

use crate::{
    config::RedisSettings,
    redis_connection::{RedisConnection, loggable_reason},
};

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
    /// The limits whose last request could not be counted.
    failing: Mutex<HashSet<&'static str>>,
}

impl RateLimiter {
    /// Connects on first use, so a service can start while Redis is down.
    pub fn new(settings: &RedisSettings) -> anyhow::Result<Self> {
        Ok(Self {
            redis: RedisConnection::new(settings)?,
            key_prefix: settings.key_prefix.clone(),
            failing: Mutex::default(),
        })
    }

    /// Counts a request. If it is over the limit, the error is how long until the period ends.
    ///
    /// `name` tells limits apart, and `subject` is who or what is limited. A period starts with the
    /// first request, and refused requests do not extend it. If Redis fails, the request is allowed.
    /// Only the first failure in a row is logged for each limit, so that an outage of Redis does not
    /// flood the log.
    pub async fn allow(
        &self,
        name: &'static str,
        subject: &str,
        limit: RateLimit,
    ) -> Result<(), Duration> {
        let counted = self.count(name, subject, limit.period).await;
        let is_news = self.record_outcome(name, counted.is_err());
        match counted {
            Ok((count, wait)) => {
                if is_news {
                    tracing::info!(limit = name, "counting requests again");
                }
                if count <= u64::from(limit.requests) {
                    Ok(())
                } else {
                    Err(wait)
                }
            }
            Err(error) => {
                if is_news {
                    let reason = loggable_reason(&error);
                    tracing::error!(%reason, limit = name, "cannot count requests, so allowing them");
                }
                Ok(())
            }
        }
    }

    /// Remembers whether a limit's last request failed, and returns whether that changed.
    fn record_outcome(&self, name: &'static str, failed: bool) -> bool {
        let mut failing = self.failing.lock().unwrap_or_else(PoisonError::into_inner);
        if failed {
            failing.insert(name)
        } else {
            failing.remove(name)
        }
    }

    /// Counts a request. Returns the count so far and how long until it starts again.
    async fn count(
        &self,
        name: &str,
        subject: &str,
        period: Duration,
    ) -> anyhow::Result<(u64, Duration)> {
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
            .arg(&key)
            .cmd("PTTL")
            .arg(&key);
        let (count, wait): (u64, i64) = self.redis.query(&commands).await?;
        // Redis answers with a negative number for a key that has just expired.
        let wait = Duration::from_millis(u64::try_from(wait).unwrap_or(0));
        Ok((count, wait))
    }
}
