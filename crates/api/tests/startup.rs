use std::{net::TcpListener, process::Command};

#[test]
fn says_when_it_cannot_reach_postgres() {
    // Listening and then dropping the socket finds a port that nothing uses.
    let closed = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_murmur-api"))
        .env("API_ADDR", "127.0.0.1:0")
        .env(
            "DATABASE_URL",
            format!("postgres://murmur:hunter2@{closed}/murmur"),
        )
        .output()
        .unwrap();

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&format!("cannot connect to Postgres at {closed}")),
        "{stderr}"
    );
    assert!(!stderr.contains("hunter2"), "{stderr}");
}
