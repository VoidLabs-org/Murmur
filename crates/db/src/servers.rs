use std::collections::BTreeMap;

use murmur_protocol::{Channel, ChannelType, CreateServerRequest, Server, ServerWithChannels};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::page::Page;

/// The Postgres error code when `NOWAIT` finds a row already locked.
const LOCK_NOT_AVAILABLE: &str = "55P03";

/// The details of a new server, already checked against every input rule.
pub struct NewServer {
    name: String,
}

impl NewServer {
    /// Trims the name, then checks it.
    ///
    /// The error maps each invalid field to its message.
    pub fn parse(request: CreateServerRequest) -> Result<Self, BTreeMap<String, String>> {
        let name = request.name.trim();
        if (1..=100).contains(&name.chars().count()) && !name.chars().any(char::is_control) {
            Ok(Self {
                name: name.to_owned(),
            })
        } else {
            Err(BTreeMap::from([(
                "name".to_owned(),
                "Use 1 to 100 characters.".to_owned(),
            )]))
        }
    }
}

/// Why [`create`] made no server.
#[derive(Debug)]
pub enum CreateServerError {
    /// The user is already a member of as many servers as allowed.
    LimitReached,
    /// Another request is changing the same user's memberships. Trying again can work.
    Busy,
    Other(sqlx::Error),
}

impl From<sqlx::Error> for CreateServerError {
    fn from(error: sqlx::Error) -> Self {
        Self::Other(error)
    }
}

/// Saves a new server with its owner as a member and a `general` channel, or saves nothing.
pub async fn create(
    db: &PgPool,
    owner_id: Uuid,
    server: NewServer,
    max_servers: u32,
) -> Result<ServerWithChannels, CreateServerError> {
    let mut transaction = db.begin().await?;
    let memberships = lock_and_count_memberships(&mut transaction, owner_id)
        .await?
        .ok_or(CreateServerError::Busy)?;
    if memberships >= i64::from(max_servers) {
        return Err(CreateServerError::LimitReached);
    }

    // Make the IDs only once the lock is held. Otherwise a newer server could be saved first, and a
    // client paging with `after` would miss this one.
    let server = Server {
        id: Uuid::now_v7(),
        owner_id,
        name: server.name,
    };
    let general = Channel {
        id: Uuid::now_v7(),
        kind: ChannelType::Text,
        name: "general".to_owned(),
        topic: String::new(),
    };

    sqlx::query!(
        "INSERT INTO servers (id, owner_id, name) VALUES ($1, $2, $3)",
        server.id,
        server.owner_id,
        server.name,
    )
    .execute(&mut *transaction)
    .await?;
    sqlx::query!(
        "INSERT INTO members (server_id, user_id) VALUES ($1, $2)",
        server.id,
        owner_id,
    )
    .execute(&mut *transaction)
    .await?;
    sqlx::query!(
        "INSERT INTO channels (id, server_id, type, name) VALUES ($1, $2, 'text', $3)",
        general.id,
        server.id,
        general.name,
    )
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;

    Ok(ServerWithChannels {
        server,
        channels: vec![general],
    })
}

/// Counts the servers a user is a member of. Until the transaction ends, other calls for the same
/// user return `None`, so call this before adding a membership to keep the user within the limit.
pub(crate) async fn lock_and_count_memberships(
    transaction: &mut PgConnection,
    user_id: Uuid,
) -> sqlx::Result<Option<i64>> {
    // Never wait for the lock: waiting requests hold a connection each, so one user could use up
    // the pool for everyone.
    let locked = sqlx::query!(
        "SELECT id FROM users WHERE id = $1 FOR NO KEY UPDATE NOWAIT",
        user_id,
    )
    .fetch_optional(&mut *transaction)
    .await;
    if let Err(error) = locked {
        let code = error.as_database_error().and_then(|error| error.code());
        return if code.as_deref() == Some(LOCK_NOT_AVAILABLE) {
            Ok(None)
        } else {
            Err(error)
        };
    }

    // A separate statement, so that it sees what the previous holder of the lock saved.
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM members WHERE user_id = $1"#,
        user_id,
    )
    .fetch_one(transaction)
    .await
    .map(Some)
}

