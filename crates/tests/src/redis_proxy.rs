//! Breaks the connection to Redis in different ways.

use std::{
    net::SocketAddr,
    pin::pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional},
    net::{TcpListener, TcpStream},
    sync::watch,
};

/// Stands between a service and the real Redis, to break their connection in different ways.
pub struct Proxy {
    pub addr: SocketAddr,
    rejecting: Arc<AtomicBool>,
    silence: watch::Sender<()>,
    paused: watch::Sender<bool>,
    down: watch::Sender<bool>,
}

impl Proxy {
    pub async fn start(rejecting: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a free port should exist");
        let addr = listener.local_addr().expect("the listener has an address");
        let rejecting = Arc::new(AtomicBool::new(rejecting));
        let (silence, silenced) = watch::channel(());
        let (paused, pause) = watch::channel(false);
        let (down, is_down) = watch::channel(false);
        let reject = rejecting.clone();
        tokio::spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                if *is_down.borrow() {
                    drop(client);
                } else if reject.load(Ordering::SeqCst) {
                    tokio::spawn(answer_with_errors(client));
                } else {
                    let mut silenced = silenced.clone();
                    silenced.mark_unchanged();
                    let mut is_down = is_down.clone();
                    let forwarding = forward(client, silenced, pause.clone());
                    tokio::spawn(async move {
                        tokio::select! {
                            () = forwarding => {}
                            () = until(&mut is_down, true) => {}
                        }
                    });
                }
            }
        });
        Self {
            addr,
            rejecting,
            silence,
            paused,
            down,
        }
    }

    /// Closes every open connection and every new one, as if Redis had stopped, until `down` is
    /// false again.
    pub fn set_down(&self, down: bool) {
        self.down.send_replace(down);
    }

    /// Holds everything back until `paused` is false again. Nothing is lost.
    pub fn set_paused(&self, paused: bool) {
        self.paused.send_replace(paused);
    }

    /// Makes new connections reach Redis.
    pub fn stop_rejecting(&self) {
        self.rejecting.store(false, Ordering::SeqCst);
    }

    /// Stops every open connection from carrying anything, without closing it. New ones work.
    pub fn silence_open_connections(&self) {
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

async fn forward(
    mut client: TcpStream,
    mut silenced: watch::Receiver<()>,
    mut pause: watch::Receiver<bool>,
) {
    let url = std::env::var("REDIS_URL").unwrap_or_default();
    let addr = url.trim_start_matches("redis://").trim_end_matches('/');
    let mut redis = TcpStream::connect(addr)
        .await
        .expect("Redis should be running");
    let mut carry = pin!(copy_bidirectional(&mut client, &mut redis));
    loop {
        tokio::select! {
            _ = &mut carry => return,
            // Keeps both sockets open.
            _ = silenced.changed() => std::future::pending().await,
            () = until(&mut pause, true) => until(&mut pause, false).await,
        }
    }
}

async fn until(state: &mut watch::Receiver<bool>, value: bool) {
    let _ = state.wait_for(|state| *state == value).await;
}
