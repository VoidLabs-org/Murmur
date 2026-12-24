//! Messages arriving on open connections.

use std::{env, pin::pin, time::Duration};

use murmur_protocol::{
    AuthResponse, CreateInviteRequest, GatewayFrame, GatewayOp, Message, SendMessageRequest,
    ServerWithChannels,
};
use murmur_tests::{
    GatewayClient, Murmur, Setup, accept_ok, ada, create_invite, create_server_ok, grace,
    register_ok, send_message, send_ok,
};
use reqwest::StatusCode;
use sqlx::PgPool;
use tokio::{net::TcpListener, time::timeout};
use uuid::Uuid;

/// Creates a server that both users are members of.
async fn shared_server(
    murmur: &Murmur,
    owner: &AuthResponse,
    member: &AuthResponse,
) -> ServerWithChannels {
    let server = create_server_ok(murmur, &owner.access_token, "Engines").await;
    let request = CreateInviteRequest::default();
    let invite = create_invite(murmur, owner, server.server.id, &request).await;
    accept_ok(murmur, member, &invite).await
}

fn message_create(seq: u64, message: &Message) -> GatewayFrame {
    GatewayFrame {
        seq: Some(seq),
        op: GatewayOp::MessageCreate(message.clone()),
    }
}

/// Waits until `condition` holds, and fails if it takes too long.
async fn wait_until(what: &str, mut condition: impl AsyncFnMut() -> bool) {
    let reached = async {
        while !condition().await {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(5), reached)
        .await
        .unwrap_or_else(|_| panic!("{what} should happen soon"));
}

/// Waits until a query of this test's database waits for a lock.
async fn wait_for_blocked_query(db: &PgPool) {
    wait_until("a query waiting for a lock", async || {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM pg_stat_activity
                            WHERE datname = current_database() AND wait_event_type = 'Lock')",
        )
        .fetch_one(db)
        .await
        .expect("Postgres should answer")
    })
    .await;
}

#[sqlx::test(migrations = false)]
async fn a_message_reaches_every_connected_member_on_any_gateway(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let other_gateway = murmur.start_second_gateway().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let channel_id = shared_server(&murmur, &ada, &grace).await.channels[0].id;
    let mut clients = [
        GatewayClient::identified(&murmur.gateway, &ada).await,
        GatewayClient::identified(&murmur.gateway, &grace).await,
        GatewayClient::identified(&other_gateway.addr, &grace).await,
    ];

    // The reply holds the nonce, so comparing whole messages covers it.
    let first = send_ok(&murmur, &ada, channel_id, "Hello!").await;
    let second = send_ok(&murmur, &grace, channel_id, "Hi, Ada.").await;

    for client in &mut clients {
        assert_eq!(client.receive().await, message_create(2, &first));
        assert_eq!(client.receive().await, message_create(3, &second));
    }
}

#[sqlx::test(migrations = false)]
async fn a_message_does_not_reach_a_non_member(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let shared = shared_server(&murmur, &ada, &grace).await.channels[0].id;
    let private = create_server_ok(&murmur, &ada.access_token, "Private").await;
    let mut member = GatewayClient::identified(&murmur.gateway, &ada).await;
    let mut stranger = GatewayClient::identified(&murmur.gateway, &grace).await;

    let hidden = send_ok(&murmur, &ada, private.channels[0].id, "Just me.").await;
    let visible = send_ok(&murmur, &ada, shared, "Hello, Grace!").await;

    assert_eq!(member.receive().await, message_create(2, &hidden));
    assert_eq!(member.receive().await, message_create(3, &visible));
    // The first message would have arrived before this one.
    assert_eq!(stranger.receive().await, message_create(2, &visible));
}

#[sqlx::test(migrations = false)]
async fn sending_again_with_the_same_nonce_announces_nothing_new(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let channel_id = server.channels[0].id;
    let mut client = GatewayClient::identified(&murmur.gateway, &ada).await;
    let request = SendMessageRequest {
        content: "Once".into(),
        nonce: Uuid::new_v4(),
        reply_to_id: None,
    };

    let sent = send_message(&murmur, &ada, channel_id, &request).await;
    let sent: Message = sent.json().await.unwrap();
    let again = send_message(&murmur, &ada, channel_id, &request).await;
    assert_eq!(again.status(), StatusCode::OK);
    let next = send_ok(&murmur, &ada, channel_id, "Next").await;

    assert_eq!(client.receive().await, message_create(2, &sent));
    assert_eq!(client.receive().await, message_create(3, &next));
}

