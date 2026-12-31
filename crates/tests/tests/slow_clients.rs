//! A client that cannot keep up is disconnected before it slows the gateway or fills its memory.

use std::time::Duration;

use murmur_common::events::{Publisher, Topic};
use murmur_protocol::{AuthResponse, ClientOp, CloseCode, GatewayFrame, GatewayOp, Message};
use murmur_tests::{
    GatewayClient, Murmur, Setup, ada, create_server_ok, grace, register_ok, send_ok, shared_server,
};
use sqlx::PgPool;
use tokio::time::timeout;
use uuid::Uuid;

/// The sockets of a slow client hold only a few messages of this length.
fn long_text() -> String {
    "🦀".repeat(4000)
}

/// Settings under which a client counts as too slow after a few long messages.
fn setup(db: PgPool, max_waiting_events: usize) -> Setup {
    let mut setup = Setup::new(db);
    setup.api.message_limit_per_user.requests = 10_000;
    setup.gateway.max_waiting_events = max_waiting_events;
    setup.gateway_send_buffer = Some(16 * 1024);
    setup
}

fn message_create(seq: u64, message: &Message) -> GatewayFrame {
    GatewayFrame {
        seq: Some(seq),
        op: GatewayOp::MessageCreate(message.clone()),
    }
}

/// Connects a client that the gateway notices is not reading, and reads the `HELLO`.
async fn connect(murmur: &Murmur) -> GatewayClient {
    let mut client = GatewayClient::connect_with_small_buffer(&murmur.gateway).await;
    let hello = client.receive().await;
    assert!(matches!(hello.op, GatewayOp::Hello { .. }), "{hello:?}");
    client
}

/// Identifies on a new connection, and also returns the ID of its gateway session.
async fn start(murmur: &Murmur, auth: &AuthResponse) -> (GatewayClient, Uuid) {
    let mut client = connect(murmur).await;
    client.identify(auth).await;
    match client.receive().await.op {
        GatewayOp::Ready {
            gateway_session_id, ..
        } => (client, gateway_session_id),
        other => panic!("expected READY, got {other:?}"),
    }
}

async fn resume(murmur: &Murmur, auth: &AuthResponse, id: Uuid, last_seq: u64) -> GatewayClient {
    let mut client = connect(murmur).await;
    let resume = ClientOp::Resume {
        token: auth.access_token.clone(),
        gateway_session_id: id,
        last_seq,
    };
    client.send(resume).await;
    client
}

#[sqlx::test(migrations = false)]
async fn a_client_that_stops_reading_is_disconnected_and_can_resume(db: PgPool) {
    const MESSAGES: usize = 50;
    let murmur = setup(db, 20).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let channel_id = shared_server(&murmur, &ada, &grace).await.channels[0].id;
    let mut other = GatewayClient::identified(&murmur.gateway, &ada).await;
    let (mut stuck, id) = start(&murmur, &grace).await;

    let text = long_text();
    let mut expected = Vec::new();
    for seq in (2..).take(MESSAGES) {
        let message = message_create(seq, &send_ok(&murmur, &ada, channel_id, &text).await);
        // The stuck client does not delay another one in the same channel.
        let received = timeout(Duration::from_secs(1), other.receive()).await;
        assert_eq!(received.expect("no delay"), message);
        expected.push(message);
    }

    // It reads again, just in time to learn why it was disconnected.
    let mut received = stuck.receive_until_closed(CloseCode::TooSlow).await;
    assert!(received.len() < MESSAGES, "the limit was never reached");

    // It gets the rest, although more events than the limit are waiting.
    let last_seq = received.last().map_or(1, |frame| frame.seq.unwrap());
    let mut client = resume(&murmur, &grace, id, last_seq).await;
    while received.len() < MESSAGES {
        received.push(client.receive().await);
    }
    assert!(received == expected, "every message once and in order");
    let live = send_ok(&murmur, &ada, channel_id, "Back again").await;
    assert_eq!(
        client.receive().await,
        message_create(MESSAGES as u64 + 2, &live)
    );
}

#[sqlx::test(migrations = false)]
async fn a_slow_replay_larger_than_the_limit_does_not_trigger_it(db: PgPool) {
    const MESSAGES: usize = 40;
    let murmur = setup(db, 5).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let channel_id = shared_server(&murmur, &ada, &grace).await.channels[0].id;
    let (client, id) = start(&murmur, &grace).await;
    drop(client);
    let text = long_text();
    let mut expected = Vec::new();
    for seq in (2..).take(MESSAGES) {
        let message = send_ok(&murmur, &ada, channel_id, &text).await;
        expected.push(message_create(seq, &message));
    }

    let mut client = resume(&murmur, &grace, id, 1).await;
    // The replay is stuck by now, and a few new events do not reach the limit.
    tokio::time::sleep(Duration::from_millis(300)).await;
    for seq in (MESSAGES as u64 + 2..).take(3) {
        let message = send_ok(&murmur, &ada, channel_id, "Live").await;
        expected.push(message_create(seq, &message));
    }

    for message in &expected {
        assert!(client.receive().await == *message, "seq {:?}", message.seq);
    }
}

