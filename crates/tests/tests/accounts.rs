use std::time::Duration;

use murmur_protocol::{AuthResponse, CurrentUser, ErrorCode, ErrorResponse, RegisterRequest};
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
