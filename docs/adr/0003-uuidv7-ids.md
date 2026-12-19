# UUIDv7 for every ID

Every entity uses a UUIDv7. It sorts by creation time, so cursor pagination needs no extra timestamp column, and any instance can create one without coordination.

## Considered options

- **Snowflake IDs**: half the size, but every process needs a unique worker ID, and JavaScript cannot hold a 64-bit integer exactly, so the client would need strings anyway.

## Consequences

IDs reveal when something was created. Never use one as a secret, such as an invite code.
