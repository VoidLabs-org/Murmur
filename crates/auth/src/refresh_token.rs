use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use murmur_protocol::Secret;
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// A refresh token, written as `<session ID>.<secret>`.
pub struct RefreshToken {
    /// What the client gets.
    pub token: Secret,
    /// What the database stores. The secret is 256 random bits, so a fast hash is enough.
    pub secret_hash: [u8; 32],
}

impl RefreshToken {
    pub fn generate(session_id: Uuid) -> anyhow::Result<Self> {
        let mut secret = [0; 32];
        getrandom::fill(&mut secret)?;
        let encoded = BASE64_URL_SAFE_NO_PAD.encode(secret);
        Ok(Self {
            token: format!("{session_id}.{encoded}").into(),
            secret_hash: hash(&secret),
        })
    }

    /// Splits a token from a client into its session ID and the hash of its secret, or returns
    /// `None` if it is malformed. The secret may still be wrong.
    pub fn parse(token: &Secret) -> Option<(Uuid, [u8; 32])> {
        let (session_id, encoded) = token.expose().split_once('.')?;
        let secret = BASE64_URL_SAFE_NO_PAD.decode(encoded).ok()?;
        Some((session_id.parse().ok()?, hash(&secret)))
    }
}

fn hash(secret: &[u8]) -> [u8; 32] {
    Sha256::digest(secret).into()
}
