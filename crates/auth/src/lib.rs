//! Password hashing, tokens and sessions.

mod access_token;
mod new_account;
mod password;
mod refresh_token;

use std::time::Duration;

use murmur_db::{
    PgPool,
    sessions::{self, NewSession},
    users::{self, CreateUserError},
};
use murmur_protocol::{AuthResponse, CurrentUser, Secret};
use uuid::Uuid;

pub use access_token::AccessClaims;
use access_token::AccessTokens;
pub use new_account::NewAccount;
use password::PasswordHasher;
use refresh_token::RefreshToken;

/// Creates accounts and sessions, and checks access tokens.
pub struct Auth {
    db: PgPool,
    passwords: PasswordHasher,
    access_tokens: AccessTokens,
    session_lifetime: Duration,
}

impl Auth {
    pub fn new(
        db: PgPool,
        signing_secret: &Secret,
        access_token_lifetime: Duration,
        session_lifetime: Duration,
    ) -> anyhow::Result<Self> {
        Ok(Self {
            db,
            passwords: PasswordHasher::new()?,
            access_tokens: AccessTokens::new(signing_secret, access_token_lifetime)?,
            session_lifetime,
        })
    }

    /// Creates a user and their first session.
    pub async fn register(
        &self,
        account: NewAccount,
        user_agent: Option<&str>,
    ) -> Result<AuthResponse, CreateUserError> {
        // Hashing is slow, so finish it before holding a database connection.
        let password_hash = self.passwords.hash(account.password).await?;
        let user = CurrentUser {
            id: Uuid::now_v7(),
            username: account.username,
            display_name: account.display_name,
            email: account.email,
        };
        let session_id = Uuid::now_v7();
        let refresh_token = RefreshToken::generate(session_id)?;
        let access_token = self.access_tokens.issue(AccessClaims {
            user_id: user.id,
            session_id,
        })?;

        let mut transaction = self.db.begin().await?;
        users::create(&mut transaction, &user, &password_hash).await?;
        sessions::create(
            &mut transaction,
            NewSession {
                id: session_id,
                user_id: user.id,
                refresh_token_hash: &refresh_token.secret_hash,
                lifetime: self.session_lifetime,
                user_agent,
            },
        )
        .await?;
        transaction.commit().await?;

        Ok(AuthResponse {
            user,
            access_token,
            refresh_token: refresh_token.token,
        })
    }

    /// Returns who an access token belongs to, or `None` if it is invalid or expired.
    ///
    /// It does not look the session up, so a token outlives a logout until it expires.
    pub fn check_access_token(&self, token: &str) -> Option<AccessClaims> {
        self.access_tokens.check(token)
    }
}
