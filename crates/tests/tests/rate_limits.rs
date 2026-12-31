use std::{net::Ipv4Addr, time::Duration};

use murmur_api::RateLimit;
use murmur_protocol::{
    AuthResponse, ErrorCode, GatewayOp, LoginRequest, Message, RegisterRequest, SendMessageRequest,
};
use murmur_tests::{
    GatewayClient, Murmur, Setup, ada, assert_error, assert_refresh_refused, create_server_ok,
    grace, history, login, login_ok, refresh, refresh_ok, register, register_ok, send_message,
    send_ok, shared_server,
};
use reqwest::{Response, StatusCode, header};
use sqlx::PgPool;
use tokio::time::sleep;
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery";

/// A client at `127.0.0.<last>`. On macOS, only `127.0.0.1` exists until you add an alias:
/// `sudo ifconfig lo0 alias 127.0.0.2`.
fn client_at(last: u8) -> reqwest::Client {
    reqwest::Client::builder()
        .local_address(Some(Ipv4Addr::new(127, 0, 0, last).into()))
        .build()
        .expect("the client should build")
}

/// A valid registration, different for each number.
fn user(number: u32) -> RegisterRequest {
    RegisterRequest {
        username: format!("user{number}"),
        email: format!("user{number}@example.com"),
        ..ada()
    }
}

async fn assert_rate_limited(response: Response) {
    assert!(response.headers().contains_key(header::RETRY_AFTER));
    assert_error(
        response,
        StatusCode::TOO_MANY_REQUESTS,
        ErrorCode::RateLimited,
    )
    .await;
}

async fn assert_wrong_password(murmur: &Murmur, email: &str) {
    let response = login(murmur, email, "wrong horse battery").await;
    assert_error(
        response,
        StatusCode::UNAUTHORIZED,
        ErrorCode::InvalidCredentials,
    )
    .await;
}

#[sqlx::test(migrations = false)]
async fn guessing_a_password_blocks_the_email_from_that_ip_only(db: PgPool) {
    let mut murmur = Setup::new(db).start().await;
    register_ok(&murmur, &ada()).await;
    register_ok(&murmur, &grace()).await;

    // However the email is written, it is the same account.
    for email in ["ada@example.com", " ADA@example.com "] {
        for _ in 0..5 {
            assert_wrong_password(&murmur, email).await;
        }
    }
    // Even the right password is refused, or a guesser would learn that it is right.
    assert_rate_limited(login(&murmur, "ada@example.com", PASSWORD).await).await;

    login_ok(&murmur, "grace@example.com", PASSWORD).await;
    murmur.http = client_at(2);
    login_ok(&murmur, "ada@example.com", PASSWORD).await;
}

#[sqlx::test(migrations = false)]
async fn another_spelling_of_an_email_shares_its_limit(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let alice = RegisterRequest {
        email: "alice.smith@example.com".to_owned(),
        ..ada()
    };
    register_ok(&murmur, &alice).await;

    for _ in 0..10 {
        assert_wrong_password(&murmur, "alice.smith@example.com").await;
    }
    // Postgres lowercases a dotted capital I to a plain i, so this is the same account.
    let response = login(&murmur, "al\u{130}ce.smith@example.com", PASSWORD).await;
    assert_rate_limited(response).await;
}

#[sqlx::test(migrations = false)]
async fn one_ip_cannot_try_many_emails(db: PgPool) {
    let mut murmur = Setup::new(db).start().await;
    register_ok(&murmur, &ada()).await;

    for number in 0..50 {
        assert_wrong_password(&murmur, &user(number).email).await;
    }
    assert_rate_limited(login(&murmur, "ada@example.com", PASSWORD).await).await;

    murmur.http = client_at(2);
    login_ok(&murmur, "ada@example.com", PASSWORD).await;
}

