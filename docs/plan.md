# Project plan

The plan Murmur is built from. A later decision in [docs/adr](adr/) overrides it. For how things look, follow [docs/design.md](design.md).

## Overview

We are building a Discord-style chat platform with a Rust backend, a Tauri desktop client and AI features that run beside the chat, never inside its hot path. The goal is a portfolio-grade project with measurable performance claims: concurrent connections, message delivery latency and client memory, all benchmarked and published in the repo.

**What makes it distinctive**

- Rust backend (Axum + Tokio) with a published benchmark report and a reproducible load-test bot swarm.
- AI features that matter in busy servers: catch-up summaries and semantic search, plus a moderation queue and an ask-the-channel assistant as stretch goals.
- One shared Rust crate defines the protocol types and generates the TypeScript types, so server and client cannot drift.
- Privacy-first AI: opt-in per server and channel, with a switch between hosted and local models.

**Non-goals for the first release**

- Voice and video calls (a separate project of its own).
- Mobile apps.
- A public bot API and federation.
- Matching Discord feature-for-feature. The target is a strong core subset.

## Scope

The project ships in three phases: core chat first, community features second, AI third. Each phase ends with something demoable. Items marked stretch are built only if their phase finishes early.

| Phase       | Feature                                          | Notes                                                                  |
| ----------- | ------------------------------------------------ | ---------------------------------------------------------------------- |
| 1 Core      | Accounts: sign-up, login, sessions, avatars      | Argon2 password hashing, short-lived access tokens plus refresh tokens |
| 1 Core      | Servers, text channels, invites                  | Invite codes with expiry and use limits                                |
| 1 Core      | Real-time messages: send, edit, delete, reply    | Delivered over the WebSocket gateway                                   |
| 1 Core      | Message history with infinite scroll             | Cursor pagination over REST                                            |
| 1 Core      | Presence and typing indicators                   | Redis-backed, with TTLs                                                |
| 1 Core      | Direct messages                                  | Same message model, channel type DM                                    |
| 2 Community | Roles and permissions                            | Per server and per channel overrides                                   |
| 2 Community | Mentions, unread badges, notifications           | Read-state per user and channel                                        |
| 2 Community | Reactions and emoji (stretch)                    | Unicode first, custom emoji later                                      |
| 2 Community | Attachments and image upload (stretch)           | S3-compatible storage, size caps                                       |
| 2 Community | Pins and threads                                 | Threads as child channels                                              |
| 2 Community | Rate limiting and moderation tools               | Kick, ban, mute, message delete                                        |
| 3 AI        | Catch-up summaries                               | Unread messages condensed into key points                              |
| 3 AI        | Semantic search                                  | Embeddings in pgvector                                                 |
| 3 AI        | Spam and scam moderation queue (stretch)         | Classifier flags, humans decide                                        |
| 3 AI        | Ask-the-channel assistant (stretch)              | Answers with links to source messages                                  |
| 3 AI        | Opt-in controls                                  | Per server and per channel                                             |
| Later       | Voice and video, bot API, stage channels, mobile | Out of scope for the first release                                     |

## Tech stack and key decisions

The backend is Rust on Axum and Tokio, the client is Tauri 2 with React and TypeScript, and the two talk over REST plus one WebSocket. Slint stays on the list as a fallback and as a possible second client.

| Layer             | Choice                                                                     | Why                                                                                                       |
| ----------------- | -------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| API and gateway   | Axum + Tokio                                                               | Mature async stack, good WebSocket support                                                                |
| Database          | PostgreSQL via sqlx                                                        | Compile-time checked queries, pgvector for embeddings                                                     |
| Migrations        | sqlx migrations (plain SQL files)                                          | Same tool as the queries; the API applies them at startup under a lock                                    |
| Cache and pub/sub | Redis                                                                      | Presence, rate limits, fan-out between gateway instances                                                  |
| Event bus         | Redis Streams                                                              | Feeds the AI workers without slowing chat; sits behind an EventBus trait so a broker can be swapped later |
| Object storage    | S3 API: Floci locally and in CI, a real S3-compatible service for the demo | Attachments and avatars                                                                                   |
| Client shell      | Tauri 2                                                                    | Rust core, small installer, web UI                                                                        |
| Client UI         | React, TypeScript, Tailwind                                                | Fast to build a polished UI; virtualized message list                                                     |
| Shared types      | One Rust crate, TypeScript generated with ts-rs or specta                  | Server and client cannot drift                                                                            |
| Auth              | Argon2 hashes, JWT access tokens, rotating refresh tokens                  | Standard and testable                                                                                     |

**Decisions**

