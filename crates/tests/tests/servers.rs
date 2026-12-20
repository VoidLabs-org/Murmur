use murmur_protocol::{
    ChannelType, CreateServerRequest, ErrorCode, ErrorResponse, Secret, Server, ServerList,
    ServerWithChannels,
};
use murmur_tests::{Murmur, Setup, ada, assert_error, grace, register_ok};
use reqwest::{Response, StatusCode};
use sqlx::PgPool;

async fn create(murmur: &Murmur, access_token: &Secret, name: &str) -> Response {
    murmur
        .http
        .post(format!("http://{}/v1/servers", murmur.api))
        .bearer_auth(access_token.expose())
        .json(&CreateServerRequest {
            name: name.to_owned(),
        })
        .send()
        .await
        .expect("the API should answer")
}

async fn create_ok(murmur: &Murmur, access_token: &Secret, name: &str) -> ServerWithChannels {
    let response = create(murmur, access_token, name).await;
    assert_eq!(response.status(), StatusCode::CREATED, "{name:?}");
    response.json().await.expect("a server and its channels")
}

async fn list(murmur: &Murmur, access_token: &Secret) -> Vec<Server> {
    let response = murmur
        .http
        .get(format!("http://{}/v1/servers", murmur.api))
        .bearer_auth(access_token.expose())
        .send()
        .await
        .expect("the API should answer");
    assert_eq!(response.status(), StatusCode::OK);
    let list: ServerList = response.json().await.expect("a list of servers");
    list.servers
}

#[sqlx::test(migrations = false)]
async fn a_new_server_is_ready_to_use(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    assert_eq!(list(&murmur, &ada.access_token).await, []);

    let created = create_ok(&murmur, &ada.access_token, "Analytical Engines").await;
    assert_eq!(created.server.name, "Analytical Engines");
    assert_eq!(created.server.owner_id, ada.user.id);
    let [general] = created.channels.as_slice() else {
        panic!("expected one channel, got {:?}", created.channels);
    };
    assert_eq!(general.name, "general");
    assert_eq!(general.kind, ChannelType::Text);

    // Only members see a server, so this also shows that the owner is one.
    assert_eq!(list(&murmur, &ada.access_token).await, [created.server]);
}

#[sqlx::test(migrations = false)]
async fn users_only_see_servers_they_are_a_member_of(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;

    // Two servers can share a name.
    let first = create_ok(&murmur, &ada.access_token, "Engines").await;
    let other = create_ok(&murmur, &grace.access_token, "Engines").await;
    let second = create_ok(&murmur, &ada.access_token, "Poetry").await;

    assert_eq!(
        list(&murmur, &ada.access_token).await,
        [first.server, second.server]
    );
    assert_eq!(list(&murmur, &grace.access_token).await, [other.server]);
}

#[sqlx::test(migrations = false)]
async fn a_server_name_has_1_to_100_characters_after_trimming(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;

    // The limit counts characters, and each of these is two bytes.
    let longest = "\u{e9}".repeat(100);
    for (name, saved) in [
        ("a", "a"),
        ("  Engines\t", "Engines"),
        (&longest, &longest),
        (&format!(" {longest} "), &longest),
    ] {
        let created = create_ok(&murmur, &ada.access_token, name).await;
        assert_eq!(created.server.name, saved);
    }

    let before = list(&murmur, &ada.access_token).await;
    for name in ["", " \t ", &"a".repeat(101), "Engi\0nes", "Engi\nnes"] {
        let response = create(&murmur, &ada.access_token, name).await;
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{name:?}"
        );
        let error: ErrorResponse = response.json().await.unwrap();
        assert_eq!(error.code, ErrorCode::ValidationFailed);
        assert_eq!(error.details.keys().collect::<Vec<_>>(), ["name"]);
    }
    assert_eq!(list(&murmur, &ada.access_token).await, before);
}

#[sqlx::test(migrations = false)]
async fn a_failed_creation_leaves_nothing_behind(db: PgPool) {
    let murmur = Setup::new(db.clone()).start().await;
    let ada = register_ok(&murmur, &ada()).await;

    // Makes the last step, saving the channel, fail.
    sqlx::query("ALTER TABLE channels RENAME TO missing")
        .execute(&db)
        .await
        .unwrap();
    let response = create(&murmur, &ada.access_token, "Engines").await;
    assert_error(
        response,
        StatusCode::INTERNAL_SERVER_ERROR,
        ErrorCode::InternalError,
    )
    .await;

    assert_eq!(list(&murmur, &ada.access_token).await, []);
}

#[sqlx::test(migrations = false)]
async fn both_routes_need_a_valid_access_token(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let url = format!("http://{}/v1/servers", murmur.api);
    let body = CreateServerRequest {
        name: "Engines".to_owned(),
    };

    for request in [murmur.http.get(&url), murmur.http.post(&url).json(&body)] {
        let without_token = request.try_clone().unwrap();
        for request in [without_token, request.bearer_auth("nonsense")] {
            let response = request.send().await.unwrap();
            assert_error(response, StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized).await;
        }
    }
}
