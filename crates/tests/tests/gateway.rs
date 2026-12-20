use std::time::{Duration, Instant};

use murmur_protocol::{ClientOp, CloseCode, ErrorCode, GatewayFrame, GatewayOp};
use murmur_tests::{GatewayClient, Murmur, Setup, assert_error};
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
async fn a_heartbeat_before_identifying_closes_the_connection(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let mut client = connect(&murmur).await;

    client.send(ClientOp::Heartbeat { last_seq: 0 }).await;

    client.assert_closed(CloseCode::NotIdentified).await;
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
