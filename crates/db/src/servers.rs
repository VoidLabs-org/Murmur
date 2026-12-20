use std::collections::BTreeMap;

use murmur_protocol::{Channel, ChannelType, CreateServerRequest, Server, ServerWithChannels};
use sqlx::PgPool;
use uuid::Uuid;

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

/// Saves a new server with its owner as a member and a `general` channel, or saves nothing.
pub async fn create(
    db: &PgPool,
    owner_id: Uuid,
    server: NewServer,
) -> sqlx::Result<ServerWithChannels> {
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

/// Lists the servers a user is a member of, oldest first.
pub async fn list_for_member(db: &PgPool, user_id: Uuid) -> sqlx::Result<Vec<Server>> {
    sqlx::query_as!(
        Server,
        "SELECT servers.id, servers.owner_id, servers.name
         FROM members JOIN servers ON servers.id = members.server_id
         WHERE members.user_id = $1
         ORDER BY members.server_id",
        user_id,
    )
    .fetch_all(db)
    .await
}
