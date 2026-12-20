//! Alone in its file, because it captures the logs of the whole process.

use std::time::Duration;

use murmur_tests::{Setup, ada, grace, login_ok, logs, refresh_ok, register_ok};
use sqlx::PgPool;
use tokio::{net::TcpListener, time::timeout};

#[sqlx::test(migrations = false)]
async fn accounts_work_without_redis_and_each_failure_is_logged(db: PgPool) {
    logs::capture("info");
    // Nothing listens on the first port. The second accepts connections but never answers.
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let closed_addr = closed.local_addr().unwrap();
    drop(closed);
    let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let silent_addr = silent.local_addr().unwrap();

    for (redis, user) in [(closed_addr, ada()), (silent_addr, grace())] {
        let mut setup = Setup::new(db.clone());
        setup.api.redis.url = format!("redis://:hunter2@{redis}").into();
        // Without a count, even this allows everything.
        setup.api.register_limit_per_ip.requests = 0;
        let murmur = setup.start().await;
        logs::take();

        let patience = Duration::from_secs(5);
        let session = timeout(patience, register_ok(&murmur, &user))
            .await
            .expect("registering should not wait for Redis");
        assert_error_logged("register_ip");

        timeout(
            patience,
            login_ok(&murmur, &user.email, user.password.expose()),
        )
        .await
        .expect("logging in should not wait for Redis");
        assert_error_logged("login_ip");

        timeout(patience, refresh_ok(&murmur, &session.refresh_token))
            .await
            .expect("refreshing should not wait for Redis");
        assert_error_logged("refresh_ip");
    }
}

fn assert_error_logged(limit: &str) {
    let logs = logs::take();
    assert!(
        logs.lines()
            .any(|line| line.contains(r#""level":"ERROR""#) && line.contains(limit)),
        "{logs}"
    );
    assert!(!logs.contains("hunter2"), "{logs}");
}
