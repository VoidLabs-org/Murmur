//! The owner manages a server's channels, and every member can list them.

use murmur_protocol::{
    AuthResponse, Channel, ChannelList, ChannelType, CreateChannelRequest, ErrorCode,
    ErrorResponse, UpdateChannelRequest,
};
use murmur_tests::{
    GatewayClient, Murmur, Setup, ada, assert_error, create_server_ok, grace, history_request,
    register_ok, send_ok, shared_server,
};
use reqwest::{Response, StatusCode};
use sqlx::{Connection, PgConnection, PgPool};
use std::time::Duration;

use tokio::{task::JoinSet, time::timeout};
use uuid::Uuid;

async fn create_channel(
    murmur: &Murmur,
    auth: &AuthResponse,
    server_id: Uuid,
    name: &str,
) -> Response {
    murmur
        .http
        .post(format!(
            "http://{}/v1/servers/{server_id}/channels",
            murmur.api
        ))
        .bearer_auth(auth.access_token.expose())
        .json(&CreateChannelRequest {
            name: name.to_owned(),
        })
        .send()
        .await
        .expect("the API should answer")
}

async fn create_channel_ok(
    murmur: &Murmur,
    auth: &AuthResponse,
    server_id: Uuid,
    name: &str,
) -> Channel {
    let response = create_channel(murmur, auth, server_id, name).await;
    assert_eq!(response.status(), StatusCode::CREATED, "{name:?}");
    response.json().await.expect("a channel")
}

async fn update_channel(
    murmur: &Murmur,
    auth: &AuthResponse,
    channel_id: Uuid,
    request: &UpdateChannelRequest,
) -> Response {
    murmur
        .http
        .patch(format!("http://{}/v1/channels/{channel_id}", murmur.api))
        .bearer_auth(auth.access_token.expose())
        .json(request)
        .send()
        .await
        .expect("the API should answer")
}

fn rename(name: &str) -> UpdateChannelRequest {
    UpdateChannelRequest {
        name: Some(name.to_owned()),
        topic: None,
    }
}

fn set_topic(topic: &str) -> UpdateChannelRequest {
    UpdateChannelRequest {
        name: None,
        topic: Some(topic.to_owned()),
    }
}

async fn update_channel_ok(
    murmur: &Murmur,
    auth: &AuthResponse,
    channel_id: Uuid,
    request: &UpdateChannelRequest,
) -> Channel {
    let response = update_channel(murmur, auth, channel_id, request).await;
    assert_eq!(response.status(), StatusCode::OK, "{request:?}");
    response.json().await.expect("a channel")
}

async fn delete_channel(murmur: &Murmur, auth: &AuthResponse, channel_id: Uuid) -> Response {
    murmur
        .http
        .delete(format!("http://{}/v1/channels/{channel_id}", murmur.api))
        .bearer_auth(auth.access_token.expose())
        .send()
        .await
        .expect("the API should answer")
}

/// Checks that a request was refused for this field alone.
async fn assert_invalid(response: Response, field: &str) {
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let error: ErrorResponse = response.json().await.expect("the shared error shape");
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    assert_eq!(error.details.keys().collect::<Vec<_>>(), [field]);
}

async fn list_request(murmur: &Murmur, auth: &AuthResponse, server_id: Uuid) -> Response {
    murmur
        .http
        .get(format!(
            "http://{}/v1/servers/{server_id}/channels",
            murmur.api
        ))
        .bearer_auth(auth.access_token.expose())
        .send()
        .await
        .expect("the API should answer")
}

async fn list(murmur: &Murmur, auth: &AuthResponse, server_id: Uuid) -> Vec<Channel> {
    let response = list_request(murmur, auth, server_id).await;
    assert_eq!(response.status(), StatusCode::OK);
    let list: ChannelList = response.json().await.expect("a list of channels");
    list.channels
}

#[sqlx::test(migrations = false)]
async fn the_owner_creates_channels_and_members_list_them_oldest_first(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let server = shared_server(&murmur, &ada, &grace).await;
    let server_id = server.server.id;

    let random = create_channel_ok(&murmur, &ada, server_id, "random").await;
    assert_eq!(random.kind, ChannelType::Text);
    assert_eq!(random.name, "random");
    assert_eq!(random.topic, "");
    let help = create_channel_ok(&murmur, &ada, server_id, "help").await;

    let expected = vec![server.channels[0].clone(), random, help];
    assert_eq!(list(&murmur, &ada, server_id).await, expected);
    assert_eq!(list(&murmur, &grace, server_id).await, expected);
}

