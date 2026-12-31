use std::time::Duration;

use anyhow::{Context, anyhow};
use redis::{FromRedisValue, Pipeline, RedisError, aio::MultiplexedConnection};
use tokio::{sync::Mutex, time::timeout};

use crate::config::RedisSettings;

/// How long a request may wait for Redis, so that a Redis that hangs cannot hold requests up.
const REQUEST_LIMIT: Duration = Duration::from_millis(500);

/// One connection that many requests share. It opens on first use, so a service can start while
/// Redis is down, and opens again after a failure.
pub(crate) struct RedisConnection {
    client: redis::Client,
    /// Empty until the first request or after a failure.
    ///
    /// The crate's `ConnectionManager` is not used, because it never replaces a connection that
    /// Redis refused during setup or that stopped answering.
    shared: Mutex<Option<MultiplexedConnection>>,
}

impl RedisConnection {
    pub fn new(settings: &RedisSettings) -> anyhow::Result<Self> {
        Ok(Self {
            client: client(settings)?,
            shared: Mutex::new(None),
        })
    }

    /// Runs the commands and returns their result, or an error if Redis fails or takes too long.
    pub async fn query<T: FromRedisValue>(&self, commands: &Pipeline) -> anyhow::Result<T> {
        let result =
            async { anyhow::Ok(commands.query_async(&mut self.connection().await?).await?) };
        let result = in_time(REQUEST_LIMIT, result).await;
        if result.is_err() {
            // The next request connects again, whatever went wrong. If the lock is taken, another
            // request is already doing so.
            if let Ok(mut shared) = self.shared.try_lock() {
                *shared = None;
            }
        }
        result
    }

    /// Returns the shared connection, after opening it if there is none.
    async fn connection(&self) -> redis::RedisResult<MultiplexedConnection> {
        // Held while connecting, so that a burst of requests opens one connection.
        let mut shared = self.shared.lock().await;
        if let Some(connection) = &*shared {
            return Ok(connection.clone());
        }
        let connection = self.client.get_multiplexed_async_connection().await?;
        *shared = Some(connection.clone());
        Ok(connection)
    }
}

/// Describes a failure for the log.
///
/// Redis can quote the command it refuses, which can hold a password or a message, so only the code
/// of its answer is included.
pub(crate) fn loggable_reason(error: &anyhow::Error) -> String {
    let code = error
        .downcast_ref::<RedisError>()
        .and_then(RedisError::code);
    code.map_or_else(|| format!("{error:#}"), str::to_owned)
}

/// Runs one step, or returns an error if it takes longer than `limit`.
pub(crate) async fn in_time<T, E: Into<anyhow::Error>>(
    limit: Duration,
    step: impl Future<Output = Result<T, E>>,
) -> anyhow::Result<T> {
    timeout(limit, step)
        .await
        .map_err(|_| anyhow!("Redis took too long to answer"))?
        .map_err(Into::into)
}

pub(crate) fn client(settings: &RedisSettings) -> anyhow::Result<redis::Client> {
    redis::Client::open(settings.url.expose()).context("REDIS_URL is not valid")
}
