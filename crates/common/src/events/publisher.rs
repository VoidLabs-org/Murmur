use std::sync::atomic::{AtomicU64, Ordering};

use murmur_protocol::GatewayOp;
use redis::RedisError;

use super::Topic;
use crate::{config::RedisSettings, redis_connection::RedisConnection};

/// Sends events to every gateway.
pub struct Publisher {
    redis: RedisConnection,
    key_prefix: String,
    /// How many events failed since the last one that worked.
    failures: AtomicU64,
}

impl Publisher {
    /// Connects on first use, so a service can start while Redis is down.
    pub fn new(settings: &RedisSettings) -> anyhow::Result<Self> {
        Ok(Self {
            redis: RedisConnection::new(settings)?,
            key_prefix: settings.key_prefix.clone(),
            failures: AtomicU64::new(0),
        })
    }

    /// Publishes an event. Call it only after the change is committed.
    ///
    /// A failure is not returned, because the change itself is already saved. Only the first in a
    /// row is logged, so that an outage of Redis does not flood the log.
    pub async fn publish(&self, topic: Topic, event: &GatewayOp) {
        let Err(error) = self.try_publish(topic, event).await else {
            let lost = self.failures.swap(0, Ordering::Relaxed);
            if lost > 0 {
                tracing::info!(lost, "publishing events again");
            }
            return;
        };
        if self.failures.fetch_add(1, Ordering::Relaxed) == 0 {
            // Redis can quote the command it refuses, and this one holds the event, so only the
            // code of its answer is logged.
            let code = error
                .downcast_ref::<RedisError>()
                .and_then(RedisError::code);
            let reason = code.map_or_else(|| format!("{error:#}"), str::to_owned);
            tracing::error!(%reason, ?topic, "cannot publish an event");
        }
    }

    async fn try_publish(&self, topic: Topic, event: &GatewayOp) -> anyhow::Result<()> {
        let event = serde_json::to_string(event)?;
        let mut command = redis::pipe();
        command
            .cmd("PUBLISH")
            .arg(topic.redis_name(&self.key_prefix))
            .arg(event)
            .ignore();
        self.redis.query(&command).await
    }
}
