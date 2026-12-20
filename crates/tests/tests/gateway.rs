use std::time::{Duration, Instant};

use murmur_protocol::{
    ActivePresence, Channel, ChannelType, ClientOp, CloseCode, CurrentUser, ErrorCode,
    GatewayFrame, GatewayOp, Secret, ServerWithChannels,
};
use murmur_tests::{
    GatewayClient, Murmur, Setup, ada, assert_error, assert_refresh_refused, create_server_ok,
    grace, login_ok, logout, refresh_ok, register_ok,
};
use reqwest::StatusCode;
use sqlx::PgPool;
use tokio_tungstenite::tungstenite::Message;
use uuid::Uuid;

/// Connects and reads the `HELLO`.
async fn connect(murmur: &Murmur) -> GatewayClient {
    let mut client = GatewayClient::connect(murmur).await;
    let hello = client.receive().await;
    assert!(matches!(hello.op, GatewayOp::Hello { .. }), "{hello:?}");
    client
}

fn resume() -> ClientOp {
    ClientOp::Resume {
        token: "access".into(),
        gateway_session_id: Uuid::nil(),
        last_seq: 1,
    }
}

fn identify(token: &Secret) -> ClientOp {
    ClientOp::Identify {
        token: token.clone(),
    }
}

/// Identifies, and returns the gateway session ID and the user from `READY`.
async fn identify_ok(client: &mut GatewayClient, token: &Secret) -> (Uuid, CurrentUser) {
    client.send(identify(token)).await;
    let ready = client.receive().await;
    assert_eq!(ready.seq, Some(1));
    match ready.op {
        GatewayOp::Ready {
            gateway_session_id,
            user,
            ..
        } => (gateway_session_id, user),
        other => panic!("expected READY, got {other:?}"),
    }
}

/// Identifies on a new connection, and returns the servers from `READY`.
async fn servers_in_ready(murmur: &Murmur, token: &Secret) -> Vec<ServerWithChannels> {
    let mut client = connect(murmur).await;
    client.send(identify(token)).await;
    match client.receive().await.op {
        GatewayOp::Ready { servers, .. } => servers,
        other => panic!("expected READY, got {other:?}"),
    }
}

/// Checks that a new connection cannot identify with this token.
async fn assert_identify_refused(murmur: &Murmur, token: &Secret) {
    let mut client = connect(murmur).await;
    client.send(identify(token)).await;
    client.assert_closed(CloseCode::BadToken).await;
}

async fn assert_heartbeat_acknowledged(client: &mut GatewayClient) {
    client.send(ClientOp::Heartbeat { last_seq: 1 }).await;
    let ack = GatewayFrame {
        seq: None,
        op: GatewayOp::HeartbeatAck {},
    };
    assert_eq!(client.receive().await, ack);
}

fn typing() -> ClientOp {
    ClientOp::Typing {
        channel_id: Uuid::nil(),
    }
}

fn idle() -> ClientOp {
    ClientOp::PresenceUpdate {
        presence: ActivePresence::Idle,
    }
}

fn invalid_session() -> GatewayFrame {
    GatewayFrame {
        seq: None,
        op: GatewayOp::InvalidSession {},
    }
}

/// A valid `RESUME` padded with spaces to exactly `size` bytes.
fn resume_of_size(size: usize) -> Message {
    let frame = format!(
        r#"{{"op":"RESUME","seq":null,"d":{{"token":"access","gateway_session_id":"{}","last_seq":1}}}}"#,
        Uuid::nil()
    );
    Message::text(format!("{frame:<size$}"))
}

#[sqlx::test(migrations = false)]
async fn connecting_tells_the_client_how_often_to_send_heartbeats(db: PgPool) {
    let mut setup = Setup::new(db);
    setup.gateway.heartbeat_interval = Duration::from_millis(1234);
    let murmur = setup.start().await;

    let mut client = GatewayClient::connect(&murmur).await;

    assert_eq!(
        client.receive().await,
        GatewayFrame {
            seq: None,
            op: GatewayOp::Hello {
                heartbeat_interval_ms: 1234
            },
        }
    );
}

#[sqlx::test(migrations = false)]
async fn a_missing_or_unsupported_version_is_refused(db: PgPool) {
    let murmur = Setup::new(db).start().await;

    for query in ["", "?v=", "?v=2", "?v=one", "?v=1&v=1"] {
        let response = murmur
            .http
            .get(format!("http://{}/gateway{query}", murmur.gateway))
            .header("connection", "upgrade")
            .header("upgrade", "websocket")
            .header("sec-websocket-version", "13")
            .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
            .send()
            .await
            .unwrap();
        assert_error(
            response,
            StatusCode::UNPROCESSABLE_ENTITY,
            ErrorCode::ValidationFailed,
        )
        .await;
    }
}

