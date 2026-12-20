use std::{env, net::SocketAddr};

use anyhow::Context;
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
}
