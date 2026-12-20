use std::time::{Duration, Instant};

use murmur_protocol::{
    AuthResponse, CurrentUser, ErrorCode, ErrorResponse, LoginRequest, RefreshRequest,
    RefreshResponse, RegisterRequest, Secret,
};
use murmur_tests::{Murmur, Setup};
use reqwest::{Response, StatusCode, header};
use sqlx::PgPool;
use tokio::time::sleep;

fn ada() -> RegisterRequest {
    RegisterRequest {
        username: "Ada.L".to_owned(),
        display_name: "Ada".to_owned(),
        email: "Ada@example.com".to_owned(),
        password: "correct horse battery".into(),
    }
}

fn grace() -> RegisterRequest {
    RegisterRequest {
        username: "grace".to_owned(),
        display_name: "Grace".to_owned(),
        email: "grace@example.com".to_owned(),
        password: "correct horse battery".into(),
    }
}

async fn register(murmur: &Murmur, request: &RegisterRequest) -> Response {
    murmur
        .http
        .post(format!("http://{}/v1/auth/register", murmur.api))
        .json(request)
        .send()
        .await
        .expect("the API should answer")
}

async fn register_ok(murmur: &Murmur, request: &RegisterRequest) -> AuthResponse {
    let response = register(murmur, request).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.expect("an account and its tokens")
}

async fn login(murmur: &Murmur, email: &str, password: &str) -> Response {
    murmur
        .http
        .post(format!("http://{}/v1/auth/login", murmur.api))
        .json(&LoginRequest {
            email: email.to_owned(),
            password: password.into(),
        })
        .send()
        .await
        .expect("the API should answer")
}

async fn login_ok(murmur: &Murmur, email: &str, password: &str) -> AuthResponse {
    let response = login(murmur, email, password).await;
    assert_eq!(response.status(), StatusCode::OK, "{email:?}");
    response.json().await.expect("the user and their tokens")
}

async fn refresh(murmur: &Murmur, refresh_token: &Secret) -> Response {
    murmur
        .http
        .post(format!("http://{}/v1/auth/refresh", murmur.api))
        .json(&RefreshRequest {
            refresh_token: refresh_token.clone(),
        })
        .send()
        .await
        .expect("the API should answer")
}

async fn refresh_ok(murmur: &Murmur, refresh_token: &Secret) -> RefreshResponse {
    let response = refresh(murmur, refresh_token).await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.expect("new tokens")
}

async fn assert_refresh_refused(murmur: &Murmur, refresh_token: &Secret) {
    let response = refresh(murmur, refresh_token).await;
    assert_error(response, StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized).await;
}

async fn logout(murmur: &Murmur, access_token: &Secret) -> Response {
    murmur
        .http
        .post(format!("http://{}/v1/auth/logout", murmur.api))
        .bearer_auth(access_token.expose())
        .send()
        .await
        .expect("the API should answer")
}

async fn me(murmur: &Murmur, authorization: Option<&str>) -> Response {
    let mut request = murmur
        .http
        .get(format!("http://{}/v1/users/@me", murmur.api));
    if let Some(value) = authorization {
        request = request.header(header::AUTHORIZATION, value);
    }
    request.send().await.expect("the API should answer")
}

async fn assert_error(response: Response, status: StatusCode, code: ErrorCode) {
    assert_eq!(response.status(), status);
    let error: ErrorResponse = response.json().await.expect("the shared error shape");
    assert_eq!(error.code, code);
}

#[sqlx::test(migrations = false)]
async fn registering_logs_the_user_in(db: PgPool) {
    let murmur = Setup::new(db).start().await;

    let ada = register_ok(&murmur, &ada()).await;
    assert_eq!(ada.user.username, "Ada.L");
    assert_eq!(ada.user.display_name, "Ada");
    assert_eq!(ada.user.email, "Ada@example.com");
    assert!(!ada.refresh_token.expose().is_empty());

    let token = ada.access_token.expose();
    let response = me(&murmur, Some(&format!("Bearer {token}"))).await;
    assert_eq!(response.status(), StatusCode::OK);
    let current: CurrentUser = response.json().await.unwrap();
    assert_eq!(current, ada.user);
}

#[sqlx::test(migrations = false)]
async fn a_missing_or_invalid_access_token_is_refused(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let token = ada.access_token.expose();
    let (unsigned, signature) = token.rsplit_once('.').unwrap();
    let first = if signature.starts_with('A') { 'B' } else { 'A' };

    for authorization in [
        None,
        Some("Bearer".to_owned()),
        Some("Bearer nonsense".to_owned()),
        Some(format!("Basic {token}")),
        Some(format!("Bearer {unsigned}.")),
        Some(format!("Bearer {unsigned}.{first}{}", &signature[1..])),
        Some(format!("Bearer {}", ada.refresh_token.expose())),
    ] {
        let response = me(&murmur, authorization.as_deref()).await;
        assert_error(response, StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized).await;
    }
}