#[sqlx::test(migrations = false)]
async fn a_plain_http_request_is_refused_in_the_shared_error_shape(db: PgPool) {
    let murmur = Setup::new(db).start().await;

    let url = format!("http://{}/gateway?v=1", murmur.gateway);
    let response = murmur.http.get(url).send().await.unwrap();

    assert_error(
        response,
        StatusCode::BAD_REQUEST,
        ErrorCode::ValidationFailed,
    )
    .await;
}

#[sqlx::test(migrations = false)]
async fn a_connection_that_does_not_identify_in_time_is_closed(db: PgPool) {
    let mut setup = Setup::new(db);
    setup.gateway.identify_timeout = Duration::from_millis(300);
    let murmur = setup.start().await;
    let started = Instant::now();
    let mut client = connect(&murmur).await;

    client.assert_closed(CloseCode::NotIdentified).await;

    assert!(started.elapsed() >= Duration::from_millis(300));
}

#[sqlx::test(migrations = false)]
async fn a_failed_resume_does_not_extend_the_time_to_identify(db: PgPool) {
    let mut setup = Setup::new(db);
    setup.gateway.identify_timeout = Duration::from_secs(1);
    let murmur = setup.start().await;
    let mut client = connect(&murmur).await;
    let connected = Instant::now();

    tokio::time::sleep(Duration::from_millis(600)).await;
    client.send(resume()).await;
    assert_eq!(client.receive().await, invalid_session());
    client.assert_closed(CloseCode::NotIdentified).await;

    // A deadline that restarted would pass after 1.6 seconds.
    assert!(connected.elapsed() < Duration::from_millis(1500));
}

#[sqlx::test(migrations = false)]
async fn a_frame_that_needs_a_gateway_session_closes_the_connection(db: PgPool) {
    let murmur = Setup::new(db).start().await;

    for op in [ClientOp::Heartbeat { last_seq: 0 }, typing(), idle()] {
        let mut client = connect(&murmur).await;
        client.send(op).await;
        client.assert_closed(CloseCode::NotIdentified).await;
    }
}

#[sqlx::test(migrations = false)]
async fn typing_and_presence_do_not_replace_heartbeats(db: PgPool) {
    let mut setup = Setup::new(db);
    setup.gateway.heartbeat_timeout = Duration::from_secs(1);
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let mut client = connect(&murmur).await;
    identify_ok(&mut client, &ada.access_token).await;
    let identified = Instant::now();

    client.send(typing()).await;
    client.send(idle()).await;
    assert_heartbeat_acknowledged(&mut client).await;

    tokio::time::sleep(Duration::from_millis(600)).await;
    client.send(typing()).await;
    client.assert_closed(CloseCode::HeartbeatTimeout).await;

    // A deadline that restarted would pass after 1.6 seconds.
    assert!(identified.elapsed() < Duration::from_millis(1500));
}

