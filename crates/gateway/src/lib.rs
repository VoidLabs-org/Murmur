//! WebSocket gateway.

mod connection;
mod gateway_session;
mod settings;

use std::sync::Arc;

use axum::{Json, Router, routing::get};
use murmur_auth::AccessTokenChecker;
use murmur_common::{events::Subscriber, http::with_json_errors};
use murmur_db::PgPool;
use murmur_protocol::{HealthResponse, HealthStatus};
use tower_http::trace::TraceLayer;

use gateway_session::GatewaySessions;
pub use settings::Settings;

/// What every connection can use.
struct AppState {
    db: PgPool,
    access_tokens: AccessTokenChecker,
    events: Subscriber,
    gateway_sessions: Arc<GatewaySessions>,
    settings: Settings,
}

/// Returns the routes to serve. Call it inside a Tokio runtime. It never applies migrations: only
/// the API does.
pub fn app(db: PgPool, settings: Settings) -> anyhow::Result<Router> {
    let state = AppState {
        db,
        access_tokens: AccessTokenChecker::new(&settings.signing_secret)?,
        events: Subscriber::new(&settings.redis, settings.redis_check_interval)?,
        gateway_sessions: Arc::default(),
        settings,
    };
    let routes = Router::new()
        .route("/health", get(health))
        .route("/gateway", get(connection::connect))
        .with_state(Arc::new(state));
    Ok(with_json_errors(routes).layer(TraceLayer::new_for_http()))
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: HealthStatus::Ok,
        service: "gateway".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use axum::{
        body::{Body, to_bytes},
        http::{Request, StatusCode},
    };
    use murmur_common::config::RedisSettings;
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use super::*;

    #[tokio::test]
    async fn health_reports_ok() {
        let request = Request::get("/health").body(Body::empty()).unwrap();
        // Neither Redis nor the database is ever reached.
        let redis = RedisSettings {
            url: "redis://unused".into(),
            key_prefix: String::new(),
        };
        let settings = Settings::new("a-signing-secret-that-only-tests-use".into(), redis);
        let db = PgPool::connect_lazy("postgres://unused").unwrap();
        let router = app(db, settings).unwrap();
        let response = router.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            body,
            json!({ "status": "ok", "service": "gateway", "version": "0.1.0" })
        );
    }
}
