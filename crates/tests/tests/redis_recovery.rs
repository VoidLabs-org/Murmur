//! Limits and live events must come back by themselves after a fault in Redis.

use std::time::Duration;

use murmur_protocol::{ErrorCode, GatewayOp};
use murmur_tests::{
    GatewayClient, Murmur, Setup, ada, assert_error, assert_refresh_refused, create_server_ok,
    redis_proxy::Proxy, refresh, register_ok, send_ok,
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