#[sqlx::test(migrations = false)]
async fn an_expired_access_token_is_refused(db: PgPool) {
    let mut setup = Setup::new(db);
    setup.api.access_token_lifetime = Duration::ZERO;
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;

    // Expiry is stored in whole seconds, so this always passes it.
    sleep(Duration::from_millis(1100)).await;
    let token = ada.access_token.expose();
    let response = me(&murmur, Some(&format!("Bearer {token}"))).await;
    assert_error(response, StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized).await;
}

#[sqlx::test(migrations = false)]
async fn a_taken_email_or_username_is_refused_whatever_its_capitals(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    register_ok(&murmur, &ada()).await;

    for email in ["Ada@example.com", "aDA@EXAMPLE.com"] {
        let request = RegisterRequest {
            email: email.to_owned(),
            ..grace()
        };
        let response = register(&murmur, &request).await;
        assert_error(response, StatusCode::CONFLICT, ErrorCode::EmailTaken).await;
    }
    for username in ["Ada.L", "aDA.l"] {
        let request = RegisterRequest {
            username: username.to_owned(),
            ..grace()
        };
        let response = register(&murmur, &request).await;
        assert_error(response, StatusCode::CONFLICT, ErrorCode::UsernameTaken).await;
    }

    // The refused attempts left nothing behind.
    register_ok(&murmur, &grace()).await;
}

#[sqlx::test(migrations = false)]
async fn simultaneous_registrations_create_one_account(db: PgPool) {
    let murmur = Setup::new(db).start().await;

    let same_email = RegisterRequest {
        email: "ada@EXAMPLE.com".to_owned(),
        ..grace()
    };
    assert_one_created(&murmur, &ada(), &same_email, ErrorCode::EmailTaken).await;

    let linus = RegisterRequest {
        username: "linus".to_owned(),
        email: "linus@example.com".to_owned(),
        ..grace()
    };
    let same_username = RegisterRequest {
        username: "LINUS".to_owned(),
        email: "other@example.com".to_owned(),
        ..grace()
    };
    assert_one_created(&murmur, &linus, &same_username, ErrorCode::UsernameTaken).await;
}

async fn assert_one_created(
    murmur: &Murmur,
    first: &RegisterRequest,
    second: &RegisterRequest,
    code: ErrorCode,
) {
    let (first, second) = tokio::join!(register(murmur, first), register(murmur, second));
    let (created, refused) = if first.status() == StatusCode::CREATED {
        (first, second)
    } else {
        (second, first)
    };
    assert_eq!(created.status(), StatusCode::CREATED);
    assert_error(refused, StatusCode::CONFLICT, code).await;
}

#[sqlx::test(migrations = false)]
async fn two_users_can_have_the_same_display_name(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    register_ok(&murmur, &ada()).await;

    let request = RegisterRequest {
        display_name: "Ada".to_owned(),
        ..grace()
    };
    let grace = register_ok(&murmur, &request).await;
    assert_eq!(grace.user.display_name, "Ada");
}

#[sqlx::test(migrations = false)]
async fn every_invalid_field_is_reported_at_once(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let request = RegisterRequest {
        username: String::new(),
        display_name: "  ".to_owned(),
        email: "ada".to_owned(),
        password: "short".into(),
    };

    let response = register(&murmur, &request).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let error: ErrorResponse = response.json().await.unwrap();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    let fields: Vec<_> = error.details.keys().collect();
    assert_eq!(fields, ["display_name", "email", "password", "username"]);
}