1. **REST for request/response, WebSocket for live events.** Login, history, uploads and settings use REST. Sending, editing and deleting a message also use REST, so permission checks, rate limits and errors exist once. The WebSocket carries the resulting events, plus typing and presence.
2. **No GraphQL.** Chat data is simple and cursor-paginated, and GraphQL subscriptions would run over a WebSocket anyway.
3. **No gRPC to the client.** Webviews do not speak it natively. gRPC with tonic stays an option for internal service calls if the monolith is ever split.
4. **Tauri over Slint for the client.** Tauri gives rich text, emoji and embeds with proven web libraries. The webview costs more memory than a native toolkit, so the client follows the memory rules in the client section and publishes its numbers.
5. **Modular monolith first.** Two binaries (API and gateway) and one worker share a common crate. Services split only when benchmarks justify it.
6. **AI runs asynchronously.** Messages publish to a queue and workers consume them, so a slow model never delays chat. The queue is Redis Streams with consumer groups; Kafka and RabbitMQ are skipped for v1, and an EventBus trait keeps a later swap cheap.

## System architecture

The system is a modular monolith: an API service for request/response, a gateway for WebSocket connections and a worker for AI and background jobs, all backed by Postgres, Redis and object storage.

Clients reach two services. Redis carries live events to the gateway and the event stream to the AI worker, so a slow model never delays chat.

**Message flow (sending a message)**

1. The client sends the message over REST with its auth token.
2. The service checks the token, the channel permissions and the rate limit.
3. The message gets a time-ordered ID and is written to Postgres.
4. The service publishes a `message.create` event to Redis pub/sub for the channel.
5. Every gateway instance subscribed to that channel pushes the event to its connected clients.
6. The same event goes onto the event stream, where AI workers pick it up for embeddings and moderation.

Each connection also follows a topic of its own user. Creating or joining a server publishes `SERVER_CREATE` there after the commit, and the gateway then subscribes the connection to the server's channels before passing the event on. Messages sent between the commit and that moment reach the client only through the history route.

Each connection also follows a topic per server it belongs to, which carries `MEMBER_JOIN`, `CHANNEL_CREATE`, `CHANNEL_UPDATE` and `CHANNEL_DELETE` to every member. When someone joins, `MEMBER_JOIN` is published before their `SERVER_CREATE`, so their own connections, which do not follow the server yet, normally do not receive it. Before passing on `CHANNEL_CREATE` the gateway checks that the user can read the new channel and follows it, so its messages arrive without reconnecting; on `CHANNEL_DELETE` it stops following the channel. It checks only that channel, because every member of a large server hears of the change at once.

**Reconnects.** Each client remembers the `seq` of the last event it saw. After a dropped connection it reconnects, sends that `seq` in a resume request and receives what it missed. If the gap is too large, it identifies again and refetches over REST.

**Delivery guarantees.** Redis pub/sub is at-most-once, so a gateway that loses its Redis connection may miss events. It then ends its gateway sessions, so its clients identify again and refetch over REST. Postgres is the source of truth, so a reconciliation job re-queues messages that have no embedding yet, which covers a crash between the commit and the publish. A transactional outbox table is a stretch goal.

**Scaling notes**

- A gateway holds only its open sockets and the recent events of its gateway sessions ([ADR 0005](adr/0005-missed-events-in-gateway-memory.md)), so more instances can be added behind a load balancer. Redis pub/sub fans events out between them.
- Messages are keyed by (channel, id), so recent history stays on hot pages; partitioning is deferred until benchmarks show a need.
- Presence and typing state live in Redis with short TTLs, never in Postgres.
- AI workers scale separately and can fall behind without affecting chat latency.

## Chat rules

These rules were settled for the Real-time chat milestone. The limits are settings, so they can change without a redesign.

| Topic                        | Rule                                                                                                                                                                                                                                                                                                                                   |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Permissions before roles     | Only the owner can rename or delete the server, manage channels, create invites and delete other people's messages. Every member can read and write in every channel, and edit or delete their own messages. The checks live in one place so roles can replace them.                                                                   |
| Message text                 | 1 to 4,000 characters, counted as Unicode code points, and not only spaces. Markdown: bold, italic, strikethrough, inline code, code blocks, quotes, lists and links. No headings, images or raw HTML. Mentions and channel links stay plain text until read state exists.                                                             |
| Editing                      | No time limit. The message shows "(edited)".                                                                                                                                                                                                                                                                                           |
| Deleting a message           | It disappears for everyone and its text is erased from the database at once. The empty row stays, so a reply to it shows "Original message was deleted".                                                                                                                                                                               |
| Sending while offline        | Messages wait as "Sending…" and go out in order after reconnecting. "Not sent", with Retry and Delete, shows only if the server rejects a message or it has waited 5 minutes. Waiting messages are lost when the app closes.                                                                                                           |
| Message rate limit           | 10 messages per 10 seconds per user, across all channels. The client waits and sends again by itself.                                                                                                                                                                                                                                  |
| Channels                     | Names have 1 to 50 characters: lower-case letters of any language, numbers and hyphens. They are unique within the server. Topics have up to 200 characters on one line. A server has up to 100 channels, listed oldest first, and may have none.                                                                                      |
| Deleting a channel or server | Permanent, including its messages. A channel asks for confirmation; a server asks the owner to type its name.                                                                                                                                                                                                                          |
| Invites                      | A random code that expires after 1 day, 7 days (default) or never, with 1, 10, 100 or unlimited uses (default). People paste it under "Add a server"; links that open the app come later. Accepting an invite to a server the user is already in opens that server and does not count as a use. New members can read earlier messages. |
| Server size                  | Up to 1,000 members. The client loads the whole member list in pages and groups it into Online and Offline.                                                                                                                                                                                                                            |
| Leaving                      | Any member except the owner can leave. Their messages stay. The owner can only delete the server.                                                                                                                                                                                                                                      |
| Presence                     | Online, idle or offline, set automatically. Idle after 10 minutes without input in the app; offline 15 seconds after the last connection drops. A user with several connections is online if any of them is active. Do-not-disturb waits for notifications. Custom status text is not in v1.                                           |
| Typing                       | The client reports it at most every 5 seconds. The indicator disappears after 8 seconds or when that person's message arrives. It names up to two people, then says "Several people are typing".                                                                                                                                       |
| Profile                      | Users can change their display name. Photos wait for uploads, so avatars show initials.                                                                                                                                                                                                                                                |

