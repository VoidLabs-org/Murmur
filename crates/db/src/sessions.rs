use std::time::Duration;

use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

pub struct NewSession<'a> {
    pub id: Uuid,
    pub user_id: Uuid,
    pub refresh_token_hash: &'a [u8],
    pub lifetime: Duration,
    pub user_agent: Option<&'a str>,
}

/// Saves a session that expires after its lifetime, by the database's clock.
pub async fn create(db: &mut PgConnection, session: NewSession<'_>) -> sqlx::Result<()> {
    sqlx::query!(
        "INSERT INTO sessions (id, user_id, refresh_token_hash, expires_at, user_agent)
         VALUES ($1, $2, $3, now() + make_interval(secs => $4), $5)",
        session.id,
        session.user_id,
        session.refresh_token_hash,
        session.lifetime.as_secs_f64(),
        session.user_agent,
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Swaps the refresh token hash and restarts the session's lifetime, then returns its user.
///
/// Returns `None` if the session is gone or expired, or if `old_hash` is not its current hash. The
/// check and the swap are one statement, so only one of several simultaneous calls can succeed.
pub async fn rotate(
    db: &PgPool,
    id: Uuid,
    old_hash: &[u8],
    new_hash: &[u8],
    lifetime: Duration,
) -> sqlx::Result<Option<Uuid>> {
    sqlx::query_scalar!(
        "UPDATE sessions
         SET refresh_token_hash = $3, expires_at = now() + make_interval(secs => $4)
         WHERE id = $1 AND refresh_token_hash = $2 AND expires_at > now()
         RETURNING user_id",
        id,
        old_hash,
        new_hash,
        lifetime.as_secs_f64(),
    )
    .fetch_optional(db)
    .await
}

/// Ends a session. Does nothing if it has already ended.
pub async fn delete(db: &PgPool, id: Uuid) -> sqlx::Result<()> {
    sqlx::query!("DELETE FROM sessions WHERE id = $1", id)
        .execute(db)
        .await?;
    Ok(())
}