/// Lists one page of the servers a user is a member of, always oldest first.
pub async fn list_for_member(db: &PgPool, user_id: Uuid, page: Page) -> sqlx::Result<Vec<Server>> {
    let limit = i64::from(page.limit);
    if let (Some(before), None) = (page.before, page.after) {
        // The page next to the cursor holds the newest of the older servers, so read backwards.
        let mut servers = sqlx::query_as!(
            Server,
            "SELECT servers.id, servers.owner_id, servers.name
             FROM members JOIN servers ON servers.id = members.server_id
             WHERE members.user_id = $1 AND members.server_id < $2
             ORDER BY members.server_id DESC
             LIMIT $3",
            user_id,
            before,
            limit,
        )
        .fetch_all(db)
        .await?;
        servers.reverse();
        return Ok(servers);
    }
    sqlx::query_as!(
        Server,
        "SELECT servers.id, servers.owner_id, servers.name
         FROM members JOIN servers ON servers.id = members.server_id
         WHERE members.user_id = $1 AND members.server_id > $2 AND members.server_id < $3
         ORDER BY members.server_id
         LIMIT $4",
        user_id,
        page.after.unwrap_or(Uuid::nil()),
        page.before.unwrap_or(Uuid::max()),
        limit,
    )
    .fetch_all(db)
    .await
}

/// Lists every server a user is a member of, each with all its channels, both oldest first.
///
/// It has no pages, because the number of servers per user is limited.
pub async fn list_with_channels_for_member(
    db: &PgPool,
    user_id: Uuid,
) -> sqlx::Result<Vec<ServerWithChannels>> {
    // One statement, so that the servers and channels are from the same moment.
    let rows = sqlx::query!(
        r#"SELECT servers.id, servers.owner_id, servers.name,
                  channels.id AS "channel_id?", channels.type AS "channel_type?",
                  channels.name AS "channel_name?"
           FROM members
           JOIN servers ON servers.id = members.server_id
           LEFT JOIN channels ON channels.server_id = servers.id
           WHERE members.user_id = $1
           ORDER BY members.server_id, channels.id"#,
        user_id,
    )
    .fetch_all(db)
    .await?;

    let mut servers: Vec<ServerWithChannels> = Vec::new();
    for row in rows {
        if servers.last().is_none_or(|last| last.server.id != row.id) {
            servers.push(ServerWithChannels {
                server: Server {
                    id: row.id,
                    owner_id: row.owner_id,
                    name: row.name,
                },
                channels: Vec::new(),
            });
        }
        // A server without channels has one row, with none of these.
        if let (Some(id), Some(kind), Some(name), Some(server)) = (
            row.channel_id,
            row.channel_type,
            row.channel_name,
            servers.last_mut(),
        ) {
            let kind = parse_channel_type(&kind)?;
            server.channels.push(Channel {
                id,
                kind,
                name,
                // Topics are not saved yet.
                topic: String::new(),
            });
        }
    }
    Ok(servers)
}

fn parse_channel_type(kind: &str) -> sqlx::Result<ChannelType> {
    match kind {
        "text" => Ok(ChannelType::Text),
        other => Err(sqlx::Error::Decode(
            format!("unknown channel type {other:?}").into(),
        )),
    }
}

/// Reads one server with all its channels, oldest first, or `None` if it does not exist.
pub(crate) async fn find_with_channels(
    connection: &mut PgConnection,
    server_id: Uuid,
) -> sqlx::Result<Option<ServerWithChannels>> {
    let Some(server) = sqlx::query_as!(
        Server,
        "SELECT id, owner_id, name FROM servers WHERE id = $1",
        server_id,
    )
    .fetch_optional(&mut *connection)
    .await?
    else {
        return Ok(None);
    };
    let rows = sqlx::query!(
        "SELECT id, type AS kind, name FROM channels WHERE server_id = $1 ORDER BY id",
        server_id,
    )
    .fetch_all(connection)
    .await?;
    let mut channels = Vec::with_capacity(rows.len());
    for row in rows {
        channels.push(Channel {
            id: row.id,
            kind: parse_channel_type(&row.kind)?,
            name: row.name,
            // Topics are not saved yet.
            topic: String::new(),
        });
    }
    Ok(Some(ServerWithChannels { server, channels }))
}
