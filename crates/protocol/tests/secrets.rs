use murmur_protocol::{ClientFrame, ClientOp, LoginRequest};

#[test]
fn debug_output_hides_passwords_and_tokens() {
    let login = LoginRequest {
        email: "ada@example.com".to_owned(),
        password: "hunter2hunter2".into(),
    };
    let identify = ClientFrame {
        seq: None,
        op: ClientOp::Identify {
            token: "secret-token".into(),
        },
    };
    let logged = format!("{login:?} {identify:?}");
    assert!(logged.contains("ada@example.com"));
    assert!(!logged.contains("hunter2hunter2"));
    assert!(!logged.contains("secret-token"));
}