## REST API

The REST API is versioned under `/v1`, speaks JSON and covers everything that is not a live event.

**Conventions**

- Auth: `Authorization: Bearer <access token>`; refresh tokens rotate on every use.
- Pagination: cursor-based with `before`, `after` and `limit` (default 50, max 100), never offsets.
- Errors: one JSON shape, `{ "code": "...", "message": "...", "details": {} }`, with correct HTTP status codes.
- Idempotency: sending a message carries a client-generated `nonce`, so a retry never creates a duplicate.
- Rate limits: per user and per route. A rejected request says how many seconds to wait in the `Retry-After` header.

| Area       | Method and path                                             | Purpose                                    |
| ---------- | ----------------------------------------------------------- | ------------------------------------------ |
| Auth       | `POST /v1/auth/register`                                    | Create an account                          |
| Auth       | `POST /v1/auth/login`                                       | Return access and refresh tokens           |
| Auth       | `POST /v1/auth/refresh`                                     | Rotate the refresh token                   |
| Auth       | `POST /v1/auth/logout`                                      | Revoke the session                         |
| Users      | `GET /v1/users/@me`                                         | Current user                               |
| Users      | `PATCH /v1/users/@me`                                       | Update profile, avatar, settings           |
| Servers    | `POST /v1/servers`                                          | Create a server                            |
| Servers    | `GET /v1/servers`                                           | Servers the user belongs to                |
| Servers    | `PATCH /v1/servers/{id}`                                    | Rename, change icon                        |
| Servers    | `DELETE /v1/servers/{id}`                                   | Delete (owner only)                        |
| Servers    | `DELETE /v1/servers/{id}/members/@me`                       | Leave a server                             |
| Channels   | `GET /v1/servers/{id}/channels`                             | List channels                              |
| Channels   | `POST /v1/servers/{id}/channels`                            | Create a channel                           |
| Channels   | `PATCH /v1/channels/{id}`                                   | Rename, set topic, permissions             |
| Channels   | `DELETE /v1/channels/{id}`                                  | Delete a channel                           |
| Messages   | `GET /v1/channels/{id}/messages`                            | History, newest first, cursor paginated    |
| Messages   | `POST /v1/channels/{id}/messages`                           | Send a message (with `nonce`)              |
| Messages   | `PATCH /v1/channels/{id}/messages/{mid}`                    | Edit own message                           |
| Messages   | `DELETE /v1/channels/{id}/messages/{mid}`                   | Delete own message, or any with permission |
| Reactions  | `PUT /v1/channels/{id}/messages/{mid}/reactions/{emoji}`    | Add own reaction                           |
| Reactions  | `DELETE /v1/channels/{id}/messages/{mid}/reactions/{emoji}` | Remove own reaction                        |
| Read state | `PUT /v1/channels/{id}/read-state`                          | Mark read up to a message ID               |
| Members    | `GET /v1/servers/{id}/members`                              | List members                               |
| Members    | `PUT /v1/servers/{id}/members/{uid}/roles/{rid}`            | Assign a role                              |
| Moderation | `DELETE /v1/servers/{id}/members/{uid}`                     | Kick                                       |
| Moderation | `PUT /v1/servers/{id}/bans/{uid}`                           | Ban                                        |
| Roles      | `GET, POST /v1/servers/{id}/roles`                          | List and create roles                      |
| Invites    | `POST /v1/servers/{id}/invites`                             | Create an invite with expiry and use limit |
| Invites    | `POST /v1/invites/{code}/accept`                            | Join a server                              |
| DMs        | `POST /v1/dms`                                              | Open or fetch a DM channel                 |
| Uploads    | `POST /v1/channels/{id}/attachments`                        | Get a pre-signed upload URL                |
| AI         | `POST /v1/channels/{id}/summary`                            | Summarize unread or a time range           |
| AI         | `GET /v1/servers/{id}/search?q=`                            | Semantic search                            |
| AI         | `POST /v1/channels/{id}/ask`                                | Ask-the-channel assistant                  |

## WebSocket protocol

