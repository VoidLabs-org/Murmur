use std::process::Command;

#[test]
fn refuses_to_start_without_the_signing_secret() {
    let output = Command::new(env!("CARGO_BIN_EXE_murmur-gateway"))
        .env("GATEWAY_ADDR", "127.0.0.1:0")
        .env_remove("JWT_SECRET")
        .output()
        .unwrap();

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("JWT_SECRET must be set"), "{stderr}");
}
