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

/// Issues and checks JWTs signed with HS256.
pub struct AccessTokens {
    encoding_key: EncodingKey,
    decoding_key: DecodingKey,
    validation: Validation,
    lifetime: Duration,
}

impl AccessTokens {
    pub fn new(signing_secret: &Secret, lifetime: Duration) -> anyhow::Result<Self> {
        let secret = signing_secret.expose().as_bytes();
        let mut validation = Validation::new(Algorithm::HS256);
        // The default accepts a token for a minute after it expires.
        validation.leeway = 0;
        Ok(Self {
            encoding_key: EncodingKey::from_secret(secret)?,
            decoding_key: DecodingKey::from_secret(secret)?,
            validation,
            lifetime,
        })
    }

    pub fn issue(&self, access: AccessClaims) -> anyhow::Result<Secret> {
        let claims = Claims {
            access,
            exp: get_current_timestamp() + self.lifetime.as_secs(),
        };
        let token = encode(&Header::new(Algorithm::HS256), &claims, &self.encoding_key)?;
        Ok(token.into())
    }

    pub fn check(&self, token: &str) -> Option<AccessClaims> {
        let token = decode::<Claims>(token, &self.decoding_key, &self.validation).ok()?;
        Some(token.claims.access)
    }
}