#[sqlx::test(migrations = false)]
async fn a_name_has_1_to_50_lower_case_letters_numbers_and_hyphens(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let server_id = server.server.id;

    let fifty = "a".repeat(50);
    for (name, saved) in [
        ("off-topic", "off-topic"),
        ("  2026-plans  ", "2026-plans"),
        ("café", "café"),
        ("мир", "мир"),
        ("日本語", "日本語"),
        ("ß", "ß"),
        // Marks that join letters, such as a virama or a tone mark.
        ("हिन्दी", "हिन्दी"),
        ("เรื่อง", "เรื่อง"),
        // Saved in NFC.
        ("nai\u{308}ve", "naïve"),
        (&fifty, &fifty),
    ] {
        let channel = create_channel_ok(&murmur, &ada, server_id, name).await;
        assert_eq!(channel.name, saved);
    }

    for name in [
        "",
        "   ",
        "General",
        "Мир",
        "two words",
        "under_score",
        "dot.",
        "emoji-🎉",
        "tab\tbed",
        "\u{216B}",
        &"a".repeat(51),
    ] {
        let response = create_channel(&murmur, &ada, server_id, name).await;
        assert_invalid(response, "name").await;
    }
    // The same name as `café`, written another way.
    let response = create_channel(&murmur, &ada, server_id, "cafe\u{301}").await;
    assert_error(response, StatusCode::CONFLICT, ErrorCode::ChannelNameTaken).await;
    let response = update_channel(&murmur, &ada, server.channels[0].id, &rename("Loud")).await;
    assert_invalid(response, "name").await;
}

#[sqlx::test(migrations = false)]
async fn the_owner_renames_a_channel_and_sets_or_removes_its_topic(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let server = shared_server(&murmur, &ada, &grace).await;
    let general = server.channels[0].clone();

    let renamed = update_channel_ok(&murmur, &ada, general.id, &rename("lobby")).await;
    assert_eq!(
        renamed,
        Channel {
            name: "lobby".to_owned(),
            ..general.clone()
        }
    );
    // A field left out stays as it is.
    let topic = "  Say hello. 👋  ";
    let with_topic = update_channel_ok(&murmur, &ada, general.id, &set_topic(topic)).await;
    assert_eq!(with_topic.name, "lobby");
    assert_eq!(with_topic.topic, "Say hello. 👋");
    assert_eq!(list(&murmur, &grace, server.server.id).await, [with_topic]);

    let both = UpdateChannelRequest {
        name: Some("hall".to_owned()),
        topic: Some(String::new()),
    };
    let cleared = update_channel_ok(&murmur, &ada, general.id, &both).await;
    assert_eq!(
        (cleared.name.as_str(), cleared.topic.as_str()),
        ("hall", "")
    );
    // Renaming a channel to its own name is no clash.
    update_channel_ok(&murmur, &ada, general.id, &rename("hall")).await;
}

#[sqlx::test(migrations = false)]
async fn a_topic_has_at_most_200_characters_on_one_line(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let general = server.channels[0].id;

    let longest = "é".repeat(200);
    let channel = update_channel_ok(&murmur, &ada, general, &set_topic(&longest)).await;
    assert_eq!(channel.topic, longest);

    for topic in ["é".repeat(201), "two\nlines".to_owned()] {
        let response = update_channel(&murmur, &ada, general, &set_topic(&topic)).await;
        assert_invalid(response, "topic").await;
    }
    // Nothing changes when one field is invalid.
    let both = UpdateChannelRequest {
        name: Some("lobby".to_owned()),
        topic: Some("é".repeat(201)),
    };
    let response = update_channel(&murmur, &ada, general, &both).await;
    assert_invalid(response, "topic").await;
    let channels = list(&murmur, &ada, server.server.id).await;
    assert_eq!(channels[0].name, "general");
}