The client opens one WebSocket per session, authenticates once and then receives every live event for the servers it belongs to. Every frame is a JSON envelope: `{ "op": "<name>", "seq": 42, "d": { ... } }`, where `seq` is a per-session counter the client uses to resume. It counts the events of a gateway session, starting with `READY` at 1. It is null on every client frame and on `HELLO`, `INVALID_SESSION`, `HEARTBEAT_ACK` and `TYPING_START`, which are never replayed. `TYPING_START` is out of date within seconds and would fill the buffer.

**Connection lifecycle**

1. Client connects to `wss://<host>/gateway?v=1`.
2. Server sends `HELLO` with the heartbeat interval.
3. Client sends `IDENTIFY` with its access token, or `RESUME` with its session ID and last seen `seq`.
4. Server answers `READY` (session ID, current user, server and channel list) or `INVALID_SESSION`, which tells the client to identify again and refetch state over REST. A successful `RESUME` is answered with the missed events, or with nothing if there are none.
5. Client sends `HEARTBEAT` at the given interval; the server replies `HEARTBEAT_ACK`. Two missed acks mean the client reconnects with `RESUME`.

**Client to server**

| Op                | Payload                       | Purpose                           |
| ----------------- | ----------------------------- | --------------------------------- |
| `IDENTIFY`        | token                         | Start a session                   |
| `RESUME`          | token, session ID, last `seq` | Replay missed events after a drop |
| `HEARTBEAT`       | last `seq`                    | Keep-alive                        |
| `TYPING`          | channel ID                    | Show a typing indicator           |
| `PRESENCE_UPDATE` | presence                      | Set online or idle                |

**Server to client events**

| Event                                                | Sent when                                          |
| ---------------------------------------------------- | -------------------------------------------------- |
| `MESSAGE_CREATE`, `MESSAGE_UPDATE`, `MESSAGE_DELETE` | A message in a channel the user can see changes    |
| `REACTION_ADD`, `REACTION_REMOVE`                    | A reaction changes                                 |
| `TYPING_START`                                       | Someone starts typing                              |
| `PRESENCE_UPDATE`                                    | A member’s presence changes                        |
| `SERVER_CREATE`                                      | The user creates or joins a server                 |
| `SERVER_UPDATE`                                      | A server is renamed                                |
| `SERVER_DELETE`                                      | A server is deleted, or the user leaves it         |
| `CHANNEL_CREATE`, `CHANNEL_UPDATE`, `CHANNEL_DELETE` | Channel structure changes                          |
| `MEMBER_JOIN`, `MEMBER_LEAVE`, `MEMBER_UPDATE`       | Membership, roles or a display name changes        |
| `USER_UPDATE`                                        | The user changes their own profile                 |
| `READ_STATE_UPDATE`                                  | The user’s read position changes on another device |
| `AI_RESULT`                                          | A requested summary or answer is ready (Phase 3)   |

**Close codes**

| Code | Name                | Sent when                                                                   | The client should                   |
| ---- | ------------------- | --------------------------------------------------------------------------- | ----------------------------------- |
| 4000 | `BadFrame`          | A frame is malformed or too large                                           | Not retry: this is a client bug     |
| 4001 | `NotIdentified`     | The client did not identify in time, or sent another frame that needs it to | Reconnect and identify              |
| 4002 | `BadToken`          | The access token is invalid or expired, or its session has ended            | Refresh its tokens, or log in again |
| 4003 | `AlreadyIdentified` | The client identified twice, or tried to resume after identifying           | Not retry: this is a client bug     |
| 4004 | `HeartbeatTimeout`  | No heartbeat arrived in time                                                | Reconnect and resume                |
| 4005 | `SessionEnded`      | The user logged out of this session                                         | Show the login screen               |
| 4006 | `TooSlow`           | 256 events are waiting to be sent                                           | Reconnect and resume                |

If something fails on the gateway's side, it closes with the standard code 1011 and the client should reconnect.

Logging out closes only the connections of that session. An access token that expires does not close an open connection.

**Reliability rules**

- The gateway keeps each gateway session in its memory for 2 minutes after the connection drops, with up to 1,000 events ([ADR 0005](adr/0005-missed-events-in-gateway-memory.md)). A `RESUME` inside both limits replays the missed events in order; otherwise the client gets `INVALID_SESSION`. Events that the client confirmed in a heartbeat are dropped early. At most 10 dropped gateway sessions are kept per user; beyond that, the one that dropped first is forgotten.
- Only the session that started a gateway session can resume it. If the gateway no longer has the gateway session, or the token belongs to another session, the client gets `INVALID_SESSION`. Otherwise a token that is invalid, or whose session has ended, closes the connection with `BadToken`.
- Access is checked again before a replay. Events of a channel the user can no longer read are left out, so `seq` can skip numbers.
- If the old connection still looks open, the new one takes over and the old one closes with the standard code 1000.
- After `INVALID_SESSION` the client drops its cached messages, identifies again and loads the newest 50 of the open channel. Other channels reload when opened. Fetching only newer messages would miss edits and deletes.
- A gateway that loses its Redis connection may have missed events, so it closes every connection with 1011 and ends all its gateway sessions. It sends no `READY` until it can subscribe again.
- Messages sent at the same moment can arrive in another order than their IDs, because they are published after the commit. The client sorts them by ID, and never uses the last live message as an `after` cursor.
- Each connection has a bounded outgoing queue. A client that cannot keep up is disconnected with `TooSlow` instead of slowing the gateway. The limit applies while the client is not taking in a frame. Only new events count towards it, not a replay, or events that waited because the gateway was busy. While the client is still receiving `READY` it could not resume, so only the heartbeat timeout applies. Events that were waiting when it was disconnected do not use up the 1,000 of a resume.
- Events are filtered per user: the gateway only sends events for channels the user has permission to view.
- Payloads start as JSON for easy debugging; a binary encoding such as MessagePack can be negotiated later via a query parameter.

