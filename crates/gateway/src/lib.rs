//! WebSocket gateway. Only the health check exists so far.

mod settings;

use axum::{Json, Router, routing::get};
use murmur_common::http::with_json_errors;
use murmur_db::PgPool;
use murmur_protocol::{HealthResponse, HealthStatus};
use tower_http::trace::TraceLayer;

pub use settings::Settings;

/// Returns the routes to serve. It never applies migrations: only the API does.
///
/// No route uses the database or the settings yet.
pub fn app(_db: PgPool, _settings: Settings) -> Router {
    router()
}

fn router() -> Router {
    with_json_errors(Router::new().route("/health", get(health))).layer(TraceLayer::new_for_http())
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
        let response = router().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            body,
            json!({ "status": "ok", "service": "gateway", "version": "0.1.0" })
        );
    }
}
