//! The text channels of a server. Who may change them is decided in [`crate::permissions`].

use std::collections::BTreeMap;

use murmur_protocol::{Channel, ChannelType, CreateChannelRequest, UpdateChannelRequest};
use sqlx::{PgExecutor, PgPool};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
use uuid::Uuid;

use crate::servers::LOCK_NOT_AVAILABLE;

/// The longest name, in code points.
const MAX_NAME_CHARS: usize = 50;
/// The longest topic, in code points.
const MAX_TOPIC_CHARS: usize = 200;

/// The constraint that keeps names unique within a server.
const UNIQUE_NAME: &str = "channels_server_id_name_key";

/// The details of a new channel, already checked against every input rule.
pub struct NewChannel {
    name: String,
}

impl NewChannel {
    /// Trims the name, then checks it.
    ///
    /// The error maps each invalid field to its message.
    pub fn parse(request: CreateChannelRequest) -> Result<Self, BTreeMap<String, String>> {
        let name = parse_name(&request.name).map_err(|message| field("name", message))?;
        Ok(Self { name })
    }
}

/// The changes to a channel, already checked against every input rule. A field that is `None`
/// stays as it is.
pub struct ChannelChanges {
    name: Option<String>,
    topic: Option<String>,
}

impl ChannelChanges {
    /// Trims both fields, then checks them.
    ///
    /// The error maps each invalid field to its message.
    pub fn parse(request: UpdateChannelRequest) -> Result<Self, BTreeMap<String, String>> {
        let mut errors = BTreeMap::new();
        let name = request.name.as_deref().map(parse_name).transpose();
        let name = name.unwrap_or_else(|message| {
            errors.extend(field("name", message));
            None
        });
        let topic = request.topic.as_deref().map(parse_topic).transpose();
        let topic = topic.unwrap_or_else(|message| {
            errors.extend(field("topic", message));
            None
        });
        if errors.is_empty() {
            Ok(Self { name, topic })
        } else {
            Err(errors)
        }
    }
}

fn field(name: &str, message: &str) -> BTreeMap<String, String> {
    BTreeMap::from([(name.to_owned(), message.to_owned())])
}

/// 1 to 50 code points, each a lower-case letter of any language, a number or a hyphen. Letters of
/// scripts without case, such as Chinese, count as lower-case, and so do the marks that many scripts
/// add to letters.
///
/// The name is saved in NFC, so that two names that look the same are the same name.
fn parse_name(name: &str) -> Result<String, &'static str> {
    let name: String = name.trim().nfc().collect();
    let allowed = |c: char| {
        (c == '-' || c.is_alphanumeric() || is_combining_mark(c)) && c.to_lowercase().eq([c])
    };
    if (1..=MAX_NAME_CHARS).contains(&name.chars().count()) && name.chars().all(allowed) {
        Ok(name)
    } else {
        Err("Use 1 to 50 lower-case letters, numbers and hyphens.")
    }
}

/// Up to 200 code points on one line. Empty means no topic.
fn parse_topic(topic: &str) -> Result<String, &'static str> {
    let topic = topic.trim();
    if topic.chars().count() <= MAX_TOPIC_CHARS && !topic.chars().any(char::is_control) {
        Ok(topic.to_owned())
    } else {
        Err("Use at most 200 characters, on one line.")
    }
}

/// Why a channel was not created or changed.
#[derive(Debug)]
pub enum ChannelError {
    /// The channel or its server no longer exists.
    NotFound,
    /// Another channel of the server has this name.
    NameTaken,
    /// The server has as many channels as allowed.
    LimitReached,
    /// Another request is changing the server. Trying again can work.
    Busy,
    /// The database failed.
    Other(sqlx::Error),
}