## Data model

Postgres holds all durable data. Every entity uses a time-ordered ID (UUIDv7 or a snowflake), so IDs sort by creation time and cursor pagination needs no extra timestamp column.

| Table                | Key columns                                                                   | Notes                                                                           |
| -------------------- | ----------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| `users`              | id, username, display_name, email, password_hash, avatar_url, created_at      | Unique index on lower(username) and on lower(email); display_name is not unique |
| `sessions`           | id, user_id, refresh_token_hash, expires_at, user_agent                       | Refresh tokens stored hashed, rotated on use                                    |
| `servers`            | id, owner_id, name, icon_url, created_at                                      |                                                                                 |
| `channels`           | id, server_id (null for DMs), type, name, topic, parent_id                    | Type: text, dm, thread                                                          |
| `members`            | server_id, user_id, nickname, joined_at                                       | Primary key (server_id, user_id)                                                |
| `roles`              | id, server_id, name, permissions (bitfield), position                         |                                                                                 |
| `member_roles`       | server_id, user_id, role_id                                                   |                                                                                 |
| `channel_overrides`  | channel_id, role_or_user_id, allow, deny                                      | Per-channel permission overrides                                                |
| `messages`           | id, channel_id, author_id, content, reply_to_id, edited_at, deleted_at, nonce | Primary key (channel_id, id); no partitioning in v1                             |
| `attachments`        | id, message_id, object_key, content_type, size_bytes                          | File bytes live in object storage                                               |
| `reactions`          | message_id, user_id, emoji                                                    | Primary key covers all three                                                    |
| `read_states`        | user_id, channel_id, last_read_message_id, mention_count                      |                                                                                 |
| `invites`            | code, server_id, creator_id, expires_at, max_uses, uses                       |                                                                                 |
| `bans`               | server_id, user_id, reason, created_at                                        |                                                                                 |
| `message_embeddings` | message_id, channel_id, embedding (pgvector)                                  | Written by the AI worker, opt-in channels only                                  |
| `moderation_flags`   | id, message_id, label, score, status, reviewed_by                             | Review queue for flagged messages                                               |
| `ai_settings`        | server_id, channel_id, features enabled                                       | Opt-in switches                                                                 |

**Indexes and partitioning**

- `messages (channel_id, id DESC)` is the hot path for history queries.
- Do not partition `messages` in v1: the (channel_id, id DESC) index is enough at millions of rows. A partitioned table would also need the partition column in its primary key, so revisit it only if the benchmarks show a need.
- `members (user_id)` supports “which servers am I in” at login.
- Soft-delete messages (`deleted_at`) so replies keep working, and erase their content in the same step.
- Permissions are computed in the service from role bitfields plus channel overrides, and cached in Redis per (user, channel) with short TTLs and invalidation on role changes.

## AI features

AI runs in a separate worker that consumes the event stream, so chat latency never depends on a model. Every feature is opt-in per server and per channel, and DMs are excluded unless both users enable it.

| Feature                             | How it works                                                                                                                                                                                                                                                                            | Trigger                               |
| ----------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------- |
| Catch-up summary                    | Fetch unread messages since the user’s read position, chunk them, summarize each chunk, then merge into key points, decisions and mentions of the user                                                                                                                                  | User request (`POST /summary`)        |
| Semantic search                     | Worker embeds each new message and stores the vector in pgvector; a query embeds the text and returns the nearest messages, filtered by channel permissions. Postgres full-text search ships first as the baseline and fallback, and the two result lists can be merged (hybrid search) | User search                           |
| Moderation queue (stretch)          | Worker scores each new message for spam, scams and toxicity; flagged items enter `moderation_flags` for a human to review                                                                                                                                                               | Every new message in enabled channels |
| Ask-the-channel assistant (stretch) | Retrieve the most relevant messages with the same vector search, then answer from them and return links to the source messages                                                                                                                                                          | `@assistant` or `POST /ask`           |

**Pipeline**

1. The API publishes `message.create` to the event stream after the database commit.
2. The worker batches events, skips channels without opt-in and calls the embedding and classification models.
3. Results go to Postgres, and the worker emits `AI_RESULT` or a moderation notification through the gateway when a user is waiting on an answer.
4. Failures retry with backoff and land in a dead-letter queue; chat is unaffected.

**Model strategy**

