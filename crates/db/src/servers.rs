use std::collections::BTreeMap;

use murmur_protocol::{Channel, ChannelType, CreateServerRequest, Server, ServerWithChannels};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::page::Page;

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
    let server = Server {
        id: Uuid::now_v7(),
        owner_id,
        name: server.name,
    };
    let general = Channel {
        id: Uuid::now_v7(),
        kind: ChannelType::Text,
        name: "general".to_owned(),
    };

    let mut transaction = db.begin().await?;
    if lock_and_count_memberships(&mut transaction, owner_id).await? >= i64::from(max_servers) {
        return Err(CreateServerError::LimitReached);
    }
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
/// user wait, so call this before adding a membership to keep the user within the limit.
async fn lock_and_count_memberships(
    transaction: &mut PgConnection,
    user_id: Uuid,
) -> sqlx::Result<i64> {
    // The count must be a second statement: one that waited for the lock would still count the
    // members from before it waited.
    sqlx::query!(
        "SELECT id FROM users WHERE id = $1 FOR NO KEY UPDATE",
        user_id,
    )
    .fetch_optional(&mut *transaction)
    .await?;
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM members WHERE user_id = $1"#,
        user_id,
    )
    .fetch_one(transaction)
    .await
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
