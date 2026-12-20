use std::net::IpAddr;

use murmur_common::{
    error::ApiError,
    rate_limit::{RateLimit, RateLimiter},
};

use crate::Settings;

/// The limits on the routes that anyone can call without logging in.
pub struct RateLimits {
    limiter: RateLimiter,
    login_per_email_and_ip: RateLimit,
    login_per_ip: RateLimit,
    register_per_ip: RateLimit,
    refresh_per_ip: RateLimit,
}

impl RateLimits {
    pub fn new(settings: &Settings) -> anyhow::Result<Self> {
        Ok(Self {
            limiter: RateLimiter::new(&settings.redis)?,
            login_per_email_and_ip: settings.login_limit_per_email_and_ip,
            login_per_ip: settings.login_limit_per_ip,
            register_per_ip: settings.register_limit_per_ip,
            refresh_per_ip: settings.refresh_limit_per_ip,
        })
    }

    /// Counts every attempt, whether or not the password turns out to be right.
    ///
    /// Attempts on an email are counted per IP, so a stranger cannot lock its owner out.
    pub async fn check_login(&self, ip: IpAddr, email: &str) -> Result<(), ApiError> {
        // The IP goes first, which also caps how many emails one IP can make Redis remember.
        self.check("login_ip", &ip.to_string(), self.login_per_ip)
            .await?;
        // The same email as far as logging in is concerned.
        let email = email.trim().to_lowercase();
        let subject = format!("{ip} {email}");
        self.check("login_email_and_ip", &subject, self.login_per_email_and_ip)
            .await
    }

    pub async fn check_register(&self, ip: IpAddr) -> Result<(), ApiError> {
        self.check("register_ip", &ip.to_string(), self.register_per_ip)
            .await
    }

    pub async fn check_refresh(&self, ip: IpAddr) -> Result<(), ApiError> {
        self.check("refresh_ip", &ip.to_string(), self.refresh_per_ip)
            .await
    }

    async fn check(&self, name: &str, subject: &str, limit: RateLimit) -> Result<(), ApiError> {
        if self.limiter.allow(name, subject, limit).await {
            Ok(())
        } else {
            Err(ApiError::rate_limited())
        }
    }
}