#[sqlx::test(migrations = false)]
async fn new_events_during_a_stuck_replay_count_but_do_not_prevent_a_resume(db: PgPool) {
    let mut setup = setup(db, 15);
    // As many as the first drop misses. The new ones come on top.
    setup.gateway.resume_events = 40;
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let channel_id = shared_server(&murmur, &ada, &grace).await.channels[0].id;
    let (client, id) = start(&murmur, &grace).await;
    drop(client);
    let text = long_text();
    let mut expected = Vec::new();
    for seq in 2..42 {
        let message = send_ok(&murmur, &ada, channel_id, &text).await;
        expected.push(message_create(seq, &message));
    }

    let mut client = resume(&murmur, &grace, id, 1).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    for seq in 42..57 {
        let message = send_ok(&murmur, &ada, channel_id, "Live").await;
        expected.push(message_create(seq, &message));
    }

    let mut received = client.receive_until_closed(CloseCode::TooSlow).await;
    assert!(received.len() < 40, "the replay was never stuck");
    let last_seq = received.last().map_or(1, |frame| frame.seq.unwrap());
    let mut client = resume(&murmur, &grace, id, last_seq).await;
    while received.len() < expected.len() {
        received.push(client.receive().await);
    }
    assert!(received == expected, "every message once and in order");
}

#[sqlx::test(migrations = false)]
async fn events_that_waited_for_the_old_connection_do_not_count_after_a_resume(db: PgPool) {
    let murmur = setup(db, 10).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let channel_id = shared_server(&murmur, &ada, &grace).await.channels[0].id;
    let (_stuck, id) = start(&murmur, &grace).await;
    let text = long_text();
    let mut expected = Vec::new();
    // Most of these wait, but too few to disconnect the stuck client.
    for seq in 2..12 {
        let message = send_ok(&murmur, &ada, channel_id, &text).await;
        expected.push(message_create(seq, &message));
    }

    // Takes over, and is stuck in the replay too.
    let mut client = resume(&murmur, &grace, id, 1).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    for seq in 12..19 {
        let message = send_ok(&murmur, &ada, channel_id, "Live").await;
        expected.push(message_create(seq, &message));
    }

    for message in &expected {
        assert!(client.receive().await == *message, "seq {:?}", message.seq);
    }
}

/// Makes `READY` larger than what the sockets hold.
async fn fill_with_channels(db: &PgPool, server_id: Uuid) {
    sqlx::query(
        "INSERT INTO channels (id, server_id, type, name, topic)
         SELECT gen_random_uuid(), $1, 'text', 'big-' || n, repeat('x', 1000)
         FROM generate_series(1, 99) n",
    )
    .bind(server_id)
    .execute(db)
    .await
    .expect("the channels can be added");
}

/// A client that is still receiving `READY` could not resume.
// Windows takes in the whole frame at once, however small the buffer is.
#[cfg(not(windows))]
#[sqlx::test(migrations = false)]
async fn events_that_arrive_while_ready_is_sent_do_not_count(db: PgPool) {
    let murmur = setup(db.clone(), 5).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let server = shared_server(&murmur, &ada, &grace).await;
    fill_with_channels(&db, server.server.id).await;
    let mut client = connect(&murmur).await;

    client.identify(&grace).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mut expected = Vec::new();
    for seq in 2..10 {
        let message = send_ok(&murmur, &ada, server.channels[0].id, "Meanwhile").await;
        expected.push(message_create(seq, &message));
    }

    client.expect_ready().await;
    for message in &expected {
        assert_eq!(client.receive().await, *message);
    }
}

#[sqlx::test(migrations = false)]
async fn events_that_waited_for_ready_do_not_count(db: PgPool) {
    let mut setup = setup(db.clone(), 5);
    // Nothing was missed, so this limit does not matter either.
    setup.gateway.resume_events = 3;
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let server = shared_server(&murmur, &ada, &grace).await;
    fill_with_channels(&db, server.server.id).await;
    let mut client = connect(&murmur).await;
    // Holds up `READY` after the gateway follows the channel.
    let mut transaction = db.begin().await.unwrap();
    sqlx::query("LOCK TABLE sessions IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *transaction)
        .await
        .unwrap();

    client.identify(&grace).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mut expected = Vec::new();
    for seq in 2..10 {
        let message = send_ok(&murmur, &ada, server.channels[0].id, "Early").await;
        expected.push(message_create(seq, &message));
    }
    transaction.rollback().await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;

    client.expect_ready().await;
    for message in &expected {
        assert_eq!(client.receive().await, *message);
    }
}

#[sqlx::test(migrations = false)]
async fn events_that_waited_for_the_database_do_not_count(db: PgPool) {
    let setup = setup(db.clone(), 5);
    let publisher = Publisher::new(&setup.gateway.redis).unwrap();
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let channel = server.channels[0].clone();
    let topic = Topic::Channel(channel.id);
    let message = send_ok(&murmur, &ada, channel.id, &long_text()).await;
    let (mut client, _) = start(&murmur, &ada).await;
    let mut transaction = db.begin().await.unwrap();
    sqlx::query("LOCK TABLE channels IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *transaction)
        .await
        .unwrap();

    // Published here, because the API needs the database too. The gateway checks access to the
    // channel, so the messages have to wait.
    let created = GatewayOp::ChannelCreate {
        server_id: server.server.id,
        channel,
    };
    publisher.publish(topic, &created).await;
    for _ in 0..20 {
        let event = GatewayOp::MessageCreate(message.clone());
        publisher.publish(topic, &event).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    transaction.rollback().await.unwrap();
    // The gateway sends them all at once, which is more than the sockets hold.
    tokio::time::sleep(Duration::from_millis(300)).await;

    assert_eq!(client.receive().await.op, created);
    for seq in 3..23 {
        assert!(client.receive().await == message_create(seq, &message));
    }
}
