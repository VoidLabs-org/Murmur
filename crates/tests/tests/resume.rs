//! A client whose connection drops gets everything it missed, or is told to start again.

use std::time::{Duration, Instant};

use murmur_protocol::{AuthResponse, ClientOp, CloseCode, GatewayFrame, GatewayOp, Message};
use murmur_tests::{
    GatewayClient, Murmur, Setup, ada, create_server_ok, delete_ok, edit_ok, grace, history,
    login_ok, logout, redis_proxy::Proxy, refresh_ok, register_ok, send_ok, shared_server,
};
use reqwest::StatusCode;
use sqlx::PgPool;
use uuid::Uuid;

fn message_create(seq: u64, message: &Message) -> GatewayFrame {
    GatewayFrame {
        seq: Some(seq),
        op: GatewayOp::MessageCreate(message.clone()),
    }
}

/// Connects to the gateway at this address and reads the `HELLO`.
async fn connect(gateway: &str) -> GatewayClient {
    let mut client = GatewayClient::connect_to(gateway).await;
    let hello = client.receive().await;
    assert!(matches!(hello.op, GatewayOp::Hello { .. }), "{hello:?}");
    client
}

/// Identifies on a new connection, and also returns the ID of its gateway session.
async fn start(murmur: &Murmur, auth: &AuthResponse) -> (GatewayClient, Uuid) {
    let mut client = connect(&murmur.gateway).await;
    let id = identify(&mut client, auth).await;
    (client, id)
}

/// Identifies, and returns the ID of the new gateway session.
async fn identify(client: &mut GatewayClient, auth: &AuthResponse) -> Uuid {
    client.identify(auth).await;
    let ready = client.receive().await;
    assert_eq!(ready.seq, Some(1));
    match ready.op {
        GatewayOp::Ready {
            gateway_session_id, ..
        } => gateway_session_id,
        other => panic!("expected READY, got {other:?}"),
    }
}

/// Connects to the gateway at this address and asks to resume.
async fn resume_on(gateway: &str, auth: &AuthResponse, id: Uuid, last_seq: u64) -> GatewayClient {
    let mut client = connect(gateway).await;
    let resume = ClientOp::Resume {
        token: auth.access_token.clone(),
        gateway_session_id: id,
        last_seq,
    };
    client.send(resume).await;
    client
}

async fn resume(murmur: &Murmur, auth: &AuthResponse, id: Uuid, last_seq: u64) -> GatewayClient {
    resume_on(&murmur.gateway, auth, id, last_seq).await
}