- A model client trait with two implementations: a hosted API and a local model. A config switch chooses one per deployment. Pick the embedding model and its vector size before the first embedding is stored, because changing either later means re-embedding every message.
- Hosted models give better quality but send message text to a third party; local models keep data on the machine at lower quality. The README states this trade-off plainly.

**Privacy and cost controls**

- Opt-in per server and channel, with a visible indicator when AI is active.
- Retrieval respects permissions: a user can never get an answer drawn from a channel they cannot read.
- Per-user and per-server rate limits, result caching for summaries and batched embedding calls.
- Message text sent to a model is trimmed to what the task needs; no email addresses or tokens are ever included.

## Client and UI design

The client is a Tauri 2 app: a React and TypeScript UI in the webview, and a Rust core for everything the OS must handle. The UI follows a four-column chat layout: server rail, channel sidebar, message area and a collapsible member list.

**Screens**

| Screen             | Contents                                                                                            |
| ------------------ | --------------------------------------------------------------------------------------------------- |
| Login and register | Form, validation errors, session restore from the OS keychain                                       |
| Main layout        | Server rail (icons), channel sidebar (categories, unread badges), message area, member list         |
| Message area       | Virtualized message list, date dividers, reply previews, composer with attachments and emoji picker |
| Direct messages    | Same layout without the member list; DM list in place of the channel sidebar                        |
| Search overlay     | Keyword and semantic results with jump-to-message                                                   |
| Catch-up panel     | Summary of unread messages with links to the source messages                                        |
| Server settings    | Channels, roles and permissions, invites, AI opt-in switches                                        |
| Moderation queue   | Flagged messages with approve, delete and ban actions                                               |
| User settings      | Profile, theme, notifications, privacy                                                              |

**Core components**

- `MessageList` (virtualized, anchored to the bottom, loads older pages on scroll up)
- `MessageRow` (avatar, author, timestamp, Markdown content, attachments, reactions, hover toolbar)
- `Composer` (multi-line input, mentions, emoji, drag and drop upload, edit and reply modes)
- `ChannelSidebar`, `ServerRail`, `MemberList`, `PresenceDot`, `TypingIndicator`
- `Modal`, `ContextMenu`, `Toast` and form primitives from a headless component library

**Design tokens**

See [docs/design.md](design.md). The final design replaced the values first proposed here.

A light theme reuses the same token names with different values.

**State and data flow**

- REST responses are cached with TanStack Query; WebSocket events update that cache through reducers, so the UI has one source of truth.
- The first prototype uses the webview’s own WebSocket. Moving the connection into the Rust core (tokio-tungstenite, events forwarded over Tauri’s event system) is a later step that keeps the session alive across UI reloads.
- The Rust core also owns token storage in the OS keychain, native notifications, deep links and auto-update.
- "Keep me signed in on this computer" stores the refresh token in the OS keychain. Without it, the token stays in memory and closing the app signs the user out on that computer. The access token is never saved to disk.
- Only one copy of the app runs at a time, because two copies would share a refresh token that works only once. Opening it again focuses the existing window. Development builds have a setting that runs a second copy with its own sign-in.

**Memory rules for the webview**

A webview uses more memory than a native toolkit, so the client follows explicit rules and is benchmarked against them:

1. Virtualize every long list (messages, members, search results).
2. Keep only the active channel’s messages in memory plus a small cache of recent channels; evict the rest after a timeout.
3. Serve image thumbnails from the server and decode full-size images only on open.
4. Lazy-load attachments and embeds when they scroll into view.
5. Prefer CSS transitions to JavaScript animation, and avoid per-message heavy components.
6. Use one WebSocket for all servers, never one per server.

## Performance targets and benchmarking

The performance story is the project’s headline, so every claim comes from a reproducible benchmark that lives in the repo. Targets are set after the first baseline run, not guessed in advance; the table lists what is measured and how.

| Metric                                                | How it is measured                                                                 | Why it matters                                           |
| ----------------------------------------------------- | ---------------------------------------------------------------------------------- | -------------------------------------------------------- |
| Concurrent WebSocket connections per gateway instance | Load-test swarm opens N idle connections, records memory and CPU                   | Shows connection scaling                                 |
| Message delivery latency (p50, p95, p99)              | Bot sends a message with a timestamp, bots in the same channel record arrival time | The number users feel                                    |
| Throughput (messages per second)                      | Swarm ramps send rate until p99 latency crosses a threshold                        | Capacity of one machine                                  |
| History query time                                    | `GET /messages` on channels with 1M rows                                           | Validates the index design                               |
| Reconnect storm                                       | Drop 10,000 connections at once and resume all                                     | Tests resume logic and replay buffer                     |
| Client memory                                         | Resident memory after opening 5 servers and scrolling 10,000 messages              | The webview trade-off, compared against Discord’s client |
| Client scroll smoothness                              | Frame times while scrolling a long channel                                         | Validates virtualization                                 |
| AI pipeline lag                                       | Time from message create to embedding stored                                       | Shows the queue keeps up without touching chat latency   |

**Tooling**

