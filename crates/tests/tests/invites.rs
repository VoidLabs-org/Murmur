use std::{
    collections::HashSet,
    time::{SystemTime, UNIX_EPOCH},
};

use murmur_protocol::{
    AuthResponse, CreateInviteRequest, ErrorCode, ErrorResponse, GatewayOp, Invite, InviteExpiry,
    RegisterRequest, ServerList, ServerWithChannels,
};
use murmur_tests::{
    GatewayClient, Murmur, Setup, ada, assert_error, create_server_ok, grace, register_ok,
};
use reqwest::{Response, StatusCode};
use sqlx::PgPool;
use tokio::task::JoinSet;
use uuid::Uuid;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

fn now_ms() -> i64 {
    let since_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after 1970");
    i64::try_from(since_epoch.as_millis()).expect("the time fits")
}

/// A valid registration for the nth extra user.
fn user(n: usize) -> RegisterRequest {
    RegisterRequest {
        username: format!("user{n}"),
        display_name: format!("User {n}"),
        email: format!("user{n}@example.com"),
        password: "correct horse battery".into(),
    }
}

/// Settings that let a test register as many users as it needs.
fn setup(db: PgPool) -> Setup {
    let mut setup = Setup::new(db);
    setup.api.register_limit_per_ip.requests = 1000;
    setup
}

async fn invite_request(
    murmur: &Murmur,
    auth: &AuthResponse,
    server_id: Uuid,
    request: &CreateInviteRequest,
) -> Response {
    murmur
        .http
        .post(format!(
            "http://{}/v1/servers/{server_id}/invites",
            murmur.api
        ))
        .bearer_auth(auth.access_token.expose())
        .json(request)
        .send()
        .await
        .expect("the API should answer")
}

async fn create_invite(
    murmur: &Murmur,
    auth: &AuthResponse,
    server_id: Uuid,
    request: &CreateInviteRequest,
) -> Invite {
    let response = invite_request(murmur, auth, server_id, request).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.expect("an invite")
}

async fn accept(murmur: &Murmur, auth: &AuthResponse, code: &str) -> Response {
    murmur
        .http
        .post(format!("http://{}/v1/invites/{code}/accept", murmur.api))
        .bearer_auth(auth.access_token.expose())
        .send()
        .await
        .expect("the API should answer")
}

/// Accepts from a spawned task, which cannot borrow the test's values.
fn spawn_accept(
    requests: &mut JoinSet<Response>,
    murmur: &Murmur,
    auth: &AuthResponse,
    code: &Invite,
) {
    let request = murmur
        .http
        .post(format!(
            "http://{}/v1/invites/{}/accept",
            murmur.api,
            code.code.expose()
        ))
        .bearer_auth(auth.access_token.expose());
    requests.spawn(async move { request.send().await.expect("the API should answer") });
}

async fn accept_ok(murmur: &Murmur, auth: &AuthResponse, invite: &Invite) -> ServerWithChannels {
    let response = accept(murmur, auth, invite.code.expose()).await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.expect("a server and its channels")
}

async fn servers_of(murmur: &Murmur, auth: &AuthResponse) -> Vec<Uuid> {
    let response = murmur
        .http
        .get(format!("http://{}/v1/servers?limit=100", murmur.api))
        .bearer_auth(auth.access_token.expose())
        .send()
        .await
        .expect("the API should answer");
    let list: ServerList = response.json().await.expect("a list of servers");
    list.servers.into_iter().map(|server| server.id).collect()
}

/// What an unusable invite looks like, so that two of them can be compared.
async fn refusal(response: Response) -> (StatusCode, ErrorResponse) {
    let status = response.status();
    (
        status,
        response.json().await.expect("the shared error shape"),
    )
}

