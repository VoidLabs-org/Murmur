//! Limits and live events must come back by themselves after a fault in Redis.

use std::time::Duration;

use murmur_protocol::{AuthResponse, ClientOp, ErrorCode, GatewayOp};
use murmur_tests::{
    GatewayClient, Murmur, Setup, ada, assert_error, assert_refresh_refused, create_server_ok,
    grace, history, redis_proxy::Proxy, refresh, register_ok, send_ok, shared_server,
};
use reqwest::StatusCode;
use sqlx::PgPool;

/// Starts the services behind the proxy, with a limit that refuses every refresh it can count.
async fn start(db: PgPool, proxy: &Proxy) -> Murmur {
    let mut setup = Setup::new(db);
    // Choosing a database makes the client send a command that can be refused while it connects.
    setup.api.redis.url = format!("redis://{}/1", proxy.addr).into();
    setup.api.refresh_limit_per_ip.requests = 0;
    setup.start().await
}

async fn assert_not_limited(murmur: &Murmur) {
    assert_refresh_refused(murmur, &"nonsense".into()).await;
}

async fn assert_limited(murmur: &Murmur) {
    let response = refresh(murmur, &"nonsense".into()).await;
    assert_error(
        response,
        StatusCode::TOO_MANY_REQUESTS,
        ErrorCode::RateLimited,
    )
    .await;
}

#[sqlx::test(migrations = false)]
async fn limits_return_after_redis_rejects_a_connection(db: PgPool) {
    let proxy = Proxy::start(true).await;
    let murmur = start(db, &proxy).await;
    assert_not_limited(&murmur).await;

    proxy.stop_rejecting();
    assert_limited(&murmur).await;
}

#[sqlx::test(migrations = false)]
async fn limits_return_after_an_open_connection_goes_silent(db: PgPool) {
    let proxy = Proxy::start(false).await;
    let murmur = start(db, &proxy).await;
    assert_limited(&murmur).await;

    proxy.silence_open_connections();
    assert_not_limited(&murmur).await;
    assert_limited(&murmur).await;
}

async fn assert_receives(client: &mut GatewayClient, text: &str) {
    let event = client.receive().await;
    let GatewayOp::MessageCreate(message) = event.op else {
        panic!("expected MESSAGE_CREATE, got {event:?}");
    };
    assert_eq!(message.content.expose(), text);
}

#[sqlx::test(migrations = false)]
async fn clients_are_disconnected_when_redis_goes_silent_and_can_come_back(db: PgPool) {
    let proxy = Proxy::start(false).await;
    let mut setup = Setup::new(db);
    setup.gateway.redis.url = format!("redis://{}", proxy.addr).into();
    setup.gateway.redis_check_interval = Duration::from_millis(100);
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let mut client = GatewayClient::identified(&murmur.gateway, &ada).await;

    proxy.silence_open_connections();
    // The standard code for an internal error.
    client.assert_closed(1011u16).await;

    let mut client = GatewayClient::identified(&murmur.gateway, &ada).await;
    send_ok(&murmur, &ada, server.channels[0].id, "Back again").await;
    assert_receives(&mut client, "Back again").await;
}

#[sqlx::test(migrations = false)]
async fn a_short_stall_of_redis_disconnects_nobody(db: PgPool) {
    let proxy = Proxy::start(false).await;
    let mut setup = Setup::new(db);
    setup.gateway.redis.url = format!("redis://{}", proxy.addr).into();
    setup.gateway.redis_check_interval = Duration::from_millis(100);
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let mut client = GatewayClient::identified(&murmur.gateway, &ada).await;

    proxy.set_paused(true);
    send_ok(&murmur, &ada, server.channels[0].id, "Held back").await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    proxy.set_paused(false);

    assert_receives(&mut client, "Held back").await;
}

/// Connects and identifies, and checks that the gateway answers with nothing but 1011.
async fn assert_no_ready(murmur: &Murmur, auth: &AuthResponse) {
    let mut client = GatewayClient::connect(murmur).await;
    client.receive().await;
    client.identify(auth).await;
    client.assert_closed(1011u16).await;
}

#[sqlx::test(migrations = false)]
async fn clients_recover_everything_after_redis_goes_away(db: PgPool) {
    let proxy = Proxy::start(false).await;
    let mut setup = Setup::new(db);
    setup.api.redis.url = format!("redis://{}", proxy.addr).into();
    setup.gateway.redis.url = setup.api.redis.url.clone();
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let channel_id = shared_server(&murmur, &ada, &grace).await.channels[0].id;
    let mut client = GatewayClient::connect(&murmur).await;
    client.receive().await;
    client.identify(&ada).await;
    let GatewayOp::Ready {
        gateway_session_id, ..
    } = client.receive().await.op
    else {
        panic!("expected READY");
    };
    let mut other = GatewayClient::identified(&murmur.gateway, &grace).await;
    let before = send_ok(&murmur, &ada, channel_id, "Before").await;
    assert_receives(&mut client, "Before").await;
    assert_receives(&mut other, "Before").await;

    proxy.set_down(true);
    client.assert_closed(1011u16).await;
    other.assert_closed(1011u16).await;
    assert_no_ready(&murmur, &ada).await;
    let during = send_ok(&murmur, &grace, channel_id, "During").await;
    proxy.set_down(false);

    let mut client = GatewayClient::connect(&murmur).await;
    client.receive().await;
    client
        .send(ClientOp::Resume {
            token: ada.access_token.clone(),
            gateway_session_id,
            last_seq: 2,
        })
        .await;
    let refusal = client.receive().await;
    assert_eq!(refusal.op, GatewayOp::InvalidSession {});
    client.identify(&ada).await;
    client.expect_ready().await;
    assert_eq!(
        history(&murmur, &ada, channel_id, "").await,
        [during, before]
    );
    send_ok(&murmur, &grace, channel_id, "After").await;
    assert_receives(&mut client, "After").await;
}

#[sqlx::test(migrations = false)]
async fn nobody_waits_long_for_ready_while_redis_hangs(db: PgPool) {
    let proxy = Proxy::start(false).await;
    proxy.set_paused(true);
    let mut setup = Setup::new(db);
    setup.gateway.redis.url = format!("redis://{}", proxy.addr).into();
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;

    // The second one arrives while the gateway already waits for Redis.
    let second = async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_no_ready(&murmur, &ada).await;
    };
    tokio::join!(assert_no_ready(&murmur, &ada), second);

    proxy.set_paused(false);
    GatewayClient::identified(&murmur.gateway, &ada).await;
}

#[sqlx::test(migrations = false)]
async fn a_second_device_gets_no_ready_while_redis_hangs(db: PgPool) {
    let proxy = Proxy::start(false).await;
    let mut setup = Setup::new(db);
    setup.gateway.redis.url = format!("redis://{}", proxy.addr).into();
    // The gateway does not notice the hang by itself during this test.
    setup.gateway.redis_check_interval = Duration::from_secs(60);
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let mut first = GatewayClient::identified(&murmur.gateway, &ada).await;

    proxy.silence_open_connections();
    // The gateway already follows everything this user can read.
    assert_no_ready(&murmur, &ada).await;
    first.assert_closed(1011u16).await;
}
