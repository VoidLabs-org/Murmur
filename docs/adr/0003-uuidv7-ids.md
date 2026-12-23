# UUIDv7 for every ID

Every entity uses a UUIDv7. It sorts by creation time, so cursor pagination needs no extra timestamp column, and any instance can create one without coordination.

## Considered options

- **Snowflake IDs**: half the size, but every process needs a unique worker ID, and JavaScript cannot hold a 64-bit integer exactly, so the client would need strings anyway.

## Consequences

IDs reveal when something was created. Never use one as a secret, such as an invite code.

Messages are the exception to "without coordination". A client pages a channel with `after`, so its messages must commit in ID order. Otherwise a message that commits late with an older ID is skipped for good. Sending one therefore locks its channel row, and Postgres makes the ID with `uuidv7()` while the lock is held, so neither a slow request nor a difference between API instances' clocks can reorder them. The one gap left is the database server's clock being set backwards.
