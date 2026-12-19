# Redis Streams behind an EventBus trait

AI workers read new messages from Redis Streams, so a slow model never delays chat. Redis is already needed for presence, rate limits and fan-out, which makes Streams the option with no extra service to run. Code publishes through an `EventBus` trait, so a dedicated broker can replace it later.

## Considered options

- **Kafka or RabbitMQ**: more durable and scalable, but another service to run for a load we have not measured.
