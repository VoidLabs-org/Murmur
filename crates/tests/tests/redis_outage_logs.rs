//! Alone in its file, because it captures the logs of the whole process.

use std::time::Duration;

use murmur_protocol::AuthResponse;
use murmur_tests::{
    GatewayClient, Murmur, Setup, ada, create_server_ok, logs, redis_proxy::Proxy, register_ok,
    send_ok,
};
use sqlx::PgPool;
use tokio::time::sleep;
use uuid::Uuid;

const CLIENTS: usize = 5;

/// Takes Redis away from several clients that are connected or were a moment ago, several that try
/// to connect, and several messages. Returns the errors and warnings that were logged.
async fn problems_of_an_outage(
    murmur: &Murmur,
    proxy: &Proxy,
    auth: &AuthResponse,
    channel_id: Uuid,
    set_outage: impl Fn(&Proxy, bool),
) -> Vec<String> {
    let mut clients = Vec::new();
    for _ in 0..CLIENTS {
        clients.push(GatewayClient::identified(&murmur.gateway, auth).await);
        drop(GatewayClient::identified(&murmur.gateway, auth).await);
    }
    // Opens the API's connection to Redis too.
    send_ok(murmur, auth, channel_id, "Before").await;
    for client in &mut clients {
        client.receive().await;
    }
    logs::take();

    set_outage(proxy, true);
    for client in &mut clients {
        client.assert_closed(1011u16).await;
    }
    // One after another at first, then more while the gateway may still wait for Redis.
    for index in 0..CLIENTS {
        let mut client = GatewayClient::connect(murmur).await;
        client.receive().await;
        client.identify(auth).await;
        if index < 2 {
            client.assert_closed(1011u16).await;
        } else {
            clients.push(client);
            sleep(Duration::from_millis(100)).await;
        }
    }
    for client in &mut clients[CLIENTS..] {
        client.assert_closed(1011u16).await;
    }
    for _ in 0..CLIENTS {
        send_ok(murmur, auth, channel_id, "During").await;
    }
    set_outage(proxy, false);

    // Both services notice that Redis is back.
    let mut client = GatewayClient::identified(&murmur.gateway, auth).await;
    send_ok(murmur, auth, channel_id, "After").await;
    client.receive().await;

    logs::take()
        .lines()
        .filter(|line| line.contains(r#""level":"ERROR""#) || line.contains(r#""level":"WARN""#))
        .map(str::to_owned)
        .collect()
}

#[sqlx::test(migrations = false)]
async fn each_part_logs_an_outage_once(db: PgPool) {
    logs::capture("info");
    let proxy = Proxy::start(false).await;
    let mut setup = Setup::new(db);
    setup.api.redis.url = format!("redis://{}", proxy.addr).into();
    setup.gateway.redis.url = setup.api.redis.url.clone();
    setup.api.message_limit_per_user.requests = 100;
    setup.gateway.redis_check_interval = Duration::from_millis(100);
    let murmur = setup.start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let channel_id = server.channels[0].id;

    // A second outage is news again.
    for set_outage in [Proxy::set_down, Proxy::set_paused] {
        let problems = problems_of_an_outage(&murmur, &proxy, &ada, channel_id, set_outage).await;

        for problem in [
            "cannot count requests",
            "cannot publish",
            "lost the connection to Redis",
        ] {
            let lines = problems.iter().filter(|line| line.contains(problem));
            assert_eq!(lines.count(), 1, "{problem}: {problems:#?}");
        }
        assert_eq!(problems.len(), 3, "{problems:#?}");
    }
}