#[sqlx::test(migrations = false)]
async fn only_the_owner_can_change_channels_and_strangers_cannot_see_them(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let server = shared_server(&murmur, &ada, &grace).await;
    let server_id = server.server.id;
    let general = server.channels[0].id;

    let response = create_channel(&murmur, &grace, server_id, "random").await;
    assert_error(response, StatusCode::FORBIDDEN, ErrorCode::Forbidden).await;
    let response = update_channel(&murmur, &grace, general, &rename("mine")).await;
    assert_error(response, StatusCode::FORBIDDEN, ErrorCode::Forbidden).await;
    let response = delete_channel(&murmur, &grace, general).await;
    assert_error(response, StatusCode::FORBIDDEN, ErrorCode::Forbidden).await;

    let stranger = register_ok(
        &murmur,
        &murmur_protocol::RegisterRequest {
            username: "eve".to_owned(),
            display_name: "Eve".to_owned(),
            email: "eve@example.com".to_owned(),
            password: "correct horse battery".into(),
        },
    )
    .await;
    // The same answer as for a server or channel that does not exist, whatever the body holds.
    for server_id in [server_id, Uuid::now_v7()] {
        let response = list_request(&murmur, &stranger, server_id).await;
        assert_error(response, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
        let response = create_channel(&murmur, &stranger, server_id, "Bad Name").await;
        assert_error(response, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
    }
    for channel_id in [general, Uuid::now_v7()] {
        let response = update_channel(&murmur, &stranger, channel_id, &rename("Bad Name")).await;
        assert_error(response, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
        let response = delete_channel(&murmur, &stranger, channel_id).await;
        assert_error(response, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
    }

    let response = murmur
        .http
        .get(format!(
            "http://{}/v1/servers/{server_id}/channels",
            murmur.api
        ))
        .send()
        .await
        .unwrap();
    assert_error(response, StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized).await;
    assert_eq!(list(&murmur, &ada, server_id).await, server.channels);
}

#[sqlx::test(migrations = false)]
async fn a_name_is_unique_in_its_server(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let server_id = server.server.id;
    let random = create_channel_ok(&murmur, &ada, server_id, "random").await;

    let response = create_channel(&murmur, &ada, server_id, " general ").await;
    assert_error(response, StatusCode::CONFLICT, ErrorCode::ChannelNameTaken).await;
    let response = update_channel(&murmur, &ada, random.id, &rename("general")).await;
    assert_error(response, StatusCode::CONFLICT, ErrorCode::ChannelNameTaken).await;

    // Another server can have the same name.
    let other = create_server_ok(&murmur, &ada.access_token, "Poetry").await;
    create_channel_ok(&murmur, &ada, other.server.id, "random").await;
}

#[sqlx::test(migrations = false)]
async fn a_server_has_at_most_100_channels_unless_set_otherwise(db: PgPool) {
    let mut setup = Setup::new(db);
    assert_eq!(setup.api.max_channels_per_server, 100);
    setup.api.max_channels_per_server = 3;
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let server_id = server.server.id;
    for name in ["random", "help"] {
        create_channel_ok(&murmur, &ada, server_id, name).await;
    }

    let response = create_channel(&murmur, &ada, server_id, "one-too-many").await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let error: ErrorResponse = response.json().await.unwrap();
    assert_eq!(error.code, ErrorCode::ChannelLimitReached);
    assert_eq!(error.message, "A server can have at most 3 channels.");

    // Deleting one makes room again.
    delete_channel_ok(&murmur, &ada, server.channels[0].id).await;
    create_channel_ok(&murmur, &ada, server_id, "one-more").await;
}

/// Waits until this many queries of this test's database wait for a lock. The API's requests may
/// hold every connection of the pool, so this uses one of its own.
async fn wait_for_waiting_queries(db: &PgPool, count: i64) {
    let mut connection = PgConnection::connect_with(&db.connect_options())
        .await
        .expect("Postgres should accept another connection");
    let waiting = async {
        loop {
            let now: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_stat_activity
                 WHERE datname = current_database() AND wait_event_type = 'Lock'",
            )
            .fetch_one(&mut connection)
            .await
            .expect("Postgres should answer");
            if now >= count {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(5), waiting)
        .await
        .expect("the requests should reach the database");
}

/// Creates a channel from a spawned task, which cannot borrow the test's values.
fn spawn_create(
    requests: &mut JoinSet<Response>,
    murmur: &Murmur,
    auth: &AuthResponse,
    server_id: Uuid,
    name: &str,
) {
    let request = murmur
        .http
        .post(format!(
            "http://{}/v1/servers/{server_id}/channels",
            murmur.api
        ))
        .bearer_auth(auth.access_token.expose())
        .json(&CreateChannelRequest {
            name: name.to_owned(),
        });
    requests.spawn(async move { request.send().await.expect("the API should answer") });
}

/// Counts the replies by their status and error code.
async fn outcomes(mut requests: JoinSet<Response>) -> (usize, Vec<ErrorCode>) {
    let (mut created, mut refused) = (0, Vec::new());
    while let Some(response) = requests.join_next().await {
        let response = response.expect("the request should not panic");
        if response.status() == StatusCode::CREATED {
            created += 1;
        } else {
            assert_eq!(response.status(), StatusCode::CONFLICT);
            let error: ErrorResponse = response.json().await.expect("the shared error shape");
            refused.push(error.code);
        }
    }
    (created, refused)
}

#[sqlx::test(migrations = false)]
async fn simultaneous_requests_cannot_pass_the_channel_limit(db: PgPool) {
    let mut setup = Setup::new(db.clone());
    setup.api.max_channels_per_server = 3;
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server_id = create_server_ok(&murmur, &ada.access_token, "Engines")
        .await
        .server
        .id;

    // Blocks writes but not reads, so every request has counted the channels before any saves one,
    // unless they take turns. Outside the pool, which the requests need.
    let mut blocker = PgConnection::connect_with(&db.connect_options())
        .await
        .unwrap();
    let mut transaction = blocker.begin().await.unwrap();
    sqlx::query("LOCK TABLE channels IN SHARE MODE")
        .execute(&mut *transaction)
        .await
        .unwrap();
    let mut requests = JoinSet::new();
    for n in 0..4 {
        spawn_create(
            &mut requests,
            &murmur,
            &ada,
            server_id,
            &format!("channel-{n}"),
        );
    }
    wait_for_waiting_queries(&db, 4).await;
    transaction.rollback().await.unwrap();
    let (created, refused) = outcomes(requests).await;
    // `general` is the first of three.
    assert_eq!(created, 2);
    assert_eq!(refused, [ErrorCode::ChannelLimitReached; 2]);
    assert_eq!(list(&murmur, &ada, server_id).await.len(), 3);
}

#[sqlx::test(migrations = false)]
async fn simultaneous_requests_cannot_save_one_name_twice(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let server_id = server.server.id;

    let mut requests = JoinSet::new();
    for _ in 0..5 {
        spawn_create(&mut requests, &murmur, &ada, server_id, "random");
    }
    let (created, refused) = outcomes(requests).await;
    assert_eq!(created, 1);
    assert_eq!(refused, [ErrorCode::ChannelNameTaken; 4]);

    // Renames do not take the server's lock, so only the constraint keeps them apart.
    let mut channels = Vec::new();
    for n in 0..5 {
        channels.push(create_channel_ok(&murmur, &ada, server_id, &format!("c-{n}")).await);
    }
    let mut renames = JoinSet::new();
    for channel in &channels {
        let request = murmur
            .http
            .patch(format!("http://{}/v1/channels/{}", murmur.api, channel.id))
            .bearer_auth(ada.access_token.expose())
            .json(&rename("same"));
        renames.spawn(async move { request.send().await.expect("the API should answer") });
    }
    let (mut renamed, mut taken) = (0, 0);
    while let Some(response) = renames.join_next().await {
        match response.unwrap().status() {
            StatusCode::OK => renamed += 1,
            StatusCode::CONFLICT => taken += 1,
            other => panic!("unexpected {other}"),
        }
    }
    assert_eq!((renamed, taken), (1, 4));
}

async fn delete_channel_ok(murmur: &Murmur, auth: &AuthResponse, channel_id: Uuid) {
    let response = delete_channel(murmur, auth, channel_id).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
}

#[sqlx::test(migrations = false)]
async fn deleting_a_channel_removes_its_messages_and_may_leave_none(db: PgPool) {
    let murmur = Setup::new(db.clone()).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let server = shared_server(&murmur, &ada, &grace).await;
    let general = server.channels[0].id;
    let original = send_ok(&murmur, &grace, general, "Hello!").await;
    murmur_tests::reply_ok(&murmur, &ada, &original, "Hi, Grace.").await;

    delete_channel_ok(&murmur, &ada, general).await;

    assert_eq!(list(&murmur, &grace, server.server.id).await, []);
    let response = history_request(&murmur, &grace, general, "").await;
    assert_error(response, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
    let response = delete_channel(&murmur, &ada, general).await;
    assert_error(response, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM messages")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(left, 0);

    // A server without channels still works, on the gateway too.
    GatewayClient::identified(&murmur.gateway, &grace).await;
    create_channel_ok(&murmur, &ada, server.server.id, "general").await;
}