#[sqlx::test(migrations = false)]
async fn an_invite_lasts_7_days_and_has_unlimited_uses_unless_chosen(db: PgPool) {
    let murmur = setup(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines")
        .await
        .server;

    let default = create_invite(&murmur, &ada, server.id, &CreateInviteRequest::default()).await;
    let expires = default.expires_at_ms.expect("a default expiry");
    assert!(
        (expires - now_ms() - 7 * DAY_MS).abs() < 60_000,
        "{expires}"
    );
    assert_eq!(default.max_uses, None);

    for (expires_in, days) in [
        (InviteExpiry::OneDay, Some(1)),
        (InviteExpiry::SevenDays, Some(7)),
        (InviteExpiry::Never, None),
    ] {
        let request = CreateInviteRequest {
            expires_in: Some(expires_in),
            max_uses: None,
        };
        let invite = create_invite(&murmur, &ada, server.id, &request).await;
        match (invite.expires_at_ms, days) {
            (None, None) => {}
            (Some(at), Some(days)) => {
                assert!(
                    (at - now_ms() - days * DAY_MS).abs() < 60_000,
                    "{expires_in:?}"
                );
            }
            other => panic!("{expires_in:?}: {other:?}"),
        }
    }
    for uses in [1, 10, 100] {
        let request = CreateInviteRequest {
            expires_in: None,
            max_uses: Some(uses),
        };
        let invite = create_invite(&murmur, &ada, server.id, &request).await;
        assert_eq!(invite.max_uses, Some(uses));
    }
}

#[sqlx::test(migrations = false)]
async fn other_expiries_and_use_limits_are_refused(db: PgPool) {
    let murmur = setup(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines")
        .await
        .server;

    for uses in [0, 2, 99, 101] {
        let request = CreateInviteRequest {
            expires_in: None,
            max_uses: Some(uses),
        };
        let response = invite_request(&murmur, &ada, server.id, &request).await;
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{uses}"
        );
        let error: ErrorResponse = response.json().await.unwrap();
        assert_eq!(error.code, ErrorCode::ValidationFailed);
        assert_eq!(error.details.keys().collect::<Vec<_>>(), ["max_uses"]);
    }
    let response = murmur
        .http
        .post(format!(
            "http://{}/v1/servers/{}/invites",
            murmur.api, server.id
        ))
        .bearer_auth(ada.access_token.expose())
        .json(&serde_json::json!({ "expires_in": "two_days" }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[sqlx::test(migrations = false)]
async fn only_the_owner_can_create_an_invite(db: PgPool) {
    let murmur = setup(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines")
        .await
        .server;
    let invite = create_invite(&murmur, &ada, server.id, &CreateInviteRequest::default()).await;
    let request = CreateInviteRequest::default();

    // A stranger cannot tell that the server exists, and a made-up one looks the same.
    for id in [server.id, Uuid::now_v7()] {
        let response = invite_request(&murmur, &grace, id, &request).await;
        assert_error(response, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
    }

    // Not even a bad body tells a stranger more than "not found".
    let bad = |id: Uuid| {
        murmur
            .http
            .post(format!("http://{}/v1/servers/{id}/invites", murmur.api))
            .bearer_auth(grace.access_token.expose())
            .body("nonsense")
            .header("content-type", "application/json")
            .send()
    };
    for id in [server.id, Uuid::now_v7()] {
        let response = bad(id).await.expect("the API should answer");
        assert_error(response, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
    }

    accept_ok(&murmur, &grace, &invite).await;
    let response = invite_request(&murmur, &grace, server.id, &request).await;
    assert_error(response, StatusCode::FORBIDDEN, ErrorCode::Forbidden).await;

    let response = murmur
        .http
        .post(format!(
            "http://{}/v1/servers/{}/invites",
            murmur.api, server.id
        ))
        .json(&request)
        .send()
        .await
        .unwrap();
    assert_error(response, StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized).await;
}

#[sqlx::test(migrations = false)]
async fn a_code_is_random_letters_and_digits_and_not_a_uuid(db: PgPool) {
    let murmur = setup(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines")
        .await
        .server;

    let mut codes = HashSet::new();
    for _ in 0..20 {
        let invite = create_invite(&murmur, &ada, server.id, &CreateInviteRequest::default()).await;
        let code = invite.code.expose().to_owned();
        assert!(code.len() >= 12, "{} characters", code.len());
        assert!(code.chars().all(|c| c.is_ascii_alphanumeric()));
        assert!(code.parse::<Uuid>().is_err());
        assert!(codes.insert(code), "a code came back twice");
    }
}

#[sqlx::test(migrations = false)]
async fn joining_gives_the_server_with_its_channels_on_every_route_and_on_the_gateway(db: PgPool) {
    let murmur = setup(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let created = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let invite = create_invite(&murmur, &ada, created.server.id, &Default::default()).await;
    assert!(servers_of(&murmur, &grace).await.is_empty());

    let joined = accept_ok(&murmur, &grace, &invite).await;
    assert_eq!(joined, created);
    assert_eq!(servers_of(&murmur, &grace).await, [created.server.id]);

    let mut client = GatewayClient::connect(&murmur).await;
    client.receive().await;
    client
        .send(murmur_protocol::ClientOp::Identify {
            token: grace.access_token.clone(),
        })
        .await;
    match client.receive().await.op {
        GatewayOp::Ready { servers, .. } => assert_eq!(servers, [created]),
        other => panic!("expected READY, got {other:?}"),
    }
}

#[sqlx::test(migrations = false)]
async fn unknown_expired_and_used_up_codes_give_the_same_error(db: PgPool) {
    let murmur = setup(db.clone()).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let other = register_ok(&murmur, &user(1)).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines")
        .await
        .server;

    let expiring = create_invite(&murmur, &ada, server.id, &Default::default()).await;
    sqlx::query("UPDATE invites SET expires_at = now() - interval '1 second'")
        .execute(&db)
        .await
        .unwrap();
    let single = CreateInviteRequest {
        expires_in: None,
        max_uses: Some(1),
    };
    let single = create_invite(&murmur, &ada, server.id, &single).await;
    accept_ok(&murmur, &other, &single).await;

    let unknown = refusal(accept(&murmur, &grace, "NoSuchCode123456").await).await;
    assert_eq!(unknown.0, StatusCode::NOT_FOUND);
    assert_eq!(unknown.1.code, ErrorCode::InvalidInvite);
    for code in [&expiring.code, &single.code] {
        assert_eq!(
            refusal(accept(&murmur, &grace, code.expose()).await).await,
            unknown
        );
    }
    assert!(servers_of(&murmur, &grace).await.is_empty());
}

#[sqlx::test(migrations = false)]
async fn a_member_gets_the_server_back_and_no_use_is_counted(db: PgPool) {
    let murmur = setup(db.clone()).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let latecomer = register_ok(&murmur, &user(1)).await;
    let created = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let single = CreateInviteRequest {
        expires_in: None,
        max_uses: Some(1),
    };
    let invite = create_invite(&murmur, &ada, created.server.id, &single).await;

    // The owner is a member already, so the only use is still left.
    assert_eq!(accept_ok(&murmur, &ada, &invite).await, created);
    assert_eq!(accept_ok(&murmur, &grace, &invite).await, created);
    // Used up now, but a member still gets the server back, as often as they like.
    assert_eq!(accept_ok(&murmur, &grace, &invite).await, created);
    assert_eq!(accept_ok(&murmur, &ada, &invite).await, created);
    let response = accept(&murmur, &latecomer, invite.code.expose()).await;
    assert_error(response, StatusCode::NOT_FOUND, ErrorCode::InvalidInvite).await;

    // And so is an expired one.
    sqlx::query("UPDATE invites SET expires_at = now() - interval '1 day'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(accept_ok(&murmur, &grace, &invite).await, created);
    let uses: i32 = sqlx::query_scalar("SELECT uses FROM invites")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(uses, 1);
}

#[sqlx::test(migrations = false)]
async fn simultaneous_requests_cannot_pass_the_use_limit(db: PgPool) {
    let murmur = setup(db.clone()).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines")
        .await
        .server;
    let request = CreateInviteRequest {
        expires_in: None,
        max_uses: Some(10),
    };
    let invite = create_invite(&murmur, &ada, server.id, &request).await;

    let mut users = Vec::new();
    for n in 0..16 {
        users.push(register_ok(&murmur, &user(n)).await);
    }
    let mut requests = JoinSet::new();
    for auth in &users {
        spawn_accept(&mut requests, &murmur, auth, &invite);
    }
    let mut joined = 0;
    while let Some(response) = requests.join_next().await {
        match response.unwrap().status() {
            StatusCode::OK => joined += 1,
            StatusCode::NOT_FOUND => {}
            other => panic!("unexpected {other}"),
        }
    }
    assert_eq!(joined, 10);
}

#[sqlx::test(migrations = false)]
async fn simultaneous_requests_cannot_pass_the_member_limit(db: PgPool) {
    let mut setup = setup(db.clone());
    assert_eq!(setup.api.max_members_per_server, 1000);
    setup.api.max_members_per_server = 4;
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines")
        .await
        .server;
    let invite = create_invite(&murmur, &ada, server.id, &Default::default()).await;

    let mut users = Vec::new();
    for n in 0..8 {
        users.push(register_ok(&murmur, &user(n)).await);
    }
    let mut requests = JoinSet::new();
    for auth in &users {
        spawn_accept(&mut requests, &murmur, auth, &invite);
    }
    let (mut joined, mut full) = (0, 0);
    while let Some(response) = requests.join_next().await {
        let response = response.unwrap();
        match response.status() {
            StatusCode::OK => joined += 1,
            StatusCode::CONFLICT => {
                let error: ErrorResponse = response.json().await.unwrap();
                assert_eq!(error.code, ErrorCode::ServerFull);
                full += 1;
            }
            other => panic!("unexpected {other}"),
        }
    }
    // The owner is the first of four members.
    assert_eq!((joined, full), (3, 5));
    // A refused request leaves its use uncounted.
    let uses: i32 = sqlx::query_scalar("SELECT uses FROM invites")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(uses, 3);
}

/// Three servers owned by others, each with an invite.
async fn three_invites(murmur: &Murmur) -> Vec<Invite> {
    let mut invites = Vec::new();
    for n in 1..=3 {
        let owner = register_ok(murmur, &user(n)).await;
        let server = create_server_ok(murmur, &owner.access_token, "Engines")
            .await
            .server;
        invites.push(create_invite(murmur, &owner, server.id, &Default::default()).await);
    }
    invites
}

#[sqlx::test(migrations = false)]
async fn a_user_at_the_server_limit_cannot_join_another_server(db: PgPool) {
    let mut setup = setup(db.clone());
    setup.api.max_servers_per_user = 2;
    let murmur = setup.start().await;
    let grace = register_ok(&murmur, &grace()).await;
    let invites = three_invites(&murmur).await;

    accept_ok(&murmur, &grace, &invites[0]).await;
    accept_ok(&murmur, &grace, &invites[1]).await;
    let response = accept(&murmur, &grace, invites[2].code.expose()).await;
    assert_error(
        response,
        StatusCode::CONFLICT,
        ErrorCode::ServerLimitReached,
    )
    .await;
    assert_eq!(servers_of(&murmur, &grace).await.len(), 2);

    // The refusal wasted no use.
    let uses: i32 = sqlx::query_scalar("SELECT uses FROM invites WHERE code = $1")
        .bind(invites[2].code.expose())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(uses, 0);
}

#[sqlx::test(migrations = false)]
async fn simultaneous_requests_cannot_pass_the_server_limit_by_joining(db: PgPool) {
    let mut setup = setup(db);
    setup.api.max_servers_per_user = 1;
    let murmur = setup.start().await;
    let grace = register_ok(&murmur, &grace()).await;
    let invites = three_invites(&murmur).await;

    let mut requests = JoinSet::new();
    for invite in &invites {
        spawn_accept(&mut requests, &murmur, &grace, invite);
    }
    while let Some(response) = requests.join_next().await {
        let status = response.unwrap().status();
        assert!(
            [
                StatusCode::OK,
                StatusCode::CONFLICT,
                StatusCode::TOO_MANY_REQUESTS
            ]
            .contains(&status),
            "{status}"
        );
    }
    assert_eq!(servers_of(&murmur, &grace).await.len(), 1);
}
