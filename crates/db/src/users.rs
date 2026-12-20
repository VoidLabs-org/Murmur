use murmur_protocol::CurrentUser;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

/// Why [`create`] made no user.
#[derive(Debug)]
pub enum CreateUserError {
    EmailTaken,
    UsernameTaken,
    Other(anyhow::Error),
}

impl<E: Into<anyhow::Error>> From<E> for CreateUserError {
    fn from(error: E) -> Self {
        Self::Other(error.into())
    }
}

/// Saves a new user. The unique indexes decide what is taken, so simultaneous calls are safe.
pub async fn create(
    db: &mut PgConnection,
    user: &CurrentUser,
    password_hash: &str,
) -> Result<(), CreateUserError> {
    let result = sqlx::query!(
        "INSERT INTO users (id, username, display_name, email, password_hash)
         VALUES ($1, $2, $3, $4, $5)",
        user.id,
        user.username,
        user.display_name,
        user.email,
        password_hash,
    )
    .execute(db)
    .await;

    let Err(error) = result else { return Ok(()) };
    let constraint = error
        .as_database_error()
        .and_then(|error| error.constraint());
    Err(match constraint {
        Some("users_email_key") => CreateUserError::EmailTaken,
        Some("users_username_key") => CreateUserError::UsernameTaken,
        _ => error.into(),
    })
}

/// Finds a user's own account. It includes their email, so never show the result to anyone else.
pub async fn find_current(db: &PgPool, id: Uuid) -> sqlx::Result<Option<CurrentUser>> {
    sqlx::query_as!(
        CurrentUser,
        "SELECT id, username, display_name, email FROM users WHERE id = $1",
        id,
    )
    .fetch_optional(db)
    .await
}

/// Finds the user of a session, or returns `None` if the session has ended or expired.
///
/// It includes their email, so never show the result to anyone else.
pub async fn find_by_session(
    db: &PgPool,
    id: Uuid,
    session_id: Uuid,
) -> sqlx::Result<Option<CurrentUser>> {
    sqlx::query_as!(
        CurrentUser,
        "SELECT users.id, users.username, users.display_name, users.email
         FROM sessions JOIN users ON users.id = sessions.user_id
         WHERE sessions.id = $1 AND sessions.user_id = $2 AND sessions.expires_at > now()",
        session_id,
        id,
    )
    .fetch_optional(db)
    .await
}

/// A user and the hash to check their password against.
pub struct Credentials {
    pub user: CurrentUser,
    pub password_hash: String,
}

/// Finds the user with this email, whatever its capitals.
pub async fn find_credentials(db: &PgPool, email: &str) -> sqlx::Result<Option<Credentials>> {
    let row = sqlx::query!(
        "SELECT id, username, display_name, email, password_hash
         FROM users WHERE lower(email) = lower($1)",
        email,
    )
    .fetch_optional(db)
    .await?;
    Ok(row.map(|row| Credentials {
        user: CurrentUser {
            id: row.id,
            username: row.username,
            display_name: row.display_name,
            email: row.email,
        },
        password_hash: row.password_hash,
    }))
}
