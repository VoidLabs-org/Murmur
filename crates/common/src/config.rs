use std::{env, net::SocketAddr};

use anyhow::{Context, ensure};
use murmur_protocol::Secret;

/// Where Redis is, and what every key starts with.
#[derive(Debug, Clone)]
pub struct RedisSettings {
    /// Can hold a password.
    pub url: Secret,
    /// Keeps the keys of systems that share one Redis apart, such as tests running in parallel.
    pub key_prefix: String,
}

/// Reads a setting that has no default.
pub fn required(key: &str) -> anyhow::Result<String> {
    env::var(key).with_context(|| format!("{key} must be set, see .env.example"))
}

/// Reads `JWT_SECRET`, which signs access tokens. The API and gateway share it.
pub fn signing_secret() -> anyhow::Result<Secret> {
    parse_signing_secret(required("JWT_SECRET")?)
}

fn parse_signing_secret(value: String) -> anyhow::Result<Secret> {
    // HS256 needs a key at least as long as its 256-bit output.
    ensure!(
        value.len() >= 32,
        "JWT_SECRET must be at least 32 characters long"
    );
    Ok(value.into())
}

/// Reads a listen address such as `127.0.0.1:8080` from `key`, or uses `default` when unset.
pub fn listen_addr(key: &str, default: &str) -> anyhow::Result<SocketAddr> {
    let value = env::var(key).unwrap_or_else(|_| default.to_owned());
    parse_addr(key, &value)
}

fn parse_addr(key: &str, value: &str) -> anyhow::Result<SocketAddr> {
    value
        .parse()
        .with_context(|| format!("{key} must be an address like 127.0.0.1:8080, got {value:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_address_names_the_variable() {
        let error = parse_addr("API_ADDR", "nonsense").unwrap_err().to_string();
        assert!(error.contains("API_ADDR"), "{error}");
    }

    #[test]
    fn a_short_signing_secret_is_refused() {
        assert!(parse_signing_secret("x".repeat(31)).is_err());
        assert!(parse_signing_secret("x".repeat(32)).is_ok());
    }
}
