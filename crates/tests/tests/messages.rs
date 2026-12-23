use murmur_protocol::{
    AuthResponse, ErrorCode, ErrorResponse, Message, MessageList, SendMessageRequest, User,
};
use murmur_tests::{
    Murmur, Setup, accept_ok, ada, assert_error, create_invite, create_server_ok, grace,
    register_ok, send_message,
};
use reqwest::{Response, StatusCode};
use sqlx::PgPool;
use tokio::task::JoinSet;
use uuid::Uuid;

async fn send(murmur: &Murmur, auth: &AuthResponse, channel_id: Uuid, content: &str) -> Response {
    let request = SendMessageRequest {
        content: content.into(),
        nonce: Uuid::new_v4(),
        reply_to_id: None,
    };
    send_message(murmur, auth, channel_id, &request).await
}

async fn send_ok(murmur: &Murmur, auth: &AuthResponse, channel_id: Uuid, content: &str) -> Message {
    let response = send(murmur, auth, channel_id, content).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.expect("a message")
}

/// Reads the history with this query string.
async fn history_request(
    murmur: &Murmur,
    auth: &AuthResponse,
    channel_id: Uuid,
    query: &str,
) -> Response {
    murmur
        .http
        .get(format!(
            "http://{}/v1/channels/{channel_id}/messages?{query}",
            murmur.api
        ))
        .bearer_auth(auth.access_token.expose())
        .send()
        .await
        .expect("the API should answer")
}

async fn history(
    murmur: &Murmur,
    auth: &AuthResponse,
    channel_id: Uuid,
    query: &str,
) -> Vec<Message> {
    let response = history_request(murmur, auth, channel_id, query).await;
    assert_eq!(response.status(), StatusCode::OK, "{query:?}");
    let list: MessageList = response.json().await.expect("a list of messages");
    list.messages
}

/// Starts the services with a server owned by Ada, and returns its first channel.
async fn ada_with_a_channel(db: PgPool) -> (Murmur, AuthResponse, Uuid) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let channel_id = server.channels[0].id;
    (murmur, ada, channel_id)
}

#[sqlx::test(migrations = false)]
async fn a_member_sends_a_message_and_finds_it_in_the_history(db: PgPool) {
    let (murmur, ada, channel_id) = ada_with_a_channel(db).await;
    let request = SendMessageRequest {
        content: "Hello, **engines**!".into(),
        nonce: Uuid::new_v4(),
        reply_to_id: None,
    };

    let response = send_message(&murmur, &ada, channel_id, &request).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let sent: Message = response.json().await.expect("a message");
    assert_eq!(sent.channel_id, channel_id);
    assert_eq!(
        sent.author,
        User {
            id: ada.user.id,
            username: "Ada.L".to_owned(),
            display_name: "Ada".to_owned(),
        }
    );
    assert_eq!(sent.content, request.content);
    assert_eq!(sent.nonce, request.nonce);
    assert_eq!(sent.edited_at_ms, None);
    assert_eq!(sent.reply_to, None);

    assert_eq!(history(&murmur, &ada, channel_id, "").await, [sent]);
}

#[sqlx::test(migrations = false)]
async fn a_message_has_1_to_4000_characters_as_the_client_counts_them(db: PgPool) {
    let (murmur, ada, channel_id) = ada_with_a_channel(db).await;
    // One character each to `Array.from`, but two to `String.length` and four bytes in UTF-8.
    let longest = "🦀".repeat(4000);
    let sent = send_ok(&murmur, &ada, channel_id, &longest).await;
    assert_eq!(sent.content.expose(), longest);
    // Spaces count, and are kept as written.
    send_ok(&murmur, &ada, channel_id, "  x\n").await;

    for refused in [
        format!("{longest}a"),
        String::new(),
        " \n\t".to_owned(),
        // Postgres cannot store it.
        "a\0b".to_owned(),
    ] {
        let response = send(&murmur, &ada, channel_id, &refused).await;
        let chars = refused.chars().count();
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{chars} characters"
        );
        let error: ErrorResponse = response.json().await.expect("the shared error shape");
        assert_eq!(error.code, ErrorCode::ValidationFailed);
        assert_eq!(error.details.keys().collect::<Vec<_>>(), ["content"]);
    }
    assert_eq!(history(&murmur, &ada, channel_id, "").await.len(), 2);
}

#[sqlx::test(migrations = false)]
async fn a_reply_is_refused_until_replies_exist(db: PgPool) {
    let (murmur, ada, channel_id) = ada_with_a_channel(db).await;
    let original = send_ok(&murmur, &ada, channel_id, "Question?").await;
    let reply = SendMessageRequest {
        content: "Answer".into(),
        nonce: Uuid::new_v4(),
        reply_to_id: Some(original.id),
    };

    let response = send_message(&murmur, &ada, channel_id, &reply).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let error: ErrorResponse = response.json().await.expect("the shared error shape");
    assert_eq!(error.details.keys().collect::<Vec<_>>(), ["reply_to_id"]);
    assert_eq!(history(&murmur, &ada, channel_id, "").await, [original]);
}

#[sqlx::test(migrations = false)]
async fn both_routes_need_a_valid_access_token(db: PgPool) {
    let (murmur, _, channel_id) = ada_with_a_channel(db).await;
    let url = format!("http://{}/v1/channels/{channel_id}/messages", murmur.api);
    let body = SendMessageRequest {
        content: "Hello".into(),
        nonce: Uuid::new_v4(),
        reply_to_id: None,
    };

    for request in [murmur.http.get(&url), murmur.http.post(&url).json(&body)] {
        let without_token = request.try_clone().expect("the request has no stream");
        for request in [without_token, request.bearer_auth("nonsense")] {
            let response = request.send().await.expect("the API should answer");
            assert_error(response, StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized).await;
        }
    }
}