- A `loadtest` crate in the workspace (Tokio-based bot swarm) with scenarios as config files.
- `criterion` micro-benchmarks for hot functions such as permission checks and event serialization.
- Postgres `EXPLAIN ANALYZE` plans for the main queries, checked into the repo.
- Metrics through `tracing` and Prometheus, with a Grafana dashboard captured in the benchmark report.
- A `BENCHMARKS.md` that states hardware, versions and commands, so anyone can rerun the numbers.

**Rule for the README.** Publish measured numbers with the machine they came from. Report a comparison with another product only when both were measured the same way.

## Codebase structure

One monorepo holds the Rust workspace, the Tauri app and the generated TypeScript types, so a protocol change lands in a single commit.

```text
murmur/
  Cargo.toml                 Rust workspace
  crates/
    common/                  IDs, errors, config, tracing setup
    protocol/                shared REST and WebSocket types (source of truth)
    db/                      sqlx queries, models, migrations runner
    auth/                    password hashing, tokens, sessions
    api/                     Axum REST service (binary)
    gateway/                 WebSocket gateway (binary)
    worker/                  AI and background jobs (binary)
    ai/                      model client trait, hosted and local implementations
    loadtest/                bot swarm and benchmark scenarios
    tests/                   network tests that run the real API and gateway
  apps/
    desktop/                 Tauri 2 app
      src-tauri/             Rust core: keychain, notifications, updater
      src/                   React + TypeScript UI
  packages/
    protocol-ts/             TypeScript types generated from crates/protocol
  migrations/                SQL migrations
  docs/                      this plan, ADRs, BENCHMARKS.md
  docker-compose.yml         Postgres, Redis, Floci (S3) for local development
  .github/workflows/         CI
```

**Rules for the workspace**

- `protocol` has no dependency on `api`, `gateway` or `db`; everything depends on it, never the reverse.
- Generated TypeScript lives in `packages/protocol-ts` and is committed; CI fails if regenerating it changes the files.
- Business logic sits in library crates (`auth`, `db`, `ai`); the three binaries are thin wiring around them.
- `sqlx` runs in offline mode in CI with the query metadata committed.

**Migrations**

- Plain SQL files in `migrations/`, managed with sqlx. Never edit a merged migration; add a new one.
- The API applies pending migrations at startup. sqlx takes a Postgres lock, so two API instances cannot clash. The gateway and worker never migrate.
- The backend owner approves every schema change, so migration numbers do not collide.
- CI runs all migrations on an empty database before the tests.
- `just up` starts Postgres, Redis and Floci, and `just dev` runs the services, so a new teammate needs no extra step. Moving migrations to a separate deploy step is a production concern, not a v1 one.

**Tooling and quality gates**

| Area              | Choice                                                                             |
| ----------------- | ---------------------------------------------------------------------------------- |
| Rust checks       | `cargo fmt`, `cargo clippy -D warnings`, `cargo test`                              |
| Integration tests | Real Postgres and Redis via containers, one test database per run                  |
| UI                | pnpm workspace, ESLint, Prettier, Vitest for unit tests                            |
| Local environment | `docker compose up` plus one `just` command per task                               |
| CI                | GitHub Actions: Rust checks, UI checks, type-generation check, build the Tauri app |
| Decisions         | Short ADRs in `docs/adr/` for each choice in this plan that changes                |

## Security and privacy

Security is designed in from the first milestone: every endpoint and every WebSocket event passes the same authentication and permission checks.

| Area           | Measure                                                                                                          |
| -------------- | ---------------------------------------------------------------------------------------------------------------- |
| Passwords      | Argon2id hashes, no plaintext anywhere, constant-time comparison                                                 |
| Sessions       | Short-lived access tokens, rotating refresh tokens stored hashed, revoke on logout and on reuse of an old token  |
| Transport      | TLS everywhere; secure WebSocket only in production                                                              |
| Authorization  | Permission bitfields plus channel overrides, checked server-side on every request and every outgoing event       |
| Input handling | Validate and size-limit all payloads; sanitize Markdown on render; never trust client-supplied IDs or timestamps |
| Rate limiting  | Per user, per IP and per route in Redis; separate limits for login, message sending and uploads                  |
| Uploads        | Content-type and size checks, pre-signed URLs with short expiry, files served from a separate origin             |
| Webview        | Strict Content Security Policy, minimal Tauri capability allow-list, no remote code loaded into the app          |
| Secrets        | Environment variables and a secrets manager in deployment; the desktop app stores tokens in the OS keychain      |
| Logging        | Structured logs with request IDs; never log tokens, passwords or message bodies                                  |
| Dependencies   | `cargo audit` and `cargo deny` in CI, lockfile committed                                                         |

**AI privacy rules**

- AI features are off by default and enabled per server and channel by someone with permission.
- Retrieval and summaries enforce the asking user’s permissions, so nothing leaks across channels.
- The README and settings page say which provider receives message text when a hosted model is used.
- Deleting a message also deletes its embedding and any cached summary that included it.

## Milestones

The plan runs 12 weeks in six two-week phases, each ending with a check that someone can run and see. Only must-have items count toward the exit checks; stretch items are built only if a phase finishes early. Weeks are counted from the start date, which is still to be set.

