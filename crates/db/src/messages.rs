use std::collections::BTreeMap;

use murmur_protocol::{
    EditMessageRequest, Message, MessageText, OriginalMessage, ReplyPreview, SendMessageRequest,
    User,
};
use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

use crate::page::Page;

/// The longest message, in characters. A character is a Unicode code point, which is also what
/// the client counts with `Array.from(text).length`.
pub const MAX_MESSAGE_LENGTH: usize = 4000;

/// A message to send, already checked against every input rule.
pub struct NewMessage {
    content: MessageText,
    nonce: Uuid,
    reply_to_id: Option<Uuid>,
}

impl NewMessage {
    /// Checks the text. It is kept as written, because spaces can matter in Markdown.
    ///
    /// The error maps each invalid field to its message, which never quotes the text.
    pub fn parse(request: SendMessageRequest) -> Result<Self, BTreeMap<String, String>> {
        check_text(&request.content)?;
        Ok(Self {
            content: request.content,
            nonce: request.nonce,
            reply_to_id: request.reply_to_id,
        })
    }

    pub fn nonce(&self) -> Uuid {
        self.nonce
    }
}

/// The new text of a message, already checked against every input rule.
pub struct NewText(MessageText);

impl NewText {
    /// Checks the text by the same rules as a new message.
    pub fn parse(request: EditMessageRequest) -> Result<Self, BTreeMap<String, String>> {
        check_text(&request.content)?;
        Ok(Self(request.content))
    }
}

fn check_text(content: &MessageText) -> Result<(), BTreeMap<String, String>> {
    let text = content.expose();
    let error = if text.trim().is_empty() {
        "Write a message.".to_owned()
    } else if text.chars().count() > MAX_MESSAGE_LENGTH {
        format!("Use at most {MAX_MESSAGE_LENGTH} characters.")
    } else if text.contains('\0') {
        // Postgres cannot store it.
        "Remove the null characters.".to_owned()
    } else {
        return Ok(());
    };
    Err(BTreeMap::from([("content".to_owned(), error)]))
}

/// Reads messages that are not deleted, as [`MessageRow`]s. Takes the rest of the query, starting
/// inside its `WHERE`, and its parameters.
macro_rules! select_messages {
    ($rest:tt, $($parameter:expr),+ $(,)?) => {
        sqlx::query_as!(
            MessageRow,
            // The preview holds the first 200 characters of the original.
            r#"SELECT messages.id, messages.channel_id, messages.content, messages.nonce,
                      (extract(epoch FROM messages.edited_at) * 1000)::bigint AS "edited_at_ms?",
                      messages.reply_to_id,
                      users.id AS author_id, users.username, users.display_name,
                      left(original.content, 200) AS "original_content?",
                      (extract(epoch FROM original.edited_at) * 1000)::bigint
                          AS "original_edited_at_ms?",
                      original_author.id AS "original_author_id?",
                      original_author.username AS "original_username?",
                      original_author.display_name AS "original_display_name?"
               FROM messages
               JOIN users ON users.id = messages.author_id
               LEFT JOIN messages AS original
                   ON original.channel_id = messages.channel_id
                   AND original.id = messages.reply_to_id
                   AND original.deleted_at IS NULL
               LEFT JOIN users AS original_author ON original_author.id = original.author_id
               WHERE messages.deleted_at IS NULL AND "# + $rest,
            $($parameter),+
        )
    };
}

/// What [`send`] did.
#[derive(Debug)]
pub struct Sent {
    pub message: Message,
    /// False if an earlier request with the same nonce already saved the message.
    pub is_new: bool,
}

/// Why [`send`] returned no message.
#[derive(Debug)]
pub enum SendError {
    /// The channel does not exist, or an earlier request sent this message and it was deleted since.
    NotFound,
    /// The message to reply to is not in this channel, or was deleted.
    OriginalNotFound,
    Other(sqlx::Error),
}

impl From<sqlx::Error> for SendError {
    fn from(error: sqlx::Error) -> Self {
        Self::Other(error)
    }
}

/// Returns the message its author already sent with this nonce to this channel, or `None` if there
/// is none or it was deleted.
///
/// Check first that the author can send messages in the channel.
pub async fn find_sent(
    db: impl PgExecutor<'_>,
    channel_id: Uuid,
    author_id: Uuid,
    nonce: Uuid,
) -> sqlx::Result<Option<Message>> {
    let sent = select_messages!(
        "messages.channel_id = $1 AND messages.author_id = $2 AND messages.nonce = $3",
        channel_id,
        author_id,
        nonce,
    )
    .fetch_optional(db)
    .await?;
    Ok(sent.map(Message::from))
}

