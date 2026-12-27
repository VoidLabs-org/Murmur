use murmur_protocol::{Invite, InviteExpiry, Secret, ServerWithChannels, User};
use sqlx::PgPool;
use uuid::Uuid;

use crate::servers::{find_with_channels, lock_and_count_memberships};

/// Letters and digits.
const CODE_ALPHABET: &[u8; 62] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// About 95 random bits. Without dashes and shorter than a UUID, so it is never one (ADR-0003).
const CODE_LENGTH: usize = 16;

/// The uses an invite can have besides unlimited.
pub const ALLOWED_MAX_USES: [u32; 3] = [1, 10, 100];

/// Makes an unguessable code of letters and digits.
fn generate_code() -> anyhow::Result<String> {
    let mut code = String::with_capacity(CODE_LENGTH);
    let mut bytes = [0; 32];
    while code.len() < CODE_LENGTH {
        getrandom::fill(&mut bytes)?;
        // 256 is not a multiple of 62, so skip the bytes that would favour the first characters.
        let usable = 62 * (256 / 62);
        code.extend(
            bytes
                .iter()
                .filter(|byte| usize::from(**byte) < usable)
                .map(|byte| char::from(CODE_ALPHABET[usize::from(*byte) % 62]))
                .take(CODE_LENGTH - code.len()),
        );
    }
    Ok(code)
}

/// Saves an invite for a server whose owner has been checked already.
pub async fn create(
    db: &PgPool,
    server_id: Uuid,
    creator_id: Uuid,
    expires_in: InviteExpiry,
    max_uses: Option<u32>,
) -> anyhow::Result<Invite> {
    let days: Option<i32> = match expires_in {
        InviteExpiry::OneDay => Some(1),
        InviteExpiry::SevenDays => Some(7),
        InviteExpiry::Never => None,
    };
    let max_uses = max_uses.map(i32::try_from).transpose()?;
    let code = generate_code()?;
    let row = sqlx::query!(
        r#"INSERT INTO invites (code, server_id, creator_id, expires_at, max_uses)
           VALUES ($1, $2, $3, now() + make_interval(days => $4), $5)
           RETURNING (extract(epoch FROM expires_at) * 1000)::bigint AS "expires_at_ms?""#,
        code,
        server_id,
        creator_id,
        days,
        max_uses,
    )
    .fetch_one(db)
    .await?;
    Ok(Invite {
        code: Secret::from(code),
        expires_at_ms: row.expires_at_ms,
        max_uses: max_uses.map(u32::try_from).transpose()?,
    })
}

/// Why [`accept`] joined no server.
#[derive(Debug)]
pub enum AcceptError {
    /// The code is unknown, expired or used up. One error for all three, so that a guesser learns
    /// nothing.
    Invalid,
    /// The user is a member of as many servers as allowed.
    ServerLimitReached,
    /// The server has as many members as allowed.
    ServerFull,
    /// Another request is changing the same user's memberships. Trying again can work.
    Busy,
    Other(sqlx::Error),
}

impl From<sqlx::Error> for AcceptError {
    fn from(error: sqlx::Error) -> Self {
        Self::Other(error)
    }
}

/// What [`accept`] did.
#[derive(Debug)]
pub struct Accepted {
    pub server: ServerWithChannels,
    /// The new member, or `None` if the user was a member already, so nothing changed.
    pub new_member: Option<User>,
}

/// Makes the user a member of the invite's server and counts a use, or changes nothing.
///
/// A user who is a member already gets the server back, and no use is counted, even if the invite
/// has expired or is used up.
pub async fn accept(
    db: &PgPool,
    user_id: Uuid,
    code: &str,
    max_servers: u32,
    max_members: u32,
) -> Result<Accepted, AcceptError> {
    let mut transaction = db.begin().await?;
    // The same lock as creating a server, so that the user's limit holds for both.
    let memberships = lock_and_count_memberships(&mut transaction, user_id)
        .await?
        .ok_or(AcceptError::Busy)?;

    let server_id = sqlx::query_scalar!("SELECT server_id FROM invites WHERE code = $1", code)
        .fetch_optional(&mut *transaction)
        .await?
        .ok_or(AcceptError::Invalid)?;

    let already_member = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM members WHERE server_id = $1 AND user_id = $2) AS "exists!""#,
        server_id,
        user_id,
    )
    .fetch_one(&mut *transaction)
    .await?;
    let new_member = if already_member {
        None
    } else {
        // Serialises everyone joining this server, so that the member count stays right. The
        // server can be gone if it was deleted since the invite was read.
        sqlx::query_scalar!(
            "SELECT id FROM servers WHERE id = $1 FOR NO KEY UPDATE",
            server_id,
        )
        .fetch_optional(&mut *transaction)
        .await?
        .ok_or(AcceptError::Invalid)?;

        // One statement checks and counts the use, so that concurrent requests cannot pass the
        // limit. A request that waits for another one re-checks the row afterwards.
        let counted = sqlx::query_scalar!(
            "UPDATE invites SET uses = uses + 1
             WHERE code = $1
               AND (expires_at IS NULL OR expires_at > now())
               AND (max_uses IS NULL OR uses < max_uses)
             RETURNING uses",
            code,
        )
        .fetch_optional(&mut *transaction)
        .await?;
        if counted.is_none() {
            return Err(AcceptError::Invalid);
        }

        if memberships >= i64::from(max_servers) {
            return Err(AcceptError::ServerLimitReached);
        }
        let members = sqlx::query_scalar!(
            r#"SELECT count(*) AS "count!" FROM members WHERE server_id = $1"#,
            server_id,
        )
        .fetch_one(&mut *transaction)
        .await?;
        if members >= i64::from(max_members) {
            return Err(AcceptError::ServerFull);
        }
        sqlx::query!(
            "INSERT INTO members (server_id, user_id) VALUES ($1, $2)",
            server_id,
            user_id,
        )
        .execute(&mut *transaction)
        .await?;
        let user = sqlx::query_as!(
            User,
            "SELECT id, username, display_name FROM users WHERE id = $1",
            user_id,
        )
        .fetch_one(&mut *transaction)
        .await?;
        Some(user)
    };

    let server = find_with_channels(&mut transaction, server_id)
        .await?
        .ok_or(AcceptError::Invalid)?;
    transaction.commit().await?;
    Ok(Accepted { server, new_member })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_has_16_letters_and_digits() {
        let codes: Vec<_> = (0..50).map(|_| generate_code().unwrap()).collect();
        for code in &codes {
            assert_eq!(code.len(), 16);
            assert!(code.chars().all(|c| c.is_ascii_alphanumeric()), "{code}");
            assert!(code.parse::<Uuid>().is_err());
        }
        let distinct: std::collections::HashSet<_> = codes.iter().collect();
        assert_eq!(distinct.len(), codes.len());
    }
}
