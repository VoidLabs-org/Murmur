use std::time::Duration;

use anyhow::{Context, anyhow};
use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use redis::aio::MultiplexedConnection;
use sha2::{Digest, Sha256};
use tokio::{sync::Mutex, time::timeout};

use crate::config::RedisSettings;

/// How long a request may wait for Redis, so that a Redis that hangs cannot hold requests up.
const REDIS_TIMEOUT: Duration = Duration::from_millis(500);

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
    client: redis::Client,
    /// Shared by every request, and empty until the first one or after a failure.
    ///
    /// The crate's `ConnectionManager` is not used, because it never replaces a connection that
    /// Redis refused during setup or that stopped answering.
    connection: Mutex<Option<MultiplexedConnection>>,
    key_prefix: String,
}

impl RateLimiter {
    /// Connects on first use, so a service can start while Redis is down.
    pub fn new(settings: &RedisSettings) -> anyhow::Result<Self> {
        Ok(Self {
            client: redis::Client::open(settings.url.expose()).context("REDIS_URL is not valid")?,
            connection: Mutex::new(None),
            key_prefix: settings.key_prefix.clone(),
        })
    }

    /// Counts a request and returns whether it is within the limit.
    ///
    /// `name` tells limits apart, and `subject` is who or what is limited. A period starts with the
    /// first request, and refused requests do not extend it. If Redis fails, this logs an error and
    /// allows the request.
    pub async fn allow(&self, name: &str, subject: &str, limit: RateLimit) -> bool {
        let count = async { anyhow::Ok(self.count(name, subject, limit.period).await?) };
        let count = timeout(REDIS_TIMEOUT, count)
            .await
            .unwrap_or_else(|_| Err(anyhow!("Redis took too long to answer")));
        match count {
            Ok(count) => count <= u64::from(limit.requests),
            Err(error) => {
                // The next request connects again, whatever went wrong. If the lock is taken,
                // another request is already doing so.
                if let Ok(mut connection) = self.connection.try_lock() {
                    *connection = None;
                }
                tracing::error!(%error, limit = name, "cannot count requests, so allowing this one");
                true
            }
        }
    }

    async fn count(&self, name: &str, subject: &str, period: Duration) -> redis::RedisResult<u64> {
        // Hashed because a subject can hold an email, and be as large as a request body.
        let subject = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(subject));
        let key = format!("{}rate_limit:{name}:{subject}", self.key_prefix);
        let period = u64::try_from(period.as_millis()).unwrap_or(u64::MAX);
        // One transaction, so that a counter can never be left without an expiry.
        let (count,) = redis::pipe()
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
            .query_async(&mut self.connection().await?)
            .await?;
        Ok(count)
    }

    /// Returns the shared connection, after opening it if there is none.
    async fn connection(&self) -> redis::RedisResult<MultiplexedConnection> {
        // Held while connecting, so that a burst of requests opens one connection.
        let mut shared = self.connection.lock().await;
        if let Some(connection) = &*shared {
            return Ok(connection.clone());
        }
        let connection = self.client.get_multiplexed_async_connection().await?;
        *shared = Some(connection.clone());
        Ok(connection)
    }
}
