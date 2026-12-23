//! Alone in its file, because it captures the logs of the whole process.

use std::time::Duration;

use murmur_tests::{Setup, ada, create_server_ok, logs, register_ok, send_ok};
use sqlx::PgPool;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};

/// Refuses every command and quotes it, as Redis does for a command it does not know.
async fn refuse_commands(mut client: TcpStream) {
    let mut buffer = [0; 4096];
    while let Ok(length @ 1..) = client.read(&mut buffer).await {
        let received = String::from_utf8_lossy(&buffer[..length]).into_owned();
        let quoted = received.replace("\r\n", " ");
        // Every command starts with a `*`.
        let commands = received.matches('*').count();
        let answer = format!("-ERR unknown command, with args beginning with: {quoted}\r\n");
        if client
            .write_all(answer.repeat(commands).as_bytes())
            .await
            .is_err()
        {
            return;
        }
    }
}

#[sqlx::test(migrations = false)]
async fn a_message_is_sent_when_publishing_fails_and_the_log_does_not_hold_it(db: PgPool) {
    logs::capture("info");
    // Nothing listens on the first port. The second accepts connections but never answers.
    // The third refuses every command.
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let closed_addr = closed.local_addr().unwrap();
    drop(closed);
    let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let refusing = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let refusing_addr = refusing.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((client, _)) = refusing.accept().await {
            tokio::spawn(refuse_commands(client));
        }
    });

    let murmur = Setup::new(db.clone()).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    for (redis, reason) in [
        (closed_addr, ""),
        (silent.local_addr().unwrap(), "too long"),
        (refusing_addr, r#""reason":"ERR""#),
    ] {
        let mut setup = Setup::new(db.clone());
        setup.api.redis.url = format!("redis://:hunter2@{redis}").into();
        let murmur = setup.start().await;
        logs::take();

        let secret = "the vault code is 4815162342";
        timeout(
            Duration::from_secs(5),
            send_ok(&murmur, &ada, server.channels[0].id, secret),
        )
        .await
        .expect("sending should not wait for Redis");

        let logs = logs::take();
        assert!(
            logs.lines().any(|line| line.contains(r#""level":"ERROR""#)
                && line.contains("cannot publish")
                && line.contains(reason)),
            "{logs}"
        );
        assert!(!logs.contains("vault code"), "the log holds message text");
        assert!(!logs.contains("hunter2"), "the log holds the password");
    }
}