The chat core is usable by the end of week 6, so benchmarking in weeks 7 and 8 measures a real system, and AI features build on stable ingestion. Weeks 11 and 12 double as a buffer: unfinished must-haves from earlier phases land there before any polish or stretch work starts.

| Phase              | Deliverables                                                                                                                                                                                                            | Exit check                                                                                            |
| ------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| Foundation         | Auth, Postgres schema and migrations, REST skeleton, gateway that accepts connections, CI, `docker compose` environment                                                                                                 | Register, log in and create a server over REST; a WebSocket connects and heartbeats                   |
| Real-time chat     | Login and register screens, invites, channels, live messages (send, edit, delete, reply), message history route, resume, typing, presence, closing open WebSockets on logout, server rename and delete, profile editing | Two clients chat live; killing one connection and resuming loses no messages                          |
| Community features | Scrolling back through history, roles and permissions, channel categories, listing and revoking invites, mentions, DMs, read state. Stretch: reactions, attachments                                                     | A 10,000-message channel scrolls smoothly; a user without permission is blocked on every route        |
| Benchmarks         | Load-test crate, basic metrics, one round of tuning from the first results, `BENCHMARKS.md`                                                                                                                             | Published latency and connection numbers with hardware and commands                                   |
| AI pipeline        | Event stream, Postgres full-text search, embedding worker, semantic search, catch-up summaries, opt-in settings, reconciliation job for missed events                                                                   | Search finds the right message by meaning; a summary of a test channel is accurate and cites messages |
| Buffer and polish  | Unfinished must-haves, UI polish, README, architecture write-up, demo video. Stretch: moderation queue, ask-the-channel assistant                                                                                       | A new developer can clone, run and try every feature from the README                                  |

**Real-time chat build order.** If time runs out, the last group moves to the buffer weeks first.

1. Login and register screens, invites, channels, live messages and resume.
2. Typing, presence and closing open WebSockets on logout.
3. Leaving a server, server rename and delete, and profile editing.

**Real-time chat exit check.** A test in CI cuts one of two chatting clients while messages keep arriving, resumes it, and checks that every message arrives once and in order. A second test covers a failed resume and its refetch. The demo does the same with two app windows.

## Team and working agreement

Three people split the work by ownership and protect it with a fixed cut order.

| Person                          | Owns                                                           | Later                            |
| ------------------------------- | -------------------------------------------------------------- | -------------------------------- |
| A: Backend core                 | Auth, database and migrations, REST API, roles and permissions | AI worker: search and summaries  |
| B: Real-time and infrastructure | Gateway, Redis, presence, resume logic, Docker Compose, CI     | Load tests and benchmarks        |
| C: Client                       | Tauri shell, React UI, design system, message list             | AI screens: search and summaries |

**Working rules**

- Contract first. The first ticket of a milestone defines its types in the `protocol` crate, and the client builds against the generated TypeScript types with test fixtures until the real API is ready, so client work can start a milestone early. Changes to `protocol` need a review from the other two.
- Small tasks. Each task fits in one 3-hour session, branches live a few days at most, and every PR gets one review and green CI before merging.
- One 30-minute sync a week: what merged, what is blocked, and a demo of everything running together.
- Decisions that change the plan are written down as short notes in `docs/adr`.

**Cut order when behind**

1. Stretch items (reactions, attachments, moderation queue, assistant, outbox table, Slint client).
2. Load-test and dashboard extras, then UI polish.

Never cut: auth, real-time messaging with resume, permissions, search, summaries, and one published benchmark.

## Open questions and risks

**Open questions**

- Start date.
- Default AI provider: hosted API, local model, or both behind a config switch?
- Where will the demo run: a single VPS, or only locally with Docker Compose?
- Is the Tauri choice final after a one-weekend UI prototype, or does a Slint prototype run alongside it?

**Risks**

| Risk                                                       | Impact                                        | Mitigation                                                                                           |
| ---------------------------------------------------------- | --------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| Scope creep toward voice, video and bots                   | The 12 weeks slip and benchmarks never happen | The non-goals list is fixed; new ideas go to a Later list                                            |
| Webview memory use is higher than a native client          | Weakens the low-memory claim                  | Follow the memory rules, measure early, and publish honest numbers; Slint stays as a fallback client |
| Linux webview differences (WebKitGTK and graphics drivers) | Rendering bugs on some Linux machines         | Test on Windows, macOS and one Linux setup early; keep CSS conservative                              |
| Load-test results limited by one machine                   | Numbers look small or noisy                   | Report hardware with every result; run the swarm from a second machine                               |
| AI cost and privacy concerns                               | Surprise bills, user distrust                 | Opt-in controls, rate limits, caching, and a local-model option                                      |
| Real-time edge cases (reconnects, ordering, duplicates)    | Lost or duplicated messages                   | Nonces, time-ordered IDs, resume with a replay buffer, and a reconnect-storm test                    |
| Rust and async learning curve                              | Slower first weeks                            | Keep the first milestone small and prefer boring, well-documented crates                             |
