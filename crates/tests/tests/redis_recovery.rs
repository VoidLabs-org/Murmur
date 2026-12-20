//! Limits must come back by themselves after a fault in Redis.

use std::{
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use murmur_protocol::ErrorCode;
use murmur_tests::{Murmur, Setup, assert_error, assert_refresh_refused, refresh};
use reqwest::StatusCode;
use sqlx::PgPool;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional},
    net::{TcpListener, TcpStream},
    sync::watch,
};

/// Stands between the API and the real Redis, to break their connection in different ways.
struct Proxy {
    addr: SocketAddr,
    rejecting: Arc<AtomicBool>,
    silence: watch::Sender<()>,
}

impl Proxy {
    async fn start(rejecting: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a free port should exist");
        let addr = listener.local_addr().expect("the listener has an address");
        let rejecting = Arc::new(AtomicBool::new(rejecting));
        let (silence, silenced) = watch::channel(());
        let reject = rejecting.clone();
        tokio::spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                if reject.load(Ordering::SeqCst) {
                    tokio::spawn(answer_with_errors(client));
                } else {
                    let mut silenced = silenced.clone();
                    silenced.mark_unchanged();
                    tokio::spawn(forward(client, silenced));
                }
            }
        });
        Self {
            addr,
            rejecting,
            silence,
        }
    }

    /// Makes new connections reach Redis.
    fn stop_rejecting(&self) {
        self.rejecting.store(false, Ordering::SeqCst);
    }

    /// Stops every open connection from carrying anything, without closing it. New ones work.
    fn silence_open_connections(&self) {
        self.silence.send_replace(());
    }
}

async fn answer_with_errors(mut client: TcpStream) {
    let mut buffer = [0; 4096];
    while let Ok(length @ 1..) = client.read(&mut buffer).await {
        // Every command starts with a `*`.
        let commands = buffer[..length].iter().filter(|b| **b == b'*').count();
        let errors = "-ERR max number of clients reached\r\n".repeat(commands);
        if client.write_all(errors.as_bytes()).await.is_err() {
            return;
        }
    }
}

async fn forward(mut client: TcpStream, mut silenced: watch::Receiver<()>) {
    let url = std::env::var("REDIS_URL").unwrap_or_default();
    let addr = url.trim_start_matches("redis://").trim_end_matches('/');
    let mut redis = TcpStream::connect(addr)
        .await
        .expect("Redis should be running");
    tokio::select! {
        _ = copy_bidirectional(&mut client, &mut redis) => {}
        // Keeps both sockets open.
        _ = silenced.changed() => std::future::pending().await,
    }
}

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
