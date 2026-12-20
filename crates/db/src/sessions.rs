use std::time::Duration;

use sqlx::PgConnection;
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