#[sqlx::test(migrations = false)]
async fn each_field_follows_its_limits(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let email = |length: usize| format!("{}@example.com", "a".repeat(length - 12));
    let cases = [
        ("username", "ab".to_owned(), false),
        ("username", "abc".to_owned(), true),
        ("username", "a".repeat(32), true),
        ("username", "a".repeat(33), false),
        ("username", "A_b.9".to_owned(), true),
        ("username", "a-b-c".to_owned(), false),
        ("username", " abc".to_owned(), false),
        ("username", "a\0bc".to_owned(), false),
        // The first letter is Cyrillic.
        ("username", "\u{430}da".to_owned(), false),
        ("display_name", "   ".to_owned(), false),
        ("display_name", "A".to_owned(), true),
        ("display_name", "\u{e9}".repeat(32), true),
        ("display_name", "\u{e9}".repeat(33), false),
        ("display_name", format!("  {}  ", "a".repeat(32)), true),
        ("display_name", "a\0b".to_owned(), false),
        ("email", email(254), true),
        ("email", email(255), false),
        ("email", "@example.com".to_owned(), false),
        ("email", "ada@".to_owned(), false),
        ("email", "a@b@example.com".to_owned(), false),
        ("email", "a da@example.com".to_owned(), false),
        ("email", "a\0da@example.com".to_owned(), false),
        ("password", "a".repeat(9), false),
        ("password", "a".repeat(10), true),
        ("password", "\u{e9}".repeat(128), true),
        ("password", "\u{e9}".repeat(129), false),
        // Trimming it would make it too short.
        ("password", format!(" {} ", "a".repeat(8)), true),
        ("password", "a long passphrase with spaces".to_owned(), true),
    ];

    for (index, (field, value, valid)) in cases.into_iter().enumerate() {
        let mut request = RegisterRequest {
            username: format!("user{index}"),
            email: format!("user{index}@example.com"),
            ..ada()
        };
        match field {
            "username" => request.username = value.clone(),
            "display_name" => request.display_name = value.clone(),
            "email" => request.email = value.clone(),
            _ => request.password = value.as_str().into(),
        }
        let response = register(&murmur, &request).await;
        if valid {
            assert_eq!(response.status(), StatusCode::CREATED, "{field} {value:?}");
        } else {
            assert_eq!(
                response.status(),
                StatusCode::UNPROCESSABLE_ENTITY,
                "{field} {value:?}"
            );
            let error: ErrorResponse = response.json().await.unwrap();
            let fields: Vec<_> = error.details.keys().collect();
            assert_eq!(fields, [field], "{value:?}");
        }
    }
}

#[sqlx::test(migrations = false)]
async fn display_name_and_email_are_trimmed(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let spaced = RegisterRequest {
        display_name: " Ada ".to_owned(),
        email: " Ada@example.com ".to_owned(),
        ..ada()
    };
    let user = register_ok(&murmur, &spaced).await.user;
    assert_eq!(user.display_name, "Ada");
    assert_eq!(user.email, "Ada@example.com");

    let same_email = RegisterRequest {
        email: "  ada@example.com".to_owned(),
        ..grace()
    };
    let response = register(&murmur, &same_email).await;
    assert_error(response, StatusCode::CONFLICT, ErrorCode::EmailTaken).await;
}

