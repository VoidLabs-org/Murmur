//! Who may do what in a server. Every route asks here, so that roles can replace the rules later.

use sqlx::PgPool;
use uuid::Uuid;

/// What a user is in a server they belong to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerRole {
    Owner,
    Member,
}

impl ServerRole {
    /// Reads the user's role, or `None` if they are not a member. Treat that as "not found", so
    /// that a stranger cannot learn that the server exists.
    pub async fn find(db: &PgPool, server_id: Uuid, user_id: Uuid) -> sqlx::Result<Option<Self>> {
        let owner_id = sqlx::query_scalar!(
            "SELECT servers.owner_id
             FROM members JOIN servers ON servers.id = members.server_id
             WHERE members.server_id = $1 AND members.user_id = $2",
            server_id,
            user_id,
        )
        .fetch_optional(db)
        .await?;
        Ok(owner_id.map(|owner_id| {
            if owner_id == user_id {
                Self::Owner
            } else {
                Self::Member
            }
        }))
    }

    pub fn can_create_invites(self) -> bool {
        self == Self::Owner
    }
}