/// Saves a message, unless its author already sent one with the same nonce to this channel. Either
/// way it returns the saved message.
///
/// Check first that the author can send messages in the channel.
pub async fn send(
    db: &PgPool,
    channel_id: Uuid,
    author_id: Uuid,
    message: NewMessage,
) -> Result<Sent, SendError> {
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
        return Err(SendError::NotFound);
    }
    // Postgres makes the ID once the lock is held, so that the clocks of API instances cannot
    // disagree about the order.
    let inserted = sqlx::query!(
        "INSERT INTO messages (id, channel_id, author_id, content, nonce, reply_to_id)
         SELECT uuidv7(), $1, $2, $3, $4, $5
         WHERE $5::uuid IS NULL OR EXISTS (
             SELECT FROM messages WHERE channel_id = $1 AND id = $5 AND deleted_at IS NULL
         )
         ON CONFLICT (channel_id, author_id, nonce) DO NOTHING",
        channel_id,
        author_id,
        message.content.expose(),
        message.nonce,
        message.reply_to_id,
    )
    .execute(&mut *transaction)
    .await?;
    // A separate statement, so that it sees a message that an earlier request saved. It runs before
    // the commit, so that a new message is never saved without the caller learning about it.
    let saved = find_sent(&mut *transaction, channel_id, author_id, message.nonce).await?;
    let Some(saved) = saved else {
        // Sending a message again must not blame its original, whatever happened to that since.
        let was_sent = sqlx::query_scalar!(
            r#"SELECT EXISTS (
                   SELECT FROM messages WHERE channel_id = $1 AND author_id = $2 AND nonce = $3
               ) AS "exists!""#,
            channel_id,
            author_id,
            message.nonce,
        )
        .fetch_one(&mut *transaction)
        .await?;
        return Err(if was_sent {
            SendError::NotFound
        } else {
            SendError::OriginalNotFound
        });
    };
    transaction.commit().await?;
    Ok(Sent {
        message: saved,
        is_new: inserted.rows_affected() == 1,
    })
}

/// Returns who wrote a message, or `None` if it does not exist or was deleted.
pub async fn find_author(
    db: &PgPool,
    channel_id: Uuid,
    message_id: Uuid,
) -> sqlx::Result<Option<Uuid>> {
    sqlx::query_scalar!(
        "SELECT author_id FROM messages
         WHERE channel_id = $1 AND id = $2 AND deleted_at IS NULL",
        channel_id,
        message_id,
    )
    .fetch_optional(db)
    .await
}

/// Replaces a message's text and returns the message, or `None` if it does not exist or was
/// deleted.
///
/// Check first that the user can edit it.
pub async fn edit(
    db: &PgPool,
    channel_id: Uuid,
    message_id: Uuid,
    text: NewText,
) -> sqlx::Result<Option<Message>> {
    let mut transaction = db.begin().await?;
    // Each edit is at least a millisecond after the last one, even if the clock was set back, so
    // that clients can tell which of two is newer. `now()` would not do: it is when the
    // transaction started, before it waited for another edit.
    sqlx::query!(
        "UPDATE messages
         SET content = $3,
             edited_at = greatest(clock_timestamp(), edited_at + interval '1 millisecond')
         WHERE channel_id = $1 AND id = $2 AND deleted_at IS NULL",
        channel_id,
        message_id,
        text.0.expose(),
    )
    .execute(&mut *transaction)
    .await?;
    let edited = select_messages!(
        "messages.channel_id = $1 AND messages.id = $2",
        channel_id,
        message_id,
    )
    .fetch_optional(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(edited.map(Message::from))
}

/// Deletes a message and erases its text. Returns false if it does not exist or was deleted already.
///
/// Check first that the user can delete it.
pub async fn delete(db: &PgPool, channel_id: Uuid, message_id: Uuid) -> sqlx::Result<bool> {
    let deleted = sqlx::query!(
        "UPDATE messages SET deleted_at = now(), content = ''
         WHERE channel_id = $1 AND id = $2 AND deleted_at IS NULL",
        channel_id,
        message_id,
    )
    .execute(db)
    .await?;
    Ok(deleted.rows_affected() == 1)
}

/// Lists one page of a channel's messages, always newest first.
///
/// Check first that the user can read the channel.
pub async fn history(db: &PgPool, channel_id: Uuid, page: Page) -> sqlx::Result<Vec<Message>> {
    let limit = i64::from(page.limit);
    let before = page.before.unwrap_or(Uuid::max());
    let rows = if let Some(after) = page.after {
        // The page starts right after the cursor, so read forwards from it.
        let mut rows = select_messages!(
            "messages.channel_id = $1 AND messages.id > $2 AND messages.id < $3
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
        select_messages!(
            "messages.channel_id = $1 AND messages.id < $2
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
    edited_at_ms: Option<i64>,
    reply_to_id: Option<Uuid>,
    author_id: Uuid,
    username: String,
    display_name: String,
    /// The original is there only if this is a reply and the original is not deleted.
    original_content: Option<String>,
    /// Also null if the original was never edited.
    original_edited_at_ms: Option<i64>,
    original_author_id: Option<Uuid>,
    original_username: Option<String>,
    original_display_name: Option<String>,
}

impl MessageRow {
    fn take_original(&mut self) -> Option<OriginalMessage> {
        Some(OriginalMessage {
            author: User {
                id: self.original_author_id?,
                username: self.original_username.take()?,
                display_name: self.original_display_name.take()?,
            },
            content: self.original_content.take()?.into(),
            edited_at_ms: self.original_edited_at_ms,
        })
    }
}

impl From<MessageRow> for Message {
    fn from(mut row: MessageRow) -> Self {
        let original = row.take_original();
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
            edited_at_ms: row.edited_at_ms,
            reply_to: row.reply_to_id.map(|message_id| ReplyPreview {
                message_id,
                original,
            }),
        }
    }
}