#[sqlx::test(migrations = false)]
async fn a_malformed_frame_closes_the_connection(db: PgPool) {
    let murmur = Setup::new(db).start().await;

    for message in [
        Message::text("not json"),
        Message::text("{}"),
        Message::text(r#"{"op":"NOPE","seq":null,"d":{}}"#),
        Message::text(r#"{"op":"HEARTBEAT","seq":null,"d":{}}"#),
        Message::binary(r#"{"op":"HEARTBEAT","seq":null,"d":{"last_seq":0}}"#),
    ] {
        let mut client = connect(&murmur).await;
        client.send_raw(message).await;
        client.assert_closed(CloseCode::BadFrame).await;
    }
}

#[sqlx::test(migrations = false)]
async fn a_frame_over_16_kib_closes_the_connection(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let mut client = connect(&murmur).await;

    client.send_raw(resume_of_size(16 * 1024)).await;
    assert_eq!(client.receive().await, invalid_session());

    client.send_raw(resume_of_size(16 * 1024 + 1)).await;
    client.assert_closed(CloseCode::BadFrame).await;
}

#[sqlx::test(migrations = false)]
async fn a_failed_resume_leaves_the_connection_open(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let mut client = connect(&murmur).await;

    // The second answer shows that the first did not close the connection.
    for _ in 0..2 {
        client.send(resume()).await;
        assert_eq!(client.receive().await, invalid_session());
    }
}

#[sqlx::test(migrations = false)]
async fn an_open_connection_does_not_stop_the_gateway_from_shutting_down(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let _client = connect(&murmur).await;

    murmur.stop_gateway().await;
}

#[sqlx::test(migrations = false)]
async fn identifying_tells_the_client_who_it_is(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;

    let mut first = connect(&murmur).await;
    let (first_id, user) = identify_ok(&mut first, &ada.access_token).await;
    assert_eq!(user, ada.user);

    // Every connection gets a gateway session of its own.
    let mut second = connect(&murmur).await;
    let (second_id, _) = identify_ok(&mut second, &ada.access_token).await;
    assert_ne!(first_id, second_id);
}

/// The exit check of the Foundation milestone.
#[sqlx::test(migrations = false)]
async fn a_new_user_can_create_a_server_and_see_it_after_connecting(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    register_ok(&murmur, &ada()).await;
    let ada = login_ok(&murmur, "ada@example.com", "correct horse battery").await;
    let created = create_server_ok(&murmur, &ada.access_token, "Analytical Engines").await;

    let mut client = connect(&murmur).await;
    client.send(identify(&ada.access_token)).await;
    let ready = client.receive().await;
    assert_eq!(ready.seq, Some(1));
    let GatewayOp::Ready { user, servers, .. } = ready.op else {
        panic!("expected READY, got {ready:?}");
    };
    assert_eq!(user, ada.user);
    let [server] = servers.as_slice() else {
        panic!("expected one server, got {servers:?}");
    };
    assert_eq!(*server, created);
    let [general] = server.channels.as_slice() else {
        panic!("expected one channel, got {:?}", server.channels);
    };
    assert_eq!(general.name, "general");

    assert_heartbeat_acknowledged(&mut client).await;
}

#[sqlx::test(migrations = false)]
async fn ready_lists_exactly_the_servers_the_user_is_a_member_of(db: PgPool) {
    let murmur = Setup::new(db.clone()).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    assert_eq!(servers_in_ready(&murmur, &ada.access_token).await, []);

    let first = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let joined = create_server_ok(&murmur, &grace.access_token, "Compilers").await;
    let hidden = create_server_ok(&murmur, &grace.access_token, "Engines").await;
    let last = create_server_ok(&murmur, &ada.access_token, "Poetry").await;
    // No route joins a server yet.
    sqlx::query("INSERT INTO members (server_id, user_id) VALUES ($1, $2)")
        .bind(joined.server.id)
        .bind(ada.user.id)
        .execute(&db)
        .await
        .unwrap();

    assert_eq!(
        servers_in_ready(&murmur, &ada.access_token).await,
        [first, joined.clone(), last]
    );
    // Servers with several members are not listed more than once.
    assert_eq!(
        servers_in_ready(&murmur, &grace.access_token).await,
        [joined, hidden]
    );
}

#[sqlx::test(migrations = false)]
async fn ready_lists_every_channel_of_each_server(db: PgPool) {
    let murmur = Setup::new(db.clone()).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let mut several = create_server_ok(&murmur, &ada.access_token, "Several").await;
    let mut none = create_server_ok(&murmur, &ada.access_token, "None").await;
    let one = create_server_ok(&murmur, &ada.access_token, "One").await;

    // No route creates or deletes a channel yet.
    let random = Channel {
        id: Uuid::now_v7(),
        kind: ChannelType::Text,
        name: "random".to_owned(),
        topic: String::new(),
    };
    sqlx::query("INSERT INTO channels (id, server_id, type, name) VALUES ($1, $2, 'text', $3)")
        .bind(random.id)
        .bind(several.server.id)
        .bind(&random.name)
        .execute(&db)
        .await
        .unwrap();
    several.channels.push(random);
    sqlx::query("DELETE FROM channels WHERE server_id = $1")
        .bind(none.server.id)
        .execute(&db)
        .await
        .unwrap();
    none.channels.clear();

    assert_eq!(
        servers_in_ready(&murmur, &ada.access_token).await,
        [several, none, one]
    );
}

#[sqlx::test(migrations = false)]
async fn logging_out_refuses_new_connections_but_keeps_open_ones(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let current = register_ok(&murmur, &ada()).await;
    let other = login_ok(&murmur, "ada@example.com", "correct horse battery").await;
    let mut open = connect(&murmur).await;
    identify_ok(&mut open, &current.access_token).await;

    let response = logout(&murmur, &current.access_token).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    assert_identify_refused(&murmur, &current.access_token).await;
    assert_heartbeat_acknowledged(&mut open).await;
    // The user's other sessions still work.
    identify_ok(&mut connect(&murmur).await, &other.access_token).await;
}

#[sqlx::test(migrations = false)]
async fn a_revoked_session_cannot_identify(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let newest = refresh_ok(&murmur, &ada.refresh_token).await;
    identify_ok(&mut connect(&murmur).await, &newest.access_token).await;

    // Using an old refresh token ends the session.
    assert_refresh_refused(&murmur, &ada.refresh_token).await;

    assert_identify_refused(&murmur, &newest.access_token).await;
}

#[sqlx::test(migrations = false)]
async fn an_expired_session_cannot_identify(db: PgPool) {
    let murmur = Setup::new(db.clone()).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    sqlx::query("UPDATE sessions SET expires_at = now()")
        .execute(&db)
        .await
        .unwrap();

    assert_identify_refused(&murmur, &ada.access_token).await;
}

#[sqlx::test(migrations = false)]
async fn an_invalid_access_token_closes_the_connection(db: PgPool) {
    let mut other = Setup::new(db.clone());
    other.api.signing_secret = "another-signing-secret-that-only-tests-use".into();
    let forged = register_ok(&other.start().await, &ada()).await.access_token;
    let murmur = Setup::new(db).start().await;

    for token in ["".into(), "nonsense".into(), forged] {
        assert_identify_refused(&murmur, &token).await;
    }
}

#[sqlx::test(migrations = false)]
async fn the_token_of_a_deleted_user_closes_the_connection(db: PgPool) {
    let murmur = Setup::new(db.clone()).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    sqlx::query("DELETE FROM users").execute(&db).await.unwrap();

    assert_identify_refused(&murmur, &ada.access_token).await;
}

#[sqlx::test(migrations = false)]
async fn an_access_token_expiring_does_not_close_an_open_connection(db: PgPool) {
    let mut setup = Setup::new(db);
    setup.api.access_token_lifetime = Duration::from_secs(2);
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let mut open = connect(&murmur).await;
    identify_ok(&mut open, &ada.access_token).await;

    // Expiry is stored in whole seconds, so this always passes it.
    tokio::time::sleep(Duration::from_millis(3100)).await;
    assert_identify_refused(&murmur, &ada.access_token).await;

    assert_heartbeat_acknowledged(&mut open).await;
}

#[sqlx::test(migrations = false)]
async fn identifying_or_resuming_after_identifying_closes_the_connection(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;

    for again in [identify(&ada.access_token), resume()] {
        let mut client = connect(&murmur).await;
        identify_ok(&mut client, &ada.access_token).await;
        client.send(again).await;
        client.assert_closed(CloseCode::AlreadyIdentified).await;
    }
}

#[sqlx::test(migrations = false)]
async fn a_client_can_identify_after_a_failed_resume(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let mut client = connect(&murmur).await;

    client.send(resume()).await;
    assert_eq!(client.receive().await, invalid_session());

    identify_ok(&mut client, &ada.access_token).await;
}

#[sqlx::test(migrations = false)]
async fn heartbeats_keep_a_connection_open_until_they_stop(db: PgPool) {
    let mut setup = Setup::new(db);
    // Shorter than the test, so that it would close a connection that has identified.
    setup.gateway.identify_timeout = Duration::from_secs(1);
    setup.gateway.heartbeat_timeout = Duration::from_secs(1);
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let mut client = connect(&murmur).await;
    identify_ok(&mut client, &ada.access_token).await;

    for _ in 0..4 {
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_heartbeat_acknowledged(&mut client).await;
    }
    let last_ack = Instant::now();
    client.assert_closed(CloseCode::HeartbeatTimeout).await;

    assert!(last_ack.elapsed() >= Duration::from_millis(900));
}

#[sqlx::test(migrations = false)]
async fn only_heartbeats_keep_a_connection_open(db: PgPool) {
    let mut setup = Setup::new(db);
    setup.gateway.heartbeat_timeout = Duration::from_secs(1);
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let mut client = connect(&murmur).await;
    identify_ok(&mut client, &ada.access_token).await;
    let identified = Instant::now();

    tokio::time::sleep(Duration::from_millis(600)).await;
    client.send_raw(Message::Pong("".into())).await;
    client.assert_closed(CloseCode::HeartbeatTimeout).await;

    // A deadline that restarted would pass after 1.6 seconds.
    assert!(identified.elapsed() < Duration::from_millis(1500));
}

#[sqlx::test(migrations = false)]
async fn a_failure_on_our_side_does_not_blame_the_token(db: PgPool) {
    let murmur = Setup::new(db.clone()).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let mut client = connect(&murmur).await;
    db.close().await;

    client.send(identify(&ada.access_token)).await;

    // The standard code for an internal error.
    client.assert_closed(1011u16).await;
}

#[sqlx::test(migrations = false)]
async fn a_stalled_database_does_not_hold_the_connection(db: PgPool) {
    let mut setup = Setup::new(db.clone());
    setup.gateway.ready_timeout = Duration::from_millis(300);
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let mut client = connect(&murmur).await;
    // Every query on the table waits until this transaction ends.
    let mut transaction = db.begin().await.unwrap();
    sqlx::query("LOCK TABLE users IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *transaction)
        .await
        .unwrap();

    client.send(identify(&ada.access_token)).await;

    // The standard code for an internal error.
    client.assert_closed(1011u16).await;
    transaction.rollback().await.unwrap();
}
