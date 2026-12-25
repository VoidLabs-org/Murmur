//! REST service.

mod auth;
mod channels;
mod json;
mod messages;
mod page;
mod rate_limits;
mod servers;
mod settings;
mod users;

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{MatchedPath, Request},
    http::{HeaderValue, Method, header},
    routing::{get, patch, post},
};
use murmur_auth::Auth;
use murmur_common::{
    events::Publisher,
    http::{TaskTracker, with_json_errors},
};
use murmur_db::PgPool;
use murmur_protocol::{HealthResponse, HealthStatus};
use tower_http::{cors::CorsLayer, trace::TraceLayer};
use tracing::Span;

pub use murmur_common::rate_limit::RateLimit;
pub use settings::Settings;

use rate_limits::RateLimits;

/// Origins the desktop webview uses: Windows, then macOS and Linux, then the Vite dev server.
const CLIENT_ORIGINS: [HeaderValue; 3] = [
    HeaderValue::from_static("http://tauri.localhost"),
    HeaderValue::from_static("tauri://localhost"),
    HeaderValue::from_static("http://localhost:1420"),
];

/// What every route can use.
#[derive(Clone)]
struct AppState {
    db: PgPool,
    auth: Arc<Auth>,
    rate_limits: Arc<RateLimits>,
    events: Arc<Publisher>,
    /// Work that must finish even if the client hangs up. Shutting down waits for it.
    background: TaskTracker,
    max_servers_per_user: u32,
    max_members_per_server: u32,
    max_channels_per_server: u32,
}

impl AppState {
    fn new(db: PgPool, settings: &Settings, background: TaskTracker) -> anyhow::Result<Self> {
        let auth = Auth::new(
            db.clone(),
            &settings.signing_secret,
            settings.access_token_lifetime,
            settings.session_lifetime,
        )?;
        Ok(Self {
            db,
            auth: Arc::new(auth),
            rate_limits: Arc::new(RateLimits::new(settings)?),
            events: Arc::new(Publisher::new(&settings.redis)?),
            background,
            max_servers_per_user: settings.max_servers_per_user,
            max_members_per_server: settings.max_members_per_server,
            max_channels_per_server: settings.max_channels_per_server,
        })
    }
}

/// Applies pending migrations, then returns the routes to serve. Wait for the `background` tasks
/// before exiting.
pub async fn app(
    db: PgPool,
    settings: Settings,
    background: TaskTracker,
) -> anyhow::Result<Router> {
    murmur_db::migrate(&db).await?;
    Ok(router(AppState::new(db, &settings, background)?))
}

fn router(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(CLIENT_ORIGINS)
        .allow_methods([Method::GET, Method::POST, Method::PATCH, Method::DELETE])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE])
        // Without this, the webview cannot read how long a rate-limited client must wait.
        .expose_headers([header::RETRY_AFTER]);
    let routes = Router::new()
        .route("/health", get(health))
        .route("/v1/auth/register", post(auth::register))
        .route("/v1/auth/login", post(auth::login))
        .route("/v1/auth/refresh", post(auth::refresh))
        .route("/v1/auth/logout", post(auth::logout))
        .route("/v1/users/@me", get(users::me))
        .route("/v1/servers", get(servers::list).post(servers::create))
        .route(
            "/v1/servers/{id}/channels",
            get(channels::list).post(channels::create),
        )
        .route(
            "/v1/channels/{id}",
            patch(channels::update).delete(channels::delete),
        )
        .route(
            "/v1/channels/{id}/messages",
            get(messages::history).post(messages::send),
        )
        .route(
            "/v1/channels/{id}/messages/{message_id}",
            patch(messages::edit).delete(messages::delete),
        )
        .route("/v1/servers/{id}/invites", post(servers::create_invite))
        .route("/v1/invites/{code}/accept", post(servers::accept_invite))
        .with_state(state);
    with_json_errors(routes)
        .layer(cors)
        .layer(TraceLayer::new_for_http().make_span_with(request_span))
}

/// Describes a request in the logs by its route, for example `/v1/invites/{code}/accept`, because
/// the address itself can hold an invite code.
fn request_span(request: &Request) -> Span {
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or("unknown", MatchedPath::as_str);
    tracing::debug_span!("request", method = %request.method(), route)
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
        http::{Request, StatusCode},
        response::Response,
    };
    use murmur_common::config::RedisSettings;
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use super::*;

    /// The routes, with a database that is never reached.
    fn router() -> Router {
        let redis = RedisSettings {
            url: "redis://unused".into(),
            key_prefix: String::new(),
        };
        let settings = Settings::new("a-signing-secret-that-only-tests-use".into(), redis);
        let db = PgPool::connect_lazy("postgres://unused").unwrap();
        super::router(AppState::new(db, &settings, TaskTracker::new()).unwrap())
    }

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

    #[tokio::test]
    async fn only_the_client_origins_may_send_tokens_and_json() {
        for (origin, allowed) in [
            ("http://tauri.localhost", true),
            ("tauri://localhost", true),
            ("http://localhost:1420", true),
            ("https://example.com", false),
        ] {
            let request = Request::options("/v1/auth/register")
                .header(header::ORIGIN, origin)
                .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
                .body(Body::empty())
                .unwrap();
            let response = router().oneshot(request).await.unwrap();
            let headers = response.headers();
            assert_eq!(
                headers.contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN),
                allowed,
                "{origin}"
            );
            assert_eq!(
                headers[header::ACCESS_CONTROL_ALLOW_METHODS],
                "GET,POST,PATCH,DELETE"
            );
            assert_eq!(
                headers[header::ACCESS_CONTROL_ALLOW_HEADERS],
                "authorization,content-type"
            );
        }
    }

    #[tokio::test]
    async fn only_the_client_origins_may_change_and_delete() {
        for method in ["PATCH", "DELETE"] {
            for (origin, allowed) in [
                ("http://tauri.localhost", true),
                ("tauri://localhost", true),
                ("http://localhost:1420", true),
                ("https://example.com", false),
            ] {
                let path = format!("/v1/channels/{}", uuid::Uuid::nil());
                let request = Request::options(path)
                    .header(header::ORIGIN, origin)
                    .header(header::ACCESS_CONTROL_REQUEST_METHOD, method)
                    .body(Body::empty())
                    .unwrap();
                let response = router().oneshot(request).await.unwrap();
                let headers = response.headers();
                let allowed_origin = headers
                    .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                    .map(|value| value.to_str().unwrap());
                assert_eq!(
                    allowed_origin,
                    allowed.then_some(origin),
                    "{method} {origin}"
                );
                let methods = headers[header::ACCESS_CONTROL_ALLOW_METHODS]
                    .to_str()
                    .unwrap();
                assert!(methods.split(',').any(|m| m == method), "{methods}");
            }
        }
    }
}
