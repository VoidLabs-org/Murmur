use murmur_protocol::{
    ClientFrame, ClientOp, EditMessageRequest, Invite, LoginRequest, OriginalMessage, User,
};
use uuid::Uuid;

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

#[test]
fn debug_output_hides_message_text_and_invite_codes() {
    let edit = EditMessageRequest {
        content: "meet me at noon".into(),
    };
    let original = OriginalMessage {
        author: User {
            id: Uuid::nil(),
            username: "ada".to_owned(),
            display_name: "Ada Lovelace".to_owned(),
        },
        content: "where shall we meet".into(),
        edited_at_ms: None,
    };
    let invite = Invite {
        code: "k3Jx9QmP2vLd".into(),
        expires_at_ms: None,
        max_uses: Some(10),
    };
    let logged = format!("{edit:?} {original:?} {invite:?}");
    assert!(logged.contains("Ada Lovelace"));
    assert!(!logged.contains("noon"));
    assert!(!logged.contains("where shall"));
    assert!(!logged.contains("k3Jx9QmP2vLd"));
}
