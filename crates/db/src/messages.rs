use std::collections::BTreeMap;

use murmur_protocol::{Message, MessageText, SendMessageRequest, User};
use sqlx::PgPool;
use uuid::Uuid;

use crate::page::Page;

/// The longest message, in characters. A character is a Unicode code point, which is also what
/// the client counts with `Array.from(text).length`.
pub const MAX_MESSAGE_LENGTH: usize = 4000;

/// A message to send, already checked against every input rule.
pub struct NewMessage {
    content: MessageText,
    nonce: Uuid,
}

impl NewMessage {
    /// Checks the text. It is kept as written, because spaces can matter in Markdown.
    ///
    /// The error maps each invalid field to its message, which never quotes the text.
    pub fn parse(request: SendMessageRequest) -> Result<Self, BTreeMap<String, String>> {
        let text = request.content.expose();
        let mut errors = BTreeMap::new();
        if text.trim().is_empty() {
            errors.insert("content", "Write a message.".to_owned());
        } else if text.chars().count() > MAX_MESSAGE_LENGTH {
            let error = format!("Use at most {MAX_MESSAGE_LENGTH} characters.");
            errors.insert("content", error);
        } else if text.contains('\0') {
            // Postgres cannot store it.
            errors.insert("content", "Remove the null characters.".to_owned());
        }
        if request.reply_to_id.is_some() {
            // Refused rather than ignored, so that a reply is never saved as a plain message.
            errors.insert("reply_to_id", "Replies are not available yet.".to_owned());
        }

        if errors.is_empty() {
            Ok(Self {
                content: request.content,
                nonce: request.nonce,
            })
        } else {
            Err(errors
                .into_iter()
                .map(|(field, error)| (field.to_owned(), error))
                .collect())
        }
    }
}

/// What [`send`] did.
#[derive(Debug)]
pub struct Sent {
    pub message: Message,
    /// False if an earlier request with the same nonce already saved the message.
    pub is_new: bool,
}

/// Saves a message, unless its author already sent one with the same nonce to this channel. Either
/// way it returns the saved message, or `None` if the channel does not exist.
///
/// Check first that the author can send messages in the channel.
pub async fn send(
    db: &PgPool,
    channel_id: Uuid,
    author_id: Uuid,
    message: NewMessage,
) -> sqlx::Result<Option<Sent>> {
    let mut transaction = db.begin().await?;
    // Messages of a channel are saved one at a time, so that they commit in the order of their IDs.
    // Otherwise a message could appear after a newer one, and a client paging with `after` would
    // miss it. The lock is held only for one insert and one read, so waiting for it is short. It
    // also keeps the channel from being deleted meanwhile.
    let locked = sqlx::query!(
        "SELECT id FROM channels WHERE id = $1 FOR NO KEY UPDATE",
        channel_id,
    )
    .fetch_optional(&mut *transaction)
    .await?;
    if locked.is_none() {
        return Ok(None);
    }
    // Postgres makes the ID once the lock is held, so that the clocks of API instances cannot
    // disagree about the order.
    let inserted = sqlx::query!(
        "INSERT INTO messages (id, channel_id, author_id, content, nonce)
         VALUES (uuidv7(), $1, $2, $3, $4)
         ON CONFLICT (channel_id, author_id, nonce) DO NOTHING",
        channel_id,
        author_id,
        message.content.expose(),
        message.nonce,
    )
    .execute(&mut *transaction)
    .await?;
    // A separate statement, so that it sees a message that an earlier request saved. It runs before
    // the commit, so that a new message is never saved without the caller learning about it.
    let saved = sqlx::query_as!(
        MessageRow,
        "SELECT messages.id, messages.channel_id, messages.content, messages.nonce,
                users.id AS author_id, users.username, users.display_name
         FROM messages JOIN users ON users.id = messages.author_id
         WHERE messages.channel_id = $1 AND messages.author_id = $2 AND messages.nonce = $3",
        channel_id,
        author_id,
        message.nonce,
    )
    .fetch_optional(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(saved.map(|saved| Sent {
        message: saved.into(),
        is_new: inserted.rows_affected() == 1,
    }))
}

/// Lists one page of a channel's messages, always newest first.
///
/// Check first that the user can read the channel.
pub async fn history(db: &PgPool, channel_id: Uuid, page: Page) -> sqlx::Result<Vec<Message>> {
    let limit = i64::from(page.limit);
    let before = page.before.unwrap_or(Uuid::max());
    let rows = if let Some(after) = page.after {
        // The page starts right after the cursor, so read forwards from it.
        let mut rows = sqlx::query_as!(
            MessageRow,
            "SELECT messages.id, messages.channel_id, messages.content, messages.nonce,
                    users.id AS author_id, users.username, users.display_name
             FROM messages JOIN users ON users.id = messages.author_id
             WHERE messages.channel_id = $1 AND messages.id > $2 AND messages.id < $3
             ORDER BY messages.id
             LIMIT $4",
            channel_id,
            after,
            before,
            limit,
        )
        .fetch_all(db)
        .await?;
        rows.reverse();
        rows
    } else {
        sqlx::query_as!(
            MessageRow,
            "SELECT messages.id, messages.channel_id, messages.content, messages.nonce,
                    users.id AS author_id, users.username, users.display_name
             FROM messages JOIN users ON users.id = messages.author_id
             WHERE messages.channel_id = $1 AND messages.id < $2
             ORDER BY messages.id DESC
             LIMIT $3",
            channel_id,
            before,
            limit,
        )
        .fetch_all(db)
        .await?
    };
    Ok(rows.into_iter().map(Message::from).collect())
}

/// A message as every query here reads it.
struct MessageRow {
    id: Uuid,
    channel_id: Uuid,
    content: String,
    nonce: Uuid,
    author_id: Uuid,
    username: String,
    display_name: String,
}

impl From<MessageRow> for Message {
    fn from(row: MessageRow) -> Self {
        Self {
            id: row.id,
            channel_id: row.channel_id,
            author: User {
                id: row.author_id,
                username: row.username,
                display_name: row.display_name,
            },
            content: row.content.into(),
            nonce: row.nonce,
            // Editing and replies come later.
            edited_at_ms: None,
            reply_to: None,
        }
    }
}