#[sqlx::test(migrations = false)]
async fn one_ip_cannot_create_many_accounts(db: PgPool) {
    let mut murmur = Setup::new(db).start().await;

    // Invalid requests are not counted.
    for _ in 0..6 {
        let invalid = RegisterRequest {
            password: "short".into(),
            ..ada()
        };
        let response = register(&murmur, &invalid).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
    for number in 0..5 {
        register_ok(&murmur, &user(number)).await;
    }
    assert_rate_limited(register(&murmur, &user(5)).await).await;

    murmur.http = client_at(2);
    register_ok(&murmur, &user(5)).await;
}

#[sqlx::test(migrations = false)]
async fn one_ip_cannot_refresh_endlessly(db: PgPool) {
    let mut murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;

    for _ in 0..30 {
        assert_refresh_refused(&murmur, &"nonsense".into()).await;
    }
    assert_rate_limited(refresh(&murmur, &ada.refresh_token).await).await;

    // Being refused did not use up the token.
    murmur.http = client_at(2);
    refresh_ok(&murmur, &ada.refresh_token).await;
}

#[sqlx::test(migrations = false)]
async fn a_limit_resets_after_its_period(db: PgPool) {
    let period = Duration::from_secs(2);
    let mut setup = Setup::new(db);
    setup.api.refresh_limit_per_ip = RateLimit::new(1, period);
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;

    let tokens = refresh_ok(&murmur, &ada.refresh_token).await;
    sleep(period / 2).await;
    assert_rate_limited(refresh(&murmur, &tokens.refresh_token).await).await;
    // A full period after the first request, but not after the refused one.
    sleep(period / 2 + Duration::from_millis(100)).await;
    refresh_ok(&murmur, &tokens.refresh_token).await;
}

#[sqlx::test(migrations = false)]
async fn forwarded_headers_do_not_change_the_ip(db: PgPool) {
    let mut setup = Setup::new(db);
    setup.api.login_limit_per_ip.requests = 1;
    let murmur = setup.start().await;
    register_ok(&murmur, &ada()).await;
    login_ok(&murmur, "ada@example.com", PASSWORD).await;

    for (header, value) in [
        ("x-forwarded-for", "203.0.113.7"),
        ("x-real-ip", "203.0.113.7"),
        ("forwarded", "for=203.0.113.7"),
    ] {
        let response = murmur
            .http
            .post(format!("http://{}/v1/auth/login", murmur.api))
            .header(header, value)
            .json(&LoginRequest {
                email: "ada@example.com".to_owned(),
                password: PASSWORD.into(),
            })
            .send()
            .await
            .unwrap();
        assert_rate_limited(response).await;
    }
}

/// Sends a message as the desktop app does, from another origin than the API's.
async fn send_from_app(murmur: &Murmur, auth: &AuthResponse, channel_id: Uuid) -> Response {
    murmur
        .http
        .post(format!(
            "http://{}/v1/channels/{channel_id}/messages",
            murmur.api
        ))
        .header(header::ORIGIN, "http://tauri.localhost")
        .bearer_auth(auth.access_token.expose())
        .json(&SendMessageRequest {
            content: "One more".into(),
            nonce: Uuid::new_v4(),
            reply_to_id: None,
        })
        .send()
        .await
        .expect("the API should answer")
}

/// Returns how many seconds a rate-limited reply says to wait, if the webview can read it.
fn readable_wait(response: &Response) -> u64 {
    let headers = response.headers();
    let exposed = headers[header::ACCESS_CONTROL_EXPOSE_HEADERS]
        .to_str()
        .expect("header names");
    assert!(
        exposed
            .split(',')
            .any(|name| name.trim().eq_ignore_ascii_case("retry-after")),
        "{exposed}"
    );
    let wait = headers[header::RETRY_AFTER].to_str().expect("a number");
    wait.parse().expect("whole seconds")
}

#[sqlx::test(migrations = false)]
async fn a_user_sends_10_messages_in_10_seconds_across_all_channels(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let shared = shared_server(&murmur, &ada, &grace).await.channels[0].id;
    let other = create_server_ok(&murmur, &ada.access_token, "Elsewhere").await;
    let other = other.channels[0].id;
    let mut client = GatewayClient::identified(&murmur.gateway, &grace).await;

    let mut expected = Vec::new();
    for n in 0..5 {
        expected.push(send_ok(&murmur, &ada, shared, &format!("Message {n}")).await);
        send_ok(&murmur, &ada, other, "Elsewhere").await;
    }
    // A second login is still the same user.
    let again = login_ok(&murmur, "ada@example.com", PASSWORD).await;
    for (auth, channel_id) in [(&ada, shared), (&ada, other), (&again, shared)] {
        let response = send_from_app(&murmur, auth, channel_id).await;
        let wait = readable_wait(&response);
        assert!((1..=10).contains(&wait), "{wait}");
        assert_rate_limited(response).await;
    }
    // Another user's limit is separate.
    expected.push(send_ok(&murmur, &grace, shared, "My turn").await);

    // Nobody sees the refused messages, live or later.
    for message in &expected {
        let frame = client.receive().await;
        assert_eq!(frame.op, GatewayOp::MessageCreate(message.clone()));
    }
    expected.reverse();
    assert_eq!(history(&murmur, &ada, shared, "").await, expected);
}

#[sqlx::test(migrations = false)]
async fn a_message_is_accepted_after_the_wait(db: PgPool) {
    let mut setup = Setup::new(db);
    setup.api.message_limit_per_user = RateLimit::new(1, Duration::from_secs(2));
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let channel_id = server.channels[0].id;

    send_ok(&murmur, &ada, channel_id, "First").await;
    let response = send_from_app(&murmur, &ada, channel_id).await;
    let wait = readable_wait(&response);
    assert!((1..=2).contains(&wait), "{wait}");
    assert_rate_limited(response).await;

    // A second longer, because the clock of a Redis in a virtual machine can step back.
    sleep(Duration::from_secs(wait + 1)).await;
    send_ok(&murmur, &ada, channel_id, "Second").await;
}

#[sqlx::test(migrations = false)]
async fn sending_a_saved_message_again_is_never_limited(db: PgPool) {
    let mut setup = Setup::new(db);
    setup.api.message_limit_per_user.requests = 2;
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let channel_id = server.channels[0].id;
    let request = SendMessageRequest {
        content: "Did this arrive?".into(),
        nonce: Uuid::new_v4(),
        reply_to_id: None,
    };
    let response = send_message(&murmur, &ada, channel_id, &request).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let saved: Message = response.json().await.expect("a message");

    let assert_returned_again = async || {
        let response = send_message(&murmur, &ada, channel_id, &request).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.json::<Message>().await.expect("a message"), saved);
    };
    for _ in 0..3 {
        assert_returned_again().await;
    }
    // Those did not use up the limit, and reaching it does not refuse them.
    send_ok(&murmur, &ada, channel_id, "Second").await;
    assert_rate_limited(send_from_app(&murmur, &ada, channel_id).await).await;
    assert_returned_again().await;
}
