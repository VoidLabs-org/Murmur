use murmur_protocol::GatewayOp;
use redis::RedisError;

use super::Topic;
use crate::{config::RedisSettings, redis_connection::RedisConnection};

/// Sends events to every gateway.
pub struct Publisher {
    redis: RedisConnection,
    key_prefix: String,
}

impl Publisher {
    /// Connects on first use, so a service can start while Redis is down.
    pub fn new(settings: &RedisSettings) -> anyhow::Result<Self> {
        Ok(Self {
            redis: RedisConnection::new(settings)?,
            key_prefix: settings.key_prefix.clone(),
        })
    }

    /// Publishes an event. Call it only after the change is committed.
    ///
    /// A failure is logged and not returned, because the change itself is already saved.
    pub async fn publish(&self, topic: Topic, event: &GatewayOp) {
        if let Err(error) = self.try_publish(topic, event).await {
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