#[sqlx::test(migrations = false)]
async fn an_unreadable_body_uses_the_error_shape(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let json = "application/json";
    let too_large = "a".repeat(3 * 1024 * 1024);

    for (content_type, body, status) in [
        (json, "{", StatusCode::BAD_REQUEST),
        (
            json,
            r#"{"username":"ada"}"#,
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        ("text/plain", "{}", StatusCode::UNSUPPORTED_MEDIA_TYPE),
        (json, &too_large, StatusCode::PAYLOAD_TOO_LARGE),
    ] {
        let response = murmur
            .http
            .post(format!("http://{}/v1/auth/register", murmur.api))
            .header(header::CONTENT_TYPE, content_type)
            .body(body.to_owned())
            .send()
            .await
            .unwrap();
        assert_error(response, status, ErrorCode::ValidationFailed).await;
    }
}

#[sqlx::test(migrations = false)]
async fn logging_in_ignores_capitals_and_spaces_around_the_email(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let registered = register_ok(&murmur, &ada()).await;
    register_ok(&murmur, &grace()).await;

    for email in ["Ada@example.com", "aDA@EXAMPLE.com", "  ada@example.com\t"] {
        let response = login_ok(&murmur, email, "correct horse battery").await;
        assert_eq!(response.user, registered.user);
    }
}

#[sqlx::test(migrations = false)]
async fn the_longest_password_can_log_in(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    // The limit counts characters, and each of these is two bytes.
    let password = "\u{e9}".repeat(128);
    let request = RegisterRequest {
        password: password.as_str().into(),
        ..ada()
    };
    register_ok(&murmur, &request).await;
    login_ok(&murmur, "ada@example.com", &password).await;
}

#[sqlx::test(migrations = false)]
async fn each_login_is_a_separate_session(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let registered = register_ok(&murmur, &ada()).await;
    let first = login_ok(&murmur, "ada@example.com", "correct horse battery").await;
    let second = login_ok(&murmur, "ada@example.com", "correct horse battery").await;

    let session_id = |response: &AuthResponse| {
        let (id, _) = response.refresh_token.expose().split_once('.').unwrap();
        id.to_owned()
    };
    assert_ne!(session_id(&first), session_id(&registered));
    assert_ne!(session_id(&second), session_id(&registered));
    assert_ne!(session_id(&first), session_id(&second));

    for session in [&registered, &first, &second] {
        let token = session.access_token.expose();
        let response = me(&murmur, Some(&format!("Bearer {token}"))).await;
        assert_eq!(response.status(), StatusCode::OK);
        let current: CurrentUser = response.json().await.unwrap();
        assert_eq!(current, registered.user);
    }
}

#[sqlx::test(migrations = false)]
async fn a_failed_login_does_not_say_what_was_wrong(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    register_ok(&murmur, &ada()).await;

    let too_long = "a".repeat(129);
    let mut bodies = Vec::new();
    for (email, password) in [
        ("ada@example.com", "wrong horse battery"),
        // Passwords are never trimmed.
        ("ada@example.com", " correct horse battery "),
        ("ada@example.com", ""),
        ("ada@example.com", &too_long),
        ("nobody@example.com", &too_long),
        ("nobody@example.com", "correct horse battery"),
        ("not an email", "correct horse battery"),
        ("a\0da@example.com", "correct horse battery"),
        ("", ""),
    ] {
        let response = login(&murmur, email, password).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{email:?}");
        bodies.push(response.text().await.unwrap());
    }
    let error: ErrorResponse = serde_json::from_str(&bodies[0]).unwrap();
    assert_eq!(error.code, ErrorCode::InvalidCredentials);
    assert!(bodies.iter().all(|body| *body == bodies[0]), "{bodies:?}");
}

#[sqlx::test(migrations = false)]
async fn an_unknown_email_takes_as_long_as_a_wrong_password(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    register_ok(&murmur, &ada()).await;

    // Other tests slow some attempts down, so compare the fastest of several.
    let mut wrong_password = Duration::MAX;
    let mut unknown_email = Duration::MAX;
    for _ in 0..10 {
        for (email, fastest) in [
            ("ada@example.com", &mut wrong_password),
            ("nobody@example.com", &mut unknown_email),
        ] {
            let start = Instant::now();
            let response = login(&murmur, email, "wrong horse battery").await;
            *fastest = start.elapsed().min(*fastest);
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        }
    }
    // Without a password hash, an unknown email is many times faster.
    assert!(
        unknown_email > wrong_password / 2,
        "{unknown_email:?} against {wrong_password:?}"
    );
}

#[sqlx::test(migrations = false)]
async fn refreshing_replaces_both_tokens(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;

    let first = refresh_ok(&murmur, &ada.refresh_token).await;
    let second = refresh_ok(&murmur, &first.refresh_token).await;
    assert_ne!(first.refresh_token, ada.refresh_token);
    assert_ne!(second.refresh_token, first.refresh_token);

    for tokens in [&first, &second] {
        let token = tokens.access_token.expose();
        let response = me(&murmur, Some(&format!("Bearer {token}"))).await;
        assert_eq!(response.status(), StatusCode::OK);
        let current: CurrentUser = response.json().await.unwrap();
        assert_eq!(current, ada.user);
    }
}

#[sqlx::test(migrations = false)]
async fn reusing_a_refresh_token_ends_only_its_session(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let stolen = register_ok(&murmur, &ada()).await;
    let other = login_ok(&murmur, "ada@example.com", "correct horse battery").await;
    let newest = refresh_ok(&murmur, &stolen.refresh_token).await;

    assert_refresh_refused(&murmur, &stolen.refresh_token).await;
    assert_refresh_refused(&murmur, &newest.refresh_token).await;
    refresh_ok(&murmur, &other.refresh_token).await;
}

#[sqlx::test(migrations = false)]
async fn disconnecting_does_not_stop_a_reused_token_from_ending_its_session(db: PgPool) {
    let murmur = Setup::new(db.clone()).start().await;
    let stolen = register_ok(&murmur, &ada()).await;
    let mut newest = refresh_ok(&murmur, &stolen.refresh_token).await;

    // Lock the table so that the request is still running when its client gives up.
    let mut lock = db.begin().await.unwrap();
    sqlx::query("LOCK TABLE sessions IN EXCLUSIVE MODE")
        .execute(&mut *lock)
        .await
        .unwrap();
    let abandoned = murmur
        .http
        .post(format!("http://{}/v1/auth/refresh", murmur.api))
        .json(&RefreshRequest {
            refresh_token: stolen.refresh_token,
        })
        .timeout(Duration::from_millis(500))
        .send()
        .await;
    assert!(abandoned.unwrap_err().is_timeout());
    // Let the API notice the disconnect.
    sleep(Duration::from_millis(200)).await;
    lock.rollback().await.unwrap();

    // The session ends in the background, so it may survive a few more refreshes.
    for _ in 0..50 {
        let response = refresh(&murmur, &newest.refresh_token).await;
        if response.status() == StatusCode::UNAUTHORIZED {
            return;
        }
        newest = response.json().await.unwrap();
        sleep(Duration::from_millis(50)).await;
    }
    panic!("the session should have ended");
}

#[sqlx::test(migrations = false)]
async fn simultaneous_refreshes_cannot_both_succeed(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    register_ok(&murmur, &ada()).await;

    // Several rounds, because the requests do not always overlap.
    for _ in 0..5 {
        let session = login_ok(&murmur, "ada@example.com", "correct horse battery").await;
        let token = &session.refresh_token;
        let (first, second) = tokio::join!(refresh(&murmur, token), refresh(&murmur, token));
        let (refreshed, refused) = if first.status() == StatusCode::OK {
            (first, second)
        } else {
            (second, first)
        };
        assert_eq!(refreshed.status(), StatusCode::OK);
        assert_error(refused, StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized).await;

        // The refused request reused a token, so it ended the session.
        let refreshed: RefreshResponse = refreshed.json().await.unwrap();
        assert_refresh_refused(&murmur, &refreshed.refresh_token).await;
    }
}

#[sqlx::test(migrations = false)]
async fn a_session_expires_a_full_lifetime_after_its_last_refresh(db: PgPool) {
    let mut setup = Setup::new(db);
    setup.api.session_lifetime = Duration::from_secs(3);
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;

    sleep(Duration::from_secs(2)).await;
    let tokens = refresh_ok(&murmur, &ada.refresh_token).await;
    // Longer than one lifetime after registering, but not after the refresh.
    sleep(Duration::from_secs(2)).await;
    let tokens = refresh_ok(&murmur, &tokens.refresh_token).await;
    sleep(Duration::from_millis(3100)).await;
    assert_refresh_refused(&murmur, &tokens.refresh_token).await;
}

#[sqlx::test(migrations = false)]
async fn logging_out_ends_only_the_current_session(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let current = register_ok(&murmur, &ada()).await;
    let other = login_ok(&murmur, "ada@example.com", "correct horse battery").await;

    let response = logout(&murmur, &current.access_token).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_refresh_refused(&murmur, &current.refresh_token).await;
    refresh_ok(&murmur, &other.refresh_token).await;

    // The access token still works for a while, so a client can safely retry.
    let response = logout(&murmur, &current.access_token).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
}

#[sqlx::test(migrations = false)]
async fn logging_out_needs_a_valid_access_token(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;

    let response = logout(&murmur, &ada.refresh_token).await;
    assert_error(response, StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized).await;
    refresh_ok(&murmur, &ada.refresh_token).await;
}

#[sqlx::test(migrations = false)]
async fn a_failed_refresh_does_not_say_what_was_wrong(db: PgPool) {
    let mut setup = Setup::new(db.clone());
    setup.api.session_lifetime = Duration::ZERO;
    let expired = register_ok(&setup.start().await, &ada()).await;

    let murmur = Setup::new(db).start().await;
    let revoked = login_ok(&murmur, "ada@example.com", "correct horse battery").await;
    logout(&murmur, &revoked.access_token).await;
    let reused = login_ok(&murmur, "ada@example.com", "correct horse battery").await;
    refresh_ok(&murmur, &reused.refresh_token).await;

    let (session_id, secret) = reused.refresh_token.expose().split_once('.').unwrap();
    let unknown = format!("00000000-0000-7000-8000-000000000000.{secret}");
    let mut bodies = Vec::new();
    for token in [
        expired.refresh_token.expose(),
        revoked.refresh_token.expose(),
        reused.refresh_token.expose(),
        &unknown,
        "",
        ".",
        "nonsense",
        session_id,
        &format!("{session_id}."),
        &format!("{session_id}.not base64"),
        &format!("not-a-session.{secret}"),
        reused.access_token.expose(),
    ] {
        let response = refresh(&murmur, &token.into()).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{token:?}");
        bodies.push(response.text().await.unwrap());
    }
    let error: ErrorResponse = serde_json::from_str(&bodies[0]).unwrap();
    assert_eq!(error.code, ErrorCode::Unauthorized);
    assert!(bodies.iter().all(|body| *body == bodies[0]), "{bodies:?}");
}
