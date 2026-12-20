use std::time::Duration;

use murmur_protocol::{
    ChannelType, CreateServerRequest, ErrorCode, ErrorResponse, PageQuery, Secret, Server,
    ServerList, ServerWithChannels,
};
use murmur_tests::{Murmur, Setup, ada, assert_error, grace, register_ok};
use reqwest::{Response, StatusCode};
use sqlx::PgPool;
use tokio::{
    task::JoinSet,
    time::{sleep, timeout},
};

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

/// Lists servers with this query string.
async fn get_list(murmur: &Murmur, access_token: &Secret, query: &str) -> Response {
    murmur
        .http
        .get(format!("http://{}/v1/servers?{query}", murmur.api))
        .bearer_auth(access_token.expose())
        .send()
        .await
        .expect("the API should answer")
}

async fn list(murmur: &Murmur, access_token: &Secret) -> Vec<Server> {
    list_page(murmur, access_token, PageQuery::default()).await
}

async fn list_page(murmur: &Murmur, access_token: &Secret, page: PageQuery) -> Vec<Server> {
    let mut query = Vec::new();
    query.extend(page.before.map(|id| format!("before={id}")));
    query.extend(page.after.map(|id| format!("after={id}")));
    query.extend(page.limit.map(|limit| format!("limit={limit}")));
    let response = get_list(murmur, access_token, &query.join("&")).await;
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

#[sqlx::test(migrations = false)]
async fn paging_in_either_direction_returns_every_server_once(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let token = &ada.access_token;
    let mut all = Vec::new();
    for name in ["a", "b", "c", "d", "e"] {
        all.push(create_ok(&murmur, token, name).await.server);
    }
    let limit = Some(2);

    let mut page = list_page(
        &murmur,
        token,
        PageQuery {
            limit,
            ..Default::default()
        },
    )
    .await;
    let mut forwards = Vec::new();
    while let Some(last) = page.last() {
        assert!(page.len() <= 2);
        let after = Some(last.id);
        forwards.append(&mut page);
        assert!(forwards.len() <= all.len(), "a server came back twice");
        let query = PageQuery {
            after,
            limit,
            ..Default::default()
        };
        page = list_page(&murmur, token, query).await;
    }
    assert_eq!(forwards, all);

    // Backwards from the newest server. Each page is still oldest first.
    let mut backwards = vec![all[4].clone()];
    loop {
        let query = PageQuery {
            before: Some(backwards[0].id),
            limit,
            ..Default::default()
        };
        let page = list_page(&murmur, token, query).await;
        if page.is_empty() {
            break;
        }
        assert!(page.len() <= 2);
        backwards.splice(0..0, page);
        assert!(backwards.len() <= all.len(), "a server came back twice");
    }
    assert_eq!(backwards, all);

    let between = PageQuery {
        before: Some(all[4].id),
        after: Some(all[0].id),
        limit,
    };
    assert_eq!(list_page(&murmur, token, between).await, all[1..3]);
}

#[sqlx::test(migrations = false)]
async fn a_page_has_50_servers_unless_the_client_asks_for_up_to_100(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let mut all = Vec::new();
    for _ in 0..51 {
        let created = create_ok(&murmur, &ada.access_token, "Engines").await;
        all.push(created.server);
    }

    assert_eq!(list(&murmur, &ada.access_token).await, all[..50]);
    let largest = PageQuery {
        limit: Some(100),
        ..Default::default()
    };
    assert_eq!(list_page(&murmur, &ada.access_token, largest).await, all);
}

#[sqlx::test(migrations = false)]
async fn an_invalid_cursor_or_limit_is_refused(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;

    for (query, fields) in [
        ("limit=0", vec!["limit"]),
        ("limit=101", vec!["limit"]),
        ("limit=-1", vec!["limit"]),
        ("limit=ten", vec!["limit"]),
        ("limit=", vec!["limit"]),
        ("before=nonsense", vec!["before"]),
        ("after=", vec!["after"]),
        (
            "before=1&after=2&limit=999",
            vec!["after", "before", "limit"],
        ),
        ("limit=1&limit=2", vec![]),
    ] {
        let response = get_list(&murmur, &ada.access_token, query).await;
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{query}"
        );
        let error: ErrorResponse = response.json().await.unwrap();
        assert_eq!(error.code, ErrorCode::ValidationFailed);
        assert_eq!(error.details.keys().collect::<Vec<_>>(), fields, "{query}");
    }
}

#[sqlx::test(migrations = false)]
async fn a_user_at_the_server_limit_cannot_create_another(db: PgPool) {
    let mut setup = Setup::new(db);
    assert_eq!(setup.api.max_servers_per_user, 100);
    setup.api.max_servers_per_user = 2;
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    for name in ["Engines", "Poetry"] {
        create_ok(&murmur, &ada.access_token, name).await;
    }

    let response = create(&murmur, &ada.access_token, "One too many").await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let error: ErrorResponse = response.json().await.unwrap();
    assert_eq!(error.code, ErrorCode::ServerLimitReached);
    assert_eq!(error.message, "You can be a member of at most 2 servers.");
    assert_eq!(list(&murmur, &ada.access_token).await.len(), 2);

    // The limit is per user.
    create_ok(&murmur, &grace.access_token, "Compilers").await;
}

#[sqlx::test(migrations = false)]
async fn simultaneous_requests_cannot_pass_the_server_limit(db: PgPool) {
    let mut setup = Setup::new(db.clone());
    setup.api.max_servers_per_user = 1;
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;

    // Blocks writes but not reads, so every request is under way before any can finish.
    let mut blocker = db.begin().await.unwrap();
    sqlx::query("LOCK TABLE members IN SHARE MODE")
        .execute(&mut *blocker)
        .await
        .unwrap();

    let mut requests = JoinSet::new();
    for _ in 0..3 {
        let request = murmur
            .http
            .post(format!("http://{}/v1/servers", murmur.api))
            .bearer_auth(ada.access_token.expose())
            .json(&CreateServerRequest {
                name: "Engines".to_owned(),
            });
        requests.spawn(request.send());
    }
    let all_waiting = async {
        loop {
            let waiting: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_stat_activity
                 WHERE datname = current_database() AND wait_event_type = 'Lock'",
            )
            .fetch_one(&db)
            .await
            .unwrap();
            if waiting == 3 {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(10), all_waiting)
        .await
        .expect("every request should wait for a lock");
    blocker.rollback().await.unwrap();

    let mut created = 0;
    for response in requests.join_all().await {
        let response = response.unwrap();
        if response.status() == StatusCode::CREATED {
            created += 1;
        } else {
            assert_error(
                response,
                StatusCode::CONFLICT,
                ErrorCode::ServerLimitReached,
            )
            .await;
        }
    }
    assert_eq!(created, 1);
    assert_eq!(list(&murmur, &ada.access_token).await.len(), 1);
}