#[sqlx::test(migrations = false)]
async fn sending_again_with_the_same_nonce_returns_the_saved_message(db: PgPool) {
    let (murmur, ada, channel_id) = ada_with_a_channel(db).await;
    let request = SendMessageRequest {
        content: "Once".into(),
        nonce: Uuid::new_v4(),
        reply_to_id: None,
    };
    let first = send_message(&murmur, &ada, channel_id, &request).await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let first: Message = first.json().await.expect("a message");

    // Even with other text, it is the same message.
    let again = SendMessageRequest {
        content: "Twice".into(),
        ..request
    };
    let second = send_message(&murmur, &ada, channel_id, &again).await;
    assert_eq!(second.status(), StatusCode::OK);
    assert_eq!(second.json::<Message>().await.expect("a message"), first);
    assert_eq!(history(&murmur, &ada, channel_id, "").await, [first]);
}

#[sqlx::test(migrations = false)]
async fn requests_with_the_same_nonce_at_the_same_time_save_one_message(db: PgPool) {
    let (murmur, ada, channel_id) = ada_with_a_channel(db).await;
    let request = SendMessageRequest {
        content: "Hello?".into(),
        nonce: Uuid::new_v4(),
        reply_to_id: None,
    };
    let url = format!("http://{}/v1/channels/{channel_id}/messages", murmur.api);
    // Spawned tasks cannot borrow the test's values, so each takes a request of its own.
    let mut requests = JoinSet::new();
    for _ in 0..10 {
        let send = murmur
            .http
            .post(&url)
            .bearer_auth(ada.access_token.expose())
            .json(&request)
            .send();
        requests.spawn(async move {
            let response = send.await.expect("the API should answer");
            let status = response.status();
            (status, response.json::<Message>().await.expect("a message"))
        });
    }
    let answers = requests.join_all().await;

    let created = answers
        .iter()
        .filter(|(status, _)| *status == StatusCode::CREATED)
        .count();
    assert_eq!(created, 1, "{answers:?}");
    let saved = history(&murmur, &ada, channel_id, "").await;
    let [message] = saved.as_slice() else {
        panic!("expected one message, got {saved:?}");
    };
    for (_, answer) in answers {
        assert_eq!(&answer, message);
    }
}

#[sqlx::test(migrations = false)]
async fn every_member_reads_and_writes_but_others_find_nothing(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let channel_id = server.channels[0].id;
    let from_ada = send_ok(&murmur, &ada, channel_id, "Welcome").await;

    // An unknown channel looks the same as one in a server Grace is not in.
    for id in [channel_id, Uuid::now_v7()] {
        let response = send(&murmur, &grace, id, "Let me in").await;
        assert_error(response, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
        let response = history_request(&murmur, &grace, id, "").await;
        assert_error(response, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
    }
    // Even a body that breaks the rules gets "not found".
    let response = send(&murmur, &grace, channel_id, "").await;
    assert_error(response, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;

    let invite = create_invite(&murmur, &ada, server.server.id, &Default::default()).await;
    accept_ok(&murmur, &grace, &invite).await;

    // A new member reads what was written before they joined.
    let from_grace = send_ok(&murmur, &grace, channel_id, "Hello").await;
    assert_eq!(from_grace.author.display_name, "Grace");
    let expected = [from_grace, from_ada];
    assert_eq!(history(&murmur, &grace, channel_id, "").await, expected);
    assert_eq!(history(&murmur, &ada, channel_id, "").await, expected);
}

#[sqlx::test(migrations = false)]
async fn history_pages_with_before_after_and_limit_newest_first(db: PgPool) {
    let (murmur, ada, channel_id) = ada_with_a_channel(db).await;
    let other = create_server_ok(&murmur, &ada.access_token, "Elsewhere").await;
    send_ok(&murmur, &ada, other.channels[0].id, "Not here").await;
    let mut sent = Vec::new();
    for n in 0..51 {
        sent.push(send_ok(&murmur, &ada, channel_id, &format!("Message {n}")).await);
    }
    let ids = |messages: Vec<Message>| messages.into_iter().map(|m| m.id).collect::<Vec<_>>();
    // The IDs of these messages, newest first.
    let expect =
        |range: std::ops::Range<usize>| sent[range].iter().rev().map(|m| m.id).collect::<Vec<_>>();
    let history = async |query: String| ids(history(&murmur, &ada, channel_id, &query).await);

    assert_eq!(history(String::new()).await, expect(1..51));
    assert_eq!(history("limit=100".into()).await, expect(0..51));
    assert_eq!(history("limit=2".into()).await, expect(49..51));
    let before = sent[10].id;
    assert_eq!(
        history(format!("before={before}&limit=3")).await,
        expect(7..10)
    );
    // The page starts right after `after`, even when more would fit before `before`.
    let after = sent[3].id;
    assert_eq!(
        history(format!("after={after}&limit=3")).await,
        expect(4..7)
    );
    assert_eq!(
        history(format!("after={after}&before={before}")).await,
        expect(4..10)
    );
    assert_eq!(
        history(format!("after={after}&before={before}&limit=2")).await,
        expect(4..6)
    );
    let newest = sent[50].id;
    assert_eq!(history(format!("after={newest}")).await, Vec::<Uuid>::new());

    for query in ["limit=0", "limit=101", "before=10", "after=x"] {
        let response = history_request(&murmur, &ada, channel_id, query).await;
        assert_error(
            response,
            StatusCode::UNPROCESSABLE_ENTITY,
            ErrorCode::ValidationFailed,
        )
        .await;
    }
}