/// The exit check of the Real-time chat milestone.
#[sqlx::test(migrations = false)]
async fn a_cut_client_gets_every_message_once_and_in_order(db: PgPool) {
    const MESSAGES: usize = 60;
    let mut setup = Setup::new(db);
    setup.api.message_limit_per_user.requests = 10_000;
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let channel_id = shared_server(&murmur, &ada, &grace).await.channels[0].id;
    let (mut uncut, _) = start(&murmur, &ada).await;
    let (mut client, id) = start(&murmur, &grace).await;

    let chat = async {
        let mut sent = Vec::new();
        for number in 0..MESSAGES {
            let author = if number % 2 == 0 { &ada } else { &grace };
            sent.push(send_ok(&murmur, author, channel_id, &format!("Message {number}")).await);
        }
        sent
    };
    let read = async {
        let mut received = Vec::new();
        while received.len() < MESSAGES {
            received.push(client.receive().await);
            // Cut it several times, at once and after a while.
            if received.len() % 10 == 0 {
                let last_seq = received.last().unwrap().seq.unwrap();
                drop(client);
                if received.len() % 20 == 0 {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                client = resume(&murmur, &grace, id, last_seq).await;
            }
        }
        (received, client)
    };
    let (sent, (received, mut client)) = tokio::join!(chat, read);

    let expected: Vec<_> = (2..)
        .zip(&sent)
        .map(|(seq, message)| message_create(seq, message))
        .collect();
    assert_eq!(received, expected);
    for message in &expected {
        assert_eq!(uncut.receive().await, *message);
    }
    // Nothing is repeated afterwards, and the connection carries on.
    let last = send_ok(&murmur, &ada, channel_id, "Done").await;
    assert_eq!(
        client.receive().await,
        message_create(MESSAGES as u64 + 2, &last)
    );
}

/// Checks that the client has to identify again, and that it can on the same connection.
async fn assert_must_start_again(client: &mut GatewayClient, auth: &AuthResponse) {
    assert_eq!(client.receive().await.op, GatewayOp::InvalidSession {});
    identify(client, auth).await;
}

#[sqlx::test(migrations = false)]
async fn after_a_failed_resume_a_refetch_gives_every_message_edit_and_delete(db: PgPool) {
    let mut setup = Setup::new(db);
    setup.gateway.resume_events = 3;
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let channel_id = shared_server(&murmur, &ada, &grace).await.channels[0].id;
    let kept = send_ok(&murmur, &ada, channel_id, "Kept").await;
    let edited = send_ok(&murmur, &ada, channel_id, "Befor").await;
    let deleted = send_ok(&murmur, &ada, channel_id, "Oops").await;
    let (client, id) = start(&murmur, &grace).await;
    // Shows when each event has reached the gateway.
    let (mut witness, _) = start(&murmur, &grace).await;

    drop(client);
    let edited = edit_ok(&murmur, &ada, &edited, "Before").await;
    delete_ok(&murmur, &ada, &deleted).await;
    let first = send_ok(&murmur, &ada, channel_id, "Are you there?").await;
    let second = send_ok(&murmur, &ada, channel_id, "Hello?").await;
    // One more than the limit.
    for _ in 0..4 {
        witness.receive().await;
    }

    let mut client = resume(&murmur, &grace, id, 1).await;
    assert_must_start_again(&mut client, &grace).await;
    assert_eq!(
        history(&murmur, &grace, channel_id, "").await,
        [second, first, edited, kept]
    );
    let live = send_ok(&murmur, &ada, channel_id, "There you are").await;
    assert_eq!(client.receive().await, message_create(2, &live));
}

#[sqlx::test(migrations = false)]
async fn a_client_can_miss_events_up_to_the_limit(db: PgPool) {
    let mut setup = Setup::new(db);
    setup.gateway.resume_events = 3;
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let channel_id = server.channels[0].id;
    let (client, id) = start(&murmur, &ada).await;
    // Shows when each event has reached the gateway.
    let (mut witness, _) = start(&murmur, &ada).await;

    drop(client);
    let mut missed = Vec::new();
    for text in ["One", "Two", "Three"] {
        missed.push(send_ok(&murmur, &ada, channel_id, text).await);
        witness.receive().await;
    }

    let mut client = resume(&murmur, &ada, id, 1).await;
    for (seq, message) in (2..).zip(&missed) {
        assert_eq!(client.receive().await, message_create(seq, message));
    }
}

#[sqlx::test(migrations = false)]
async fn a_gateway_session_is_forgotten_after_the_resume_window(db: PgPool) {
    let mut setup = Setup::new(db);
    setup.gateway.resume_window = Duration::from_millis(300);
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let (client, id) = start(&murmur, &ada).await;

    // The window counts from the drop, so an open connection does not use it up.
    tokio::time::sleep(Duration::from_millis(600)).await;
    drop(client);
    let mut client = resume(&murmur, &ada, id, 1).await;
    acknowledge(&mut client, 1).await;

    drop(client);
    tokio::time::sleep(Duration::from_millis(600)).await;
    let mut client = resume(&murmur, &ada, id, 1).await;
    assert_must_start_again(&mut client, &ada).await;
}

/// Sends a heartbeat, and checks that the next frame acknowledges it.
async fn acknowledge(client: &mut GatewayClient, last_seq: u64) {
    client.send(ClientOp::Heartbeat { last_seq }).await;
    assert_eq!(client.receive().await.op, GatewayOp::HeartbeatAck {});
}

#[sqlx::test(migrations = false)]
async fn events_confirmed_in_a_heartbeat_are_dropped(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let channel_id = server.channels[0].id;
    let (mut client, id) = start(&murmur, &ada).await;
    send_ok(&murmur, &ada, channel_id, "One").await;
    let second = send_ok(&murmur, &ada, channel_id, "Two").await;
    client.receive().await;
    client.receive().await;

    // Only the first message is confirmed, so the second is still there.
    acknowledge(&mut client, 2).await;
    drop(client);
    let mut client = resume(&murmur, &ada, id, 2).await;
    assert_eq!(client.receive().await, message_create(3, &second));

    drop(client);
    let mut client = resume(&murmur, &ada, id, 1).await;
    assert_must_start_again(&mut client, &ada).await;
}

#[sqlx::test(migrations = false)]
async fn a_client_cannot_resume_after_an_event_it_never_got(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;

    for last_seq in [0, 2, u64::MAX] {
        let (client, id) = start(&murmur, &ada).await;
        drop(client);
        let mut client = resume(&murmur, &ada, id, last_seq).await;
        assert_must_start_again(&mut client, &ada).await;
    }
}

#[sqlx::test(migrations = false)]
async fn a_new_connection_takes_over_from_one_that_still_looks_open(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let channel_id = server.channels[0].id;
    let (mut old, id) = start(&murmur, &ada).await;
    let first = send_ok(&murmur, &ada, channel_id, "One").await;
    assert_eq!(old.receive().await, message_create(2, &first));

    // The client says that it never got the message.
    let mut new = resume(&murmur, &ada, id, 1).await;

    assert_eq!(new.receive().await, message_create(2, &first));
    // The standard code for a normal end.
    old.assert_closed(1000u16).await;
    let second = send_ok(&murmur, &ada, channel_id, "Two").await;
    assert_eq!(new.receive().await, message_create(3, &second));
}

#[sqlx::test(migrations = false)]
async fn only_the_session_that_started_a_gateway_session_can_resume_it(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let other_login = login_ok(&murmur, "ada@example.com", "correct horse battery").await;
    let grace = register_ok(&murmur, &grace()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let (mut starter, id) = start(&murmur, &ada).await;

    for stranger in [&other_login, &grace] {
        let mut client = resume(&murmur, stranger, id, 1).await;
        assert_must_start_again(&mut client, stranger).await;
    }

    // Trying does not end the open connection.
    let message = send_ok(&murmur, &ada, server.channels[0].id, "Still here").await;
    assert_eq!(starter.receive().await, message_create(2, &message));
}

#[sqlx::test(migrations = false)]
async fn resuming_needs_a_valid_token_and_session(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let (_open, id) = start(&murmur, &ada).await;

    let mut forged = ada.clone();
    forged.access_token = "nonsense".into();
    let mut client = resume(&murmur, &forged, id, 1).await;
    client.assert_closed(CloseCode::BadToken).await;

    let response = logout(&murmur, &ada.access_token).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let mut client = resume(&murmur, &ada, id, 1).await;
    client.assert_closed(CloseCode::BadToken).await;
}

#[sqlx::test(migrations = false)]
async fn a_client_can_resume_with_a_newer_token_of_the_same_session(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let mut ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let (client, id) = start(&murmur, &ada).await;
    drop(client);
    let message = send_ok(&murmur, &ada, server.channels[0].id, "Missed").await;

    ada.access_token = refresh_ok(&murmur, &ada.refresh_token).await.access_token;
    let mut client = resume(&murmur, &ada, id, 1).await;

    assert_eq!(client.receive().await, message_create(2, &message));
}

#[sqlx::test(migrations = false)]
async fn a_client_cannot_resume_on_another_gateway(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let other_gateway = murmur.start_second_gateway().await;
    let ada = register_ok(&murmur, &ada()).await;
    let (client, id) = start(&murmur, &ada).await;
    drop(client);

    let mut client = resume_on(&other_gateway.addr, &ada, id, 1).await;

    assert_must_start_again(&mut client, &ada).await;
}

#[sqlx::test(migrations = false)]
async fn a_client_that_misses_joining_a_server_also_gets_its_messages(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let (client, id) = start(&murmur, &grace).await;
    // Shows when the gateway follows the new server for this user.
    let (mut witness, _) = start(&murmur, &grace).await;

    drop(client);
    let server = shared_server(&murmur, &ada, &grace).await;
    witness.receive().await;
    // The dropped one follows it at the same time, but in a task of its own.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let message = send_ok(&murmur, &ada, server.channels[0].id, "Welcome").await;

    let mut client = resume(&murmur, &grace, id, 1).await;
    let created = GatewayFrame {
        seq: Some(2),
        op: GatewayOp::ServerCreate(server),
    };
    assert_eq!(client.receive().await, created);
    assert_eq!(client.receive().await, message_create(3, &message));
}

#[sqlx::test(migrations = false)]
async fn a_client_that_stopped_sending_heartbeats_can_resume(db: PgPool) {
    let mut setup = Setup::new(db);
    setup.gateway.heartbeat_timeout = Duration::from_millis(300);
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let (mut client, id) = start(&murmur, &ada).await;
    client.assert_closed(CloseCode::HeartbeatTimeout).await;
    let message = send_ok(&murmur, &ada, server.channels[0].id, "Missed").await;

    let mut client = resume(&murmur, &ada, id, 1).await;

    assert_eq!(client.receive().await, message_create(2, &message));
}

#[sqlx::test(migrations = false)]
async fn a_client_cannot_resume_once_the_gateway_lost_redis(db: PgPool) {
    let proxy = Proxy::start(false).await;
    let mut setup = Setup::new(db);
    setup.gateway.redis.url = format!("redis://{}", proxy.addr).into();
    setup.gateway.redis_check_interval = Duration::from_millis(100);
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let (dropped, dropped_id) = start(&murmur, &ada).await;
    let (mut open, open_id) = start(&murmur, &ada).await;
    drop(dropped);

    proxy.silence_open_connections();
    // The standard code for an internal error.
    open.assert_closed(1011u16).await;

    for id in [dropped_id, open_id] {
        let mut client = resume(&murmur, &ada, id, 1).await;
        assert_must_start_again(&mut client, &ada).await;
    }
}

#[sqlx::test(migrations = false)]
async fn only_the_latest_dropped_gateway_sessions_of_a_user_are_kept(db: PgPool) {
    let mut setup = Setup::new(db);
    setup.gateway.kept_sessions_per_user = 2;
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let (mut open, _) = start(&murmur, &ada).await;
    let (other_user, other_id) = start(&murmur, &grace).await;
    drop(other_user);

    let mut ids = Vec::new();
    for _ in 0..3 {
        let (client, id) = start(&murmur, &ada).await;
        drop(client);
        ids.push(id);
        // Lets the gateway notice the drops in this order.
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    let mut first = resume(&murmur, &ada, ids[0], 1).await;
    assert_must_start_again(&mut first, &ada).await;
    for id in &ids[1..] {
        let mut client = resume(&murmur, &ada, *id, 1).await;
        acknowledge(&mut client, 1).await;
    }
    // Neither open connections nor other users are affected.
    acknowledge(&mut open, 1).await;
    let mut other_user = resume(&murmur, &grace, other_id, 1).await;
    acknowledge(&mut other_user, 1).await;
}

#[sqlx::test(migrations = false)]
async fn a_slow_replay_does_not_hold_up_heartbeats(db: PgPool) {
    const MESSAGES: u64 = 250;
    let mut setup = Setup::new(db);
    setup.api.message_limit_per_user.requests = 10_000;
    setup.gateway.heartbeat_timeout = Duration::from_secs(1);
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let (client, id) = start(&murmur, &ada).await;
    drop(client);
    // Several MB, more than the sockets hold.
    let long = "🦀".repeat(4000);
    for _ in 0..MESSAGES {
        send_ok(&murmur, &ada, server.channels[0].id, &long).await;
    }

    let mut client = GatewayClient::connect_with_small_buffer(&murmur.gateway).await;
    client.receive().await;
    let request = ClientOp::Resume {
        token: ada.access_token.clone(),
        gateway_session_id: id,
        last_seq: 1,
    };
    client.send(request).await;
    let started = Instant::now();
    let mut last_heartbeat = started;
    let mut last_seq = 1;
    let mut acknowledged = 0;
    while last_seq <= MESSAGES {
        tokio::time::sleep(Duration::from_millis(10)).await;
        if last_heartbeat.elapsed() >= Duration::from_millis(300) {
            // Confirming more than was sent must not skip anything.
            client
                .send(ClientOp::Heartbeat { last_seq: u64::MAX })
                .await;
            last_heartbeat = Instant::now();
        }
        let frame = client.receive().await;
        match frame.seq {
            Some(seq) => {
                assert_eq!(seq, last_seq + 1);
                last_seq = seq;
            }
            None => {
                assert_eq!(frame.op, GatewayOp::HeartbeatAck {});
                acknowledged += 1;
            }
        }
    }

    assert!(started.elapsed() > Duration::from_secs(2), "too fast");
    assert!(acknowledged > 0, "no heartbeat was answered in time");
}

#[sqlx::test(migrations = false)]
async fn missed_events_of_a_channel_the_user_can_no_longer_read_are_left_out(db: PgPool) {
    let murmur = Setup::new(db.clone()).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let shared = shared_server(&murmur, &ada, &grace).await;
    let own = create_server_ok(&murmur, &grace.access_token, "Compilers").await;
    let (client, id) = start(&murmur, &grace).await;
    drop(client);
    send_ok(&murmur, &ada, shared.channels[0].id, "Members only").await;
    let visible = send_ok(&murmur, &grace, own.channels[0].id, "Mine").await;
    // No route removes a member yet.
    sqlx::query("DELETE FROM members WHERE server_id = $1 AND user_id = $2")
        .bind(shared.server.id)
        .bind(grace.user.id)
        .execute(&db)
        .await
        .unwrap();

    let mut client = resume(&murmur, &grace, id, 1).await;

    assert_eq!(client.receive().await, message_create(3, &visible));
    send_ok(&murmur, &ada, shared.channels[0].id, "Still members only").await;
    let next = send_ok(&murmur, &grace, own.channels[0].id, "Also mine").await;
    assert_eq!(client.receive().await, message_create(4, &next));
}
