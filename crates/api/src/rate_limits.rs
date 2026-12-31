use std::net::{IpAddr, Ipv6Addr};

use murmur_common::{
    error::ApiError,
    rate_limit::{RateLimit, RateLimiter},
};
use uuid::Uuid;

use crate::Settings;

/// The limits on sending messages, and on the routes that anyone can call without logging in.
pub struct RateLimits {
    limiter: RateLimiter,
    login_per_email_and_ip: RateLimit,
    login_per_ip: RateLimit,
    register_per_ip: RateLimit,
    refresh_per_ip: RateLimit,
    messages_per_user: RateLimit,
}

impl RateLimits {
    pub fn new(settings: &Settings) -> anyhow::Result<Self> {
        Ok(Self {
            limiter: RateLimiter::new(&settings.redis)?,
            login_per_email_and_ip: settings.login_limit_per_email_and_ip,
            login_per_ip: settings.login_limit_per_ip,
            register_per_ip: settings.register_limit_per_ip,
            refresh_per_ip: settings.refresh_limit_per_ip,
            messages_per_user: settings.message_limit_per_user,
        })
    }

    /// Counts every attempt, whether or not the password turns out to be right.
    ///
    /// Call it before [`Self::check_login_email`], because it also caps how many emails one client
    /// can make Redis remember.
    pub async fn check_login(&self, ip: IpAddr) -> Result<(), ApiError> {
        self.check("login_ip", &network(ip), self.login_per_ip)
            .await
    }

    /// Counts attempts on an email per IP, so a stranger cannot lock its owner out.
    ///
    /// `email` must be in its canonical form, or each way to write it gets a limit of its own.
    pub async fn check_login_email(&self, ip: IpAddr, email: &str) -> Result<(), ApiError> {
        let subject = format!("{} {email}", network(ip));
        self.check("login_email_and_ip", &subject, self.login_per_email_and_ip)
            .await
    }

    pub async fn check_register(&self, ip: IpAddr) -> Result<(), ApiError> {
        self.check("register_ip", &network(ip), self.register_per_ip)
            .await
    }

    pub async fn check_refresh(&self, ip: IpAddr) -> Result<(), ApiError> {
        self.check("refresh_ip", &network(ip), self.refresh_per_ip)
            .await
    }

    /// Counts messages in all channels together.
    pub async fn check_message(&self, user_id: Uuid) -> Result<(), ApiError> {
        let user = user_id.to_string();
        self.check("message_user", &user, self.messages_per_user)
            .await
    }

    async fn check(
        &self,
        name: &'static str,
        subject: &str,
        limit: RateLimit,
    ) -> Result<(), ApiError> {
        self.limiter
            .allow(name, subject, limit)
            .await
            .map_err(ApiError::rate_limited)
    }
}

/// Returns what counts as one IP: an IPv4 address, or the first 64 bits of an IPv6 address.
///
/// One IPv6 customer usually has at least that whole range, so could use a new address each time.
fn network(ip: IpAddr) -> String {
    // A dual-stack socket reports IPv4 clients as IPv6 addresses.
    match ip.to_canonical() {
        IpAddr::V4(ip) => ip.to_string(),
        IpAddr::V6(ip) => {
            let first_half = Ipv6Addr::from_bits(ip.to_bits() & (u128::MAX << 64));
            format!("{first_half}/64")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ipv6_customer_counts_as_one_ip() {
        for (ip, expected) in [
            ("203.0.113.7", "203.0.113.7"),
            ("::ffff:203.0.113.7", "203.0.113.7"),
            ("2001:db8:1:2::1", "2001:db8:1:2::/64"),
            ("2001:db8:1:2:ffff:ffff:ffff:ffff", "2001:db8:1:2::/64"),
            ("2001:db8:1:3::1", "2001:db8:1:3::/64"),
        ] {
            assert_eq!(network(ip.parse().unwrap()), expected, "{ip}");
        }
    }
}
