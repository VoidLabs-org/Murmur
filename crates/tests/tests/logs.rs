//! Alone in its file, because it captures the logs of the whole process.

use std::{
    io::{self, Write},
    sync::Mutex,
};

use murmur_common::telemetry;
use murmur_protocol::{
    AuthResponse, ClientOp, CloseCode, GatewayOp, LoginRequest, RefreshRequest, RefreshResponse,
    RegisterRequest, Secret,
};
use murmur_tests::{GatewayClient, Setup};
use reqwest::StatusCode;
use sqlx::PgPool;
use uuid::Uuid;

static LOGS: Mutex<Vec<u8>> = Mutex::new(Vec::new());

struct Capture;

impl Write for Capture {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        LOGS.lock().expect("no writer panics").write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[sqlx::test(migrations = false)]
async fn tokens_and_passwords_are_never_logged(db: PgPool) {
    // The second directive is what someone debugging the gateway could set.
    telemetry::init_with("trace,tungstenite::protocol=trace", true, || Capture);
    let murmur = Setup::new(db).start().await;
    let request = RegisterRequest {
        username: "ada".to_owned(),
        display_name: "Ada".to_owned(),
        email: "ada@example.com".to_owned(),
        password: "correct horse battery".into(),
    };
    let register = murmur
        .http
        .post(format!("http://{}/v1/auth/register", murmur.api))
        .json(&request);

    let created = register.try_clone().unwrap().send().await.unwrap();
    let created: AuthResponse = created.json().await.unwrap();
    let me = murmur
        .http
        .get(format!("http://{}/v1/users/@me", murmur.api))
        .bearer_auth(created.access_token.expose());
    assert_eq!(me.send().await.unwrap().status(), StatusCode::OK);
    // A refused request takes a different path through the code.
    let refused = register.send().await.unwrap();
    assert_eq!(refused.status(), StatusCode::CONFLICT);

    let login = |password: Secret| {
        murmur
            .http
            .post(format!("http://{}/v1/auth/login", murmur.api))
            .json(&LoginRequest {
                email: request.email.clone(),
                password,
            })
            .send()
    };
    let logged_in = login(request.password.clone()).await.unwrap();
    let logged_in: AuthResponse = logged_in.json().await.unwrap();
    let wrong_password = "wrong horse battery";
    let refused = login(wrong_password.into()).await.unwrap();
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);

    let refresh = |refresh_token: &Secret| {
        murmur
            .http
            .post(format!("http://{}/v1/auth/refresh", murmur.api))
            .json(&RefreshRequest {
                refresh_token: refresh_token.clone(),
            })
            .send()
    };
    let refreshed = refresh(&logged_in.refresh_token).await.unwrap();
    let refreshed: RefreshResponse = refreshed.json().await.unwrap();
    let refused = refresh(&logged_in.refresh_token).await.unwrap();
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
    let logout = murmur
        .http
        .post(format!("http://{}/v1/auth/logout", murmur.api))
        .bearer_auth(refreshed.access_token.expose());
    assert_eq!(
        logout.send().await.unwrap().status(),
        StatusCode::NO_CONTENT
    );

    let mut client = GatewayClient::connect(&murmur).await;
    client.receive().await;
    // The other session has ended, so its token would be refused.
    let token = &created.access_token;
    let resume = ClientOp::Resume {
        token: token.clone(),
        gateway_session_id: Uuid::nil(),
        last_seq: 1,
    };
    client.send(resume).await;
    assert_eq!(client.receive().await.op, GatewayOp::InvalidSession {});
    let identify = ClientOp::Identify {
        token: token.clone(),
    };
    client.send(identify.clone()).await;
    let ready = client.receive().await;
    assert!(matches!(ready.op, GatewayOp::Ready { .. }), "{ready:?}");
    client.send(identify).await;
    client.assert_closed(CloseCode::AlreadyIdentified).await;
    // A refused token takes a different path through the code.
    let refused_token = format!("{}x", token.expose());
    let mut client = GatewayClient::connect(&murmur).await;
    client.receive().await;
    let identify = ClientOp::Identify {
        token: refused_token.as_str().into(),
    };
    client.send(identify).await;
    client.assert_closed(CloseCode::BadToken).await;
    // The WebSocket library writes the bytes of a frame in hex.
    let token_in_hex: String = token.expose().bytes().map(|b| format!("{b:02x}")).collect();

    let logs = String::from_utf8(LOGS.lock().unwrap().clone()).unwrap();
    assert!(logs.contains("/v1/auth/register"), "nothing was captured");
    let (_, refresh_secret) = created.refresh_token.expose().split_once('.').unwrap();
    let (_, login_refresh_secret) = logged_in.refresh_token.expose().split_once('.').unwrap();
    let (_, new_refresh_secret) = refreshed.refresh_token.expose().split_once('.').unwrap();
    for (name, secret) in [
        ("password", request.password.expose()),
        ("password hash", "$argon2id$"),
        ("access token", created.access_token.expose()),
        ("refresh token", refresh_secret),
        ("wrong password", wrong_password),
        ("access token of the login", logged_in.access_token.expose()),
        ("access token in hex", &token_in_hex),
        ("refresh token of the login", login_refresh_secret),
        ("refreshed access token", refreshed.access_token.expose()),
        ("refreshed refresh token", new_refresh_secret),
    ] {
        assert!(!logs.contains(secret), "the logs contain the {name}");
    }
}
