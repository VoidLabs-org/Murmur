//! Password hashing, tokens and sessions.

mod access_token;
mod new_account;
mod password;
mod refresh_token;

use std::time::Duration;

use murmur_db::{
    PgConnection, PgPool,
    sessions::{self, NewSession},
    users::{self, CreateUserError, Credentials},
};
use murmur_protocol::{AuthResponse, CurrentUser, LoginRequest, RefreshResponse, Secret};
use uuid::Uuid;

use access_token::AccessTokenIssuer;
pub use access_token::{AccessClaims, AccessTokenChecker};
pub use new_account::NewAccount;
use new_account::{MAX_PASSWORD_LENGTH, is_email};
use password::PasswordHasher;
use refresh_token::RefreshToken;

/// Creates accounts, manages their sessions and checks access tokens.
pub struct Auth {
    db: PgPool,
    passwords: PasswordHasher,
    token_issuer: AccessTokenIssuer,
    token_checker: AccessTokenChecker,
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
            token_issuer: AccessTokenIssuer::new(signing_secret, access_token_lifetime)?,
            token_checker: AccessTokenChecker::new(signing_secret)?,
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

        let mut transaction = self.db.begin().await?;
        users::create(&mut transaction, &user, &password_hash).await?;
        let response = self
            .start_session(&mut transaction, user, user_agent)
            .await?;
        transaction.commit().await?;
        Ok(response)
    }

    /// Returns the form of an email that is the same for every way to write it when logging in, or
    /// `None` if no account can have it.
    pub async fn canonical_email(&self, email: &str) -> anyhow::Result<Option<String>> {
        let email = email.trim();
        if !is_email(email) {
            return Ok(None);
        }
        Ok(Some(users::canonical_email(&self.db, email).await?))
    }

    /// Starts another session for an existing user, or returns `None` if the email or password is
    /// wrong.
    ///
    /// Both cases cost one password hash, so the timing does not reveal which emails have accounts.
    pub async fn login(
        &self,
        request: LoginRequest,
        user_agent: Option<&str>,
    ) -> anyhow::Result<Option<AuthResponse>> {
        let LoginRequest { email, password } = request;
        let email = email.trim();
        // No account has an invalid email, and Postgres fails on one with a null character.
        // No account has a longer password either, so never hash one.
        let can_exist = is_email(email) && password.expose().chars().count() <= MAX_PASSWORD_LENGTH;
        let credentials = if can_exist {
            users::find_credentials(&self.db, email).await?
        } else {
            None
        };
        let Some(Credentials {
            user,
            password_hash,
        }) = credentials
        else {
            // It can be as large as the request body, so free it before waiting for a hashing slot.
            drop(password);
            self.passwords.hash("placeholder".into()).await?;
            return Ok(None);
        };
        if !self.passwords.verify(password, password_hash).await? {
            return Ok(None);
        }

        let mut connection = self.db.acquire().await?;
        let response = self
            .start_session(&mut connection, user, user_agent)
            .await?;
        Ok(Some(response))
    }

    /// Replaces a refresh token and issues a new access token, or returns `None` if the refresh
    /// token is malformed, unknown, expired or revoked.
    ///
    /// Using an old refresh token ends its session, because someone may have stolen it.
    pub async fn refresh(&self, refresh_token: &Secret) -> anyhow::Result<Option<RefreshResponse>> {
        let Some((session_id, old_hash)) = RefreshToken::parse(refresh_token) else {
            return Ok(None);
        };
        let new = RefreshToken::generate(session_id)?;
        let db = self.db.clone();
        let lifetime = self.session_lifetime;
        // A client that disconnects cancels its request. In a task of its own, this still finishes,
        // so a reused token always ends its session.
        let user_id = tokio::spawn(async move {
            let user_id =
                sessions::rotate(&db, session_id, &old_hash, &new.secret_hash, lifetime).await?;
            if user_id.is_none() {
                // If the session still exists, it has expired or the secret was wrong.
                sessions::delete(&db, session_id).await?;
            }
            anyhow::Ok(user_id)
        })
        .await??;
        let Some(user_id) = user_id else {
            return Ok(None);
        };
        Ok(Some(RefreshResponse {
            access_token: self.token_issuer.issue(AccessClaims {
                user_id,
                session_id,
            })?,
            refresh_token: new.token,
        }))
    }

    /// Ends a session, so its refresh token stops working.
    pub async fn logout(&self, session_id: Uuid) -> anyhow::Result<()> {
        Ok(sessions::delete(&self.db, session_id).await?)
    }

    /// Saves a new session and issues its tokens.
    async fn start_session(
        &self,
        db: &mut PgConnection,
        user: CurrentUser,
        user_agent: Option<&str>,
    ) -> anyhow::Result<AuthResponse> {
        let session_id = Uuid::now_v7();
        let refresh_token = RefreshToken::generate(session_id)?;
        let access_token = self.token_issuer.issue(AccessClaims {
            user_id: user.id,
            session_id,
        })?;
        sessions::create(
            db,
            NewSession {
                id: session_id,
                user_id: user.id,
                refresh_token_hash: &refresh_token.secret_hash,
                lifetime: self.session_lifetime,
                user_agent,
            },
        )
        .await?;
        Ok(AuthResponse {
            user,
            access_token,
            refresh_token: refresh_token.token,
        })
    }

    /// Does the same as [`AccessTokenChecker::check`].
    pub fn check_access_token(&self, token: &str) -> Option<AccessClaims> {
        self.token_checker.check(token)
    }
}
