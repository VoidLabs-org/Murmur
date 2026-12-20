//! Starts the real API and gateway for a test, which then talks to them over the network.
//!
//! Needs Postgres and Redis, so run `just up` first. A test gets its own database from
//! `sqlx::test`. Turn off sqlx's own migrations, because the API applies them:
//!
//! ```ignore
//! #[sqlx::test(migrations = false)]
//! async fn name_of_the_behaviour(db: PgPool) {
//!     let mut setup = Setup::new(db);
//!     setup.gateway.identify_timeout = Duration::from_millis(100);
//!     let murmur = setup.start().await;
//! }
//! ```

use std::{env, future::pending, time::Duration};

use axum::Router;
use murmur_common::{config::RedisSettings, http::serve_until};
use murmur_db::PgPool;
use murmur_protocol::{AuthResponse, ErrorCode, ErrorResponse, RegisterRequest, Secret};
use reqwest::{Response, StatusCode};
use tokio::net::TcpListener;
use uuid::Uuid;

/// What the services will start with. Change the settings before calling [`Setup::start`].
pub struct Setup {
    pub db: PgPool,
    pub api: murmur_api::Settings,
    pub gateway: murmur_gateway::Settings,
}

impl Setup {
    /// The default settings, with a Redis key prefix no other test uses.
    pub fn new(db: PgPool) -> Self {
        let redis = RedisSettings {
            url: env::var("REDIS_URL")
                .expect("REDIS_URL is set in .cargo/config.toml")
                .into(),
            key_prefix: format!("test:{}:", Uuid::new_v4()),
        };
        let signing_secret = Secret::from("a-signing-secret-that-only-tests-use");
        Self {
            db,
            api: murmur_api::Settings::new(signing_secret.clone(), redis),
            gateway: murmur_gateway::Settings::new(signing_secret),
        }
    }

    /// Starts both services on random ports. They stop when the test ends.
    pub async fn start(self) -> Murmur {
        let api = murmur_api::app(self.db.clone(), self.api)
            .await
            .expect("the API should start");
        let gateway = murmur_gateway::app(self.db, self.gateway);
        Murmur {
            http: reqwest::Client::new(),
            api: serve(api).await,
            gateway: serve(gateway).await,
        }
    }
}

/// The running services.
pub struct Murmur {
    pub http: reqwest::Client,
    /// The API's address, as `127.0.0.1:port`.
    pub api: String,
    /// The gateway's address, as `127.0.0.1:port`.
    pub gateway: String,
}

async fn serve(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a free port should exist");
    let addr = listener.local_addr().expect("the listener has an address");
    tokio::spawn(serve_until(listener, router, pending(), Duration::ZERO));
    addr.to_string()
}

/// A valid registration.
pub fn ada() -> RegisterRequest {
    RegisterRequest {
        username: "Ada.L".to_owned(),
        display_name: "Ada".to_owned(),
        email: "Ada@example.com".to_owned(),
        password: "correct horse battery".into(),
    }
}

/// A valid registration that shares nothing unique with [`ada`].
pub fn grace() -> RegisterRequest {
    RegisterRequest {
        username: "grace".to_owned(),
        display_name: "Grace".to_owned(),
        email: "grace@example.com".to_owned(),
        password: "correct horse battery".into(),
    }
}

pub async fn register(murmur: &Murmur, request: &RegisterRequest) -> Response {
    murmur
        .http
        .post(format!("http://{}/v1/auth/register", murmur.api))
        .json(request)
        .send()
        .await
        .expect("the API should answer")
}

/// Registers an account that must be accepted.
pub async fn register_ok(murmur: &Murmur, request: &RegisterRequest) -> AuthResponse {
    let response = register(murmur, request).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.expect("an account and its tokens")
}

/// Checks that a reply is this error, in the shape every route shares.
pub async fn assert_error(response: Response, status: StatusCode, code: ErrorCode) {
    assert_eq!(response.status(), status);
    let error: ErrorResponse = response.json().await.expect("the shared error shape");
    assert_eq!(error.code, code);
}
