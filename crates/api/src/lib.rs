//! REST service.

mod settings;

use axum::{
    Json, Router,
    http::{HeaderValue, Method},
    routing::get,
};
use murmur_common::http::with_json_errors;
use murmur_db::PgPool;
use murmur_protocol::{HealthResponse, HealthStatus};
use tower_http::{cors::CorsLayer, trace::TraceLayer};

pub use settings::{RateLimit, Settings};

/// Origins the desktop webview uses: Windows, then macOS and Linux, then the Vite dev server.
const CLIENT_ORIGINS: [HeaderValue; 3] = [
    HeaderValue::from_static("http://tauri.localhost"),
    HeaderValue::from_static("tauri://localhost"),
    HeaderValue::from_static("http://localhost:1420"),
];

/// Applies pending migrations, then returns the routes to serve.
///
/// No route uses the settings yet.
pub async fn app(db: PgPool, _settings: Settings) -> anyhow::Result<Router> {
    murmur_db::migrate(&db).await?;
    Ok(router())
}

fn router() -> Router {
    let cors = CorsLayer::new()
        .allow_origin(CLIENT_ORIGINS)
        .allow_methods([Method::GET]);
    with_json_errors(Router::new().route("/health", get(health)))
        .layer(cors)
        .layer(TraceLayer::new_for_http())
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: HealthStatus::Ok,
        service: "api".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use axum::{
        body::{Body, to_bytes},
        http::{Request, StatusCode, header},
        response::Response,
    };
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use super::*;

    async fn get_from(path: &str, origin: &str) -> Response {
        let request = Request::get(path)
            .header(header::ORIGIN, origin)
            .body(Body::empty())
            .unwrap();
        router().oneshot(request).await.unwrap()
    }

    async fn body(response: Response) -> Value {
        let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn health_reports_ok() {
        let response = get_from("/health", "http://localhost:1420").await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            body(response).await,
            json!({ "status": "ok", "service": "api", "version": "0.1.0" })
        );
    }

    #[tokio::test]
    async fn unknown_route_uses_the_error_shape() {
        let response = get_from("/nope", "http://localhost:1420").await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            body(response).await,
            json!({
                "code": "not_found",
                "message": "This resource does not exist.",
                "details": {}
            })
        );
    }

    #[tokio::test]
    async fn wrong_method_uses_the_error_shape() {
        let request = Request::post("/health").body(Body::empty()).unwrap();
        let response = router().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(response.headers()[header::ALLOW], "GET,HEAD");
        assert_eq!(body(response).await["code"], "method_not_allowed");
    }

    #[tokio::test]
    async fn only_the_client_origins_may_read_responses() {
        let allowed = get_from("/health", "http://tauri.localhost").await;
        assert_eq!(
            allowed.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
            "http://tauri.localhost"
        );
        let other = get_from("/health", "https://example.com").await;
        assert!(
            !other
                .headers()
                .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN)
        );
    }
}
