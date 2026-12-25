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
        Ok(owner_id.map(|owner_id| Self::of(user_id, owner_id)))
    }

    /// Lists every server whose changes the user hears of: those they are a member of.
    pub async fn servers_of(db: &PgPool, user_id: Uuid) -> sqlx::Result<Vec<Uuid>> {
        sqlx::query_scalar!("SELECT server_id FROM members WHERE user_id = $1", user_id)
            .fetch_all(db)
            .await
    }

    fn of(user_id: Uuid, owner_id: Uuid) -> Self {
        if owner_id == user_id {
            Self::Owner
        } else {
            Self::Member
        }
    }

    pub fn can_create_invites(self) -> bool {
        self == Self::Owner
    }

    /// Every member can list the channels, but only the owner can create, change or delete them.
    pub fn can_manage_channels(self) -> bool {
        self == Self::Owner
    }
}

/// What a user may do in one channel of a server they belong to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelPermissions {
    pub role: ServerRole,
}

impl ChannelPermissions {
    /// Reads the user's permissions, or `None` if the channel does not exist or they are not a
    /// member of its server. Treat both as "not found", so that a stranger cannot tell them apart.
    pub async fn find(db: &PgPool, channel_id: Uuid, user_id: Uuid) -> sqlx::Result<Option<Self>> {
        let owner_id = sqlx::query_scalar!(
            "SELECT servers.owner_id
             FROM channels
             JOIN members ON members.server_id = channels.server_id AND members.user_id = $2
             JOIN servers ON servers.id = channels.server_id
             WHERE channels.id = $1",
            channel_id,
            user_id,
        )
        .fetch_optional(db)
        .await?;
        Ok(owner_id.map(|owner_id| Self {
            role: ServerRole::of(user_id, owner_id),
        }))
    }

    /// Lists every channel whose messages the user can read, by the same rules as
    /// [`Self::can_read_messages`].
    pub async fn readable_channels(db: &PgPool, user_id: Uuid) -> sqlx::Result<Vec<Uuid>> {
        sqlx::query_scalar!(
            "SELECT channels.id
             FROM members JOIN channels ON channels.server_id = members.server_id
             WHERE members.user_id = $1",
            user_id,
        )
        .fetch_all(db)
        .await
    }

    /// Every member can read every channel until roles exist.
    pub fn can_read_messages(self) -> bool {
        true
    }

    /// Every member can write in every channel until roles exist.
    pub fn can_send_messages(self) -> bool {
        true
    }

    /// Not even the owner can change what someone else wrote.
    pub fn can_edit_message(self, is_author: bool) -> bool {
        is_author
    }

    pub fn can_delete_message(self, is_author: bool) -> bool {
        is_author || self.role == ServerRole::Owner
    }
}