#[sqlx::test(migrations = false)]
async fn a_message_sent_while_ready_is_prepared_arrives_after_it(db: PgPool) {
    let murmur = Setup::new(db.clone()).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let mut client = GatewayClient::connect(&murmur).await;
    client.receive().await;
    // The gateway reads this table to prepare READY. Sending a message does not need it.
    let mut transaction = db.begin().await.unwrap();
    sqlx::query("LOCK TABLE sessions IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *transaction)
        .await
        .unwrap();

    client.identify(&ada).await;
    wait_for_blocked_query(&db).await;
    let message = send_ok(&murmur, &ada, server.channels[0].id, "Too early?").await;
    transaction.rollback().await.unwrap();

    client.expect_ready().await;
    assert_eq!(client.receive().await, message_create(2, &message));
}

#[sqlx::test(migrations = false)]
async fn a_message_is_announced_even_if_its_sender_hangs_up(db: PgPool) {
    let murmur = Setup::new(db.clone()).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let mut client = GatewayClient::identified(&murmur.gateway, &ada).await;
    let mut transaction = db.begin().await.unwrap();
    sqlx::query("LOCK TABLE messages IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *transaction)
        .await
        .unwrap();

    tokio::select! {
        _ = send_ok(&murmur, &ada, server.channels[0].id, "Bye!") => panic!("it cannot be saved yet"),
        () = wait_for_blocked_query(&db) => {}
    }
    // The request is dropped now. Give the API time to notice.
    tokio::time::sleep(Duration::from_millis(200)).await;
    transaction.rollback().await.unwrap();

    let event = client.receive().await;
    assert_eq!(event.seq, Some(2));
    let GatewayOp::MessageCreate(message) = event.op else {
        panic!("expected MESSAGE_CREATE, got {event:?}");
    };
    assert_eq!(message.content.expose(), "Bye!");
}

#[sqlx::test(migrations = false)]
async fn stopping_the_api_waits_for_a_message_whose_sender_hung_up(db: PgPool) {
    let murmur = Setup::new(db.clone()).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let mut transaction = db.begin().await.unwrap();
    sqlx::query("LOCK TABLE messages IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *transaction)
        .await
        .unwrap();
    tokio::select! {
        _ = send_ok(&murmur, &ada, server.channels[0].id, "Bye!") => panic!("it cannot be saved yet"),
        () = wait_for_blocked_query(&db) => {}
    }

    let mut stopping = pin!(murmur.stop_api());
    let waited = timeout(Duration::from_millis(500), &mut stopping).await;
    assert!(
        waited.is_err(),
        "the API stopped without saving the message"
    );
    transaction.rollback().await.unwrap();
    stopping.await;

    let saved: i64 = sqlx::query_scalar("SELECT count(*) FROM messages")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(saved, 1);
}

/// Returns how many subscribers Redis has for each topic that matches this pattern.
async fn subscriber_counts(redis: &redis::Client, pattern: &str) -> Vec<u64> {
    let mut connection = redis
        .get_multiplexed_async_connection()
        .await
        .expect("Redis should answer");
    let topics: Vec<String> = redis::cmd("PUBSUB")
        .arg("CHANNELS")
        .arg(pattern)
        .query_async(&mut connection)
        .await
        .expect("Redis should answer");
    let mut counts = Vec::new();
    for topic in topics {
        let (_, count): (String, u64) = redis::cmd("PUBSUB")
            .arg("NUMSUB")
            .arg(topic)
            .query_async(&mut connection)
            .await
            .expect("Redis should answer");
        counts.push(count);
    }
    counts
}

#[sqlx::test(migrations = false)]
async fn a_gateway_subscribes_once_however_many_clients_need_a_channel(db: PgPool) {
    let setup = Setup::new(db);
    let key_prefix = setup.gateway.redis.key_prefix.clone();
    // Each connection also follows its user's own topic, so count only the channels.
    let channels = format!("{key_prefix}events:channel:*");
    let everything = format!("{key_prefix}*");
    let redis = redis::Client::open(env::var("REDIS_URL").unwrap()).unwrap();
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let channel_id = shared_server(&murmur, &ada, &grace).await.channels[0].id;
    assert!(subscriber_counts(&redis, &everything).await.is_empty());

    let first = GatewayClient::identified(&murmur.gateway, &ada).await;
    let mut second = GatewayClient::identified(&murmur.gateway, &grace).await;
    assert_eq!(subscriber_counts(&redis, &channels).await, [1]);

    // The one who stays still gets messages.
    drop(first);
    let message = send_ok(&murmur, &ada, channel_id, "Still there?").await;
    assert_eq!(second.receive().await, message_create(2, &message));
    assert_eq!(subscriber_counts(&redis, &channels).await, [1]);

    drop(second);
    wait_until("unsubscribing", async || {
        subscriber_counts(&redis, &everything).await.is_empty()
    })
    .await;

    // Subscribing again works.
    let mut third = GatewayClient::identified(&murmur.gateway, &grace).await;
    let message = send_ok(&murmur, &ada, channel_id, "Welcome back").await;
    assert_eq!(third.receive().await, message_create(2, &message));
}

#[sqlx::test(migrations = false)]
async fn a_client_gets_no_ready_when_the_gateway_cannot_subscribe(db: PgPool) {
    // Nothing listens on this port any more.
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = closed.local_addr().unwrap();
    drop(closed);
    let mut setup = Setup::new(db);
    setup.gateway.redis.url = format!("redis://{addr}").into();
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let mut client = GatewayClient::connect(&murmur).await;
    client.receive().await;

    client.identify(&ada).await;

    // The standard code for an internal error.
    client.assert_closed(1011u16).await;
}
