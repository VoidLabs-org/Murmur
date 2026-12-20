use std::time::Duration;

use jsonwebtoken::{
    Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode, get_current_timestamp,
};
use murmur_protocol::Secret;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Who an access token belongs to.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct AccessClaims {
    #[serde(rename = "sub")]
    pub user_id: Uuid,
    #[serde(rename = "sid")]
    pub session_id: Uuid,
}

/// Everything in the token.
#[derive(Serialize, Deserialize)]
struct Claims {
    #[serde(flatten)]
    access: AccessClaims,
    exp: u64,
}

/// Issues JWTs signed with HS256.
pub struct AccessTokenIssuer {
    key: EncodingKey,
    lifetime: Duration,
}

impl AccessTokenIssuer {
    pub fn new(signing_secret: &Secret, lifetime: Duration) -> anyhow::Result<Self> {
        Ok(Self {
            key: EncodingKey::from_secret(signing_secret.expose().as_bytes())?,
            lifetime,
        })
    }

    pub fn issue(&self, access: AccessClaims) -> anyhow::Result<Secret> {
        let claims = Claims {
            access,
            exp: get_current_timestamp() + self.lifetime.as_secs(),
        };
        let token = encode(&Header::new(Algorithm::HS256), &claims, &self.key)?;
        Ok(token.into())
    }
}

/// Checks access tokens. It needs only the signing secret, so the gateway can use it alone.
pub struct AccessTokenChecker {
    key: DecodingKey,
    validation: Validation,
}

impl AccessTokenChecker {
    pub fn new(signing_secret: &Secret) -> anyhow::Result<Self> {
        let mut validation = Validation::new(Algorithm::HS256);
        // The default accepts a token for a minute after it expires.
        validation.leeway = 0;
        Ok(Self {
            key: DecodingKey::from_secret(signing_secret.expose().as_bytes())?,
            validation,
        })
    }

    /// Returns who an access token belongs to, or `None` if it is invalid or expired.
    ///
    /// It does not look the session up, so a token outlives a logout until it expires.
    pub fn check(&self, token: &str) -> Option<AccessClaims> {
        let token = decode::<Claims>(token, &self.key, &self.validation).ok()?;
        Some(token.claims.access)
    }
}
