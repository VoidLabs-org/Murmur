//! WebSocket gateway.

mod connection;
mod settings;

use std::sync::Arc;

use axum::{Json, Router, routing::get};
use murmur_auth::AccessTokenChecker;
use murmur_common::http::with_json_errors;
use murmur_db::PgPool;
use murmur_protocol::{HealthResponse, HealthStatus};
use tower_http::trace::TraceLayer;

pub use settings::Settings;

/// What every connection can use.
struct AppState {
    db: PgPool,
    access_tokens: AccessTokenChecker,
    settings: Settings,
}

/// Returns the routes to serve. It never applies migrations: only the API does.
pub fn app(db: PgPool, settings: Settings) -> anyhow::Result<Router> {
    let state = AppState {
        db,
        access_tokens: AccessTokenChecker::new(&settings.signing_secret)?,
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
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use super::*;

    #[tokio::test]
    async fn health_reports_ok() {
        let request = Request::get("/health").body(Body::empty()).unwrap();
        let settings = Settings::new("a-signing-secret-that-only-tests-use".into());
        // The database is never reached.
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
