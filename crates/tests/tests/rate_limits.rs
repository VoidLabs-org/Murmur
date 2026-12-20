use std::{net::Ipv4Addr, time::Duration};

use murmur_api::RateLimit;
use murmur_protocol::{ErrorCode, LoginRequest, RegisterRequest};
use murmur_tests::{
    Murmur, Setup, ada, assert_error, assert_refresh_refused, grace, login, login_ok, refresh,
    refresh_ok, register, register_ok,
};
use reqwest::{Response, StatusCode};
use sqlx::PgPool;
use tokio::time::sleep;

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