impl From<sqlx::Error> for ChannelError {
    fn from(error: sqlx::Error) -> Self {
        let Some(database_error) = error.as_database_error() else {
            return Self::Other(error);
        };
        if database_error.constraint() == Some(UNIQUE_NAME) {
            Self::NameTaken
        } else if database_error.code().as_deref() == Some(LOCK_NOT_AVAILABLE) {
            Self::Busy
        } else {
            Self::Other(error)
        }
    }
}

/// Lists every channel of a server, oldest first.
pub async fn list(db: impl PgExecutor<'_>, server_id: Uuid) -> sqlx::Result<Vec<Channel>> {
    let rows = sqlx::query!(
        "SELECT id, type AS kind, name, topic FROM channels WHERE server_id = $1 ORDER BY id",
        server_id,
    )
    .fetch_all(db)
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(Channel {
                id: row.id,
                kind: parse_type(&row.kind)?,
                name: row.name,
                topic: row.topic,
            })
        })
        .collect()
}

/// Saves a new text channel in a server, unless that would pass `max_channels`.
pub async fn create(
    db: &PgPool,
    server_id: Uuid,
    channel: NewChannel,
    max_channels: u32,
) -> Result<Channel, ChannelError> {
    let mut transaction = db.begin().await?;
    // Serialises everyone creating channels in this server, so that the count stays right. Never
    // waits for the lock: waiting requests hold a connection each, so one client sending many at
    // once could use up the pool for everyone.
    sqlx::query_scalar!(
        "SELECT id FROM servers WHERE id = $1 FOR NO KEY UPDATE NOWAIT",
        server_id,
    )
    .fetch_optional(&mut *transaction)
    .await?
    .ok_or(ChannelError::NotFound)?;
    // A separate statement, so that it sees what the previous holder of the lock saved.
    let count = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM channels WHERE server_id = $1"#,
        server_id,
    )
    .fetch_one(&mut *transaction)
    .await?;
    if count >= i64::from(max_channels) {
        return Err(ChannelError::LimitReached);
    }

    // Made only once the lock is held, so that the list stays in the order channels were saved.
    let channel = Channel {
        id: Uuid::now_v7(),
        kind: ChannelType::Text,
        name: channel.name,
        topic: String::new(),
    };
    sqlx::query!(
        "INSERT INTO channels (id, server_id, type, name) VALUES ($1, $2, 'text', $3)",
        channel.id,
        server_id,
        channel.name,
    )
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(channel)
}

/// A channel and the server it belongs to.
pub struct ServerChannel {
    pub server_id: Uuid,
    pub channel: Channel,
}

/// Applies the changes to a channel and returns all of it.
pub async fn update(
    db: &PgPool,
    channel_id: Uuid,
    changes: ChannelChanges,
) -> Result<ServerChannel, ChannelError> {
    let row = sqlx::query!(
        "UPDATE channels SET name = coalesce($2, name), topic = coalesce($3, topic)
         WHERE id = $1
         RETURNING server_id, type AS kind, name, topic",
        channel_id,
        changes.name,
        changes.topic,
    )
    .fetch_optional(db)
    .await?
    .ok_or(ChannelError::NotFound)?;
    Ok(ServerChannel {
        server_id: row.server_id,
        channel: Channel {
            id: channel_id,
            kind: parse_type(&row.kind)?,
            name: row.name,
            topic: row.topic,
        },
    })
}

/// Deletes a channel with all its messages. Returns its server, or `None` if it was already gone.
pub async fn delete(db: &PgPool, channel_id: Uuid) -> sqlx::Result<Option<Uuid>> {
    sqlx::query_scalar!(
        "DELETE FROM channels WHERE id = $1 RETURNING server_id",
        channel_id,
    )
    .fetch_optional(db)
    .await
}

pub(crate) fn parse_type(kind: &str) -> sqlx::Result<ChannelType> {
    match kind {
        "text" => Ok(ChannelType::Text),
        other => Err(sqlx::Error::Decode(
            format!("unknown channel type {other:?}").into(),
        )),
    }
}
