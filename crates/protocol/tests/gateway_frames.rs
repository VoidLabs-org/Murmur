//! Pins the JSON of every gateway frame. A failure here means the wire format changed.

use std::fmt::Debug;

use murmur_protocol::{
    ActivePresence, Channel, ChannelType, ClientFrame, ClientOp, CloseCode, CurrentUser,
    GatewayFrame, GatewayOp, Member, Message, OriginalMessage, Presence, ReplyPreview, Server,
    ServerWithChannels, User,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use uuid::Uuid;

const USER_ID: &str = "01890a5d-ac96-774b-bcce-b302099a8057";
const SERVER_ID: &str = "01890a5d-ac96-774b-bcce-b302099a8058";
const CHANNEL_ID: &str = "01890a5d-ac96-774b-bcce-b302099a8059";
const GATEWAY_SESSION_ID: &str = "01890a5d-ac96-774b-bcce-b302099a805a";
const MESSAGE_ID: &str = "01890a5d-ac96-774b-bcce-b302099a805b";
const ORIGINAL_ID: &str = "01890a5d-ac96-774b-bcce-b302099a805c";
const NONCE: &str = "6f1f64b1-93a5-4c0e-8d5c-0d9c3c1f7a11";

fn id(text: &str) -> Uuid {
    text.parse().expect("a valid UUID")
}

/// Checks both directions, since one side writes each frame and the other reads it.
#[track_caller]
fn assert_json<T: Serialize + DeserializeOwned + PartialEq + Debug>(frame: &T, expected: Value) {
    assert_eq!(
        serde_json::to_value(frame).expect("the frame serialises"),
        expected
    );
    assert_eq!(
        &serde_json::from_value::<T>(expected).expect("the JSON parses"),
        frame
    );
}

#[test]
fn hello() {
    assert_json(
        &GatewayFrame {
            seq: None,
            op: GatewayOp::Hello {
                heartbeat_interval_ms: 30_000,
            },
        },
        json!({ "op": "HELLO", "seq": null, "d": { "heartbeat_interval_ms": 30000 } }),
    );
}

#[test]
fn identify() {
    assert_json(
        &ClientFrame {
            seq: None,
            op: ClientOp::Identify {
                token: "access".into(),
            },
        },
        json!({ "op": "IDENTIFY", "seq": null, "d": { "token": "access" } }),
    );
}

#[test]
fn resume() {
    assert_json(
        &ClientFrame {
            seq: None,
            op: ClientOp::Resume {
                token: "access".into(),
                gateway_session_id: id(GATEWAY_SESSION_ID),
                last_seq: 42,
            },
        },
        json!({
            "op": "RESUME",
            "seq": null,
            "d": { "token": "access", "gateway_session_id": GATEWAY_SESSION_ID, "last_seq": 42 }
        }),
    );
}

#[test]
fn ready() {
    assert_json(
        &GatewayFrame {
            seq: Some(1),
            op: GatewayOp::Ready {
                gateway_session_id: id(GATEWAY_SESSION_ID),
                user: CurrentUser {
                    id: id(USER_ID),
                    username: "Ada".to_owned(),
                    display_name: "Ada Lovelace".to_owned(),
                    email: "ada@example.com".to_owned(),
                },
                servers: vec![ServerWithChannels {
                    server: Server {
                        id: id(SERVER_ID),
                        owner_id: id(USER_ID),
                        name: "Engines".to_owned(),
                    },
                    channels: vec![Channel {
                        id: id(CHANNEL_ID),
                        kind: ChannelType::Text,
                        name: "general".to_owned(),
                        topic: "Anything goes".to_owned(),
                    }],
                }],
            },
        },
        json!({
            "op": "READY",
            "seq": 1,
            "d": {
                "gateway_session_id": GATEWAY_SESSION_ID,
                "user": {
                    "id": USER_ID,
                    "username": "Ada",
                    "display_name": "Ada Lovelace",
                    "email": "ada@example.com"
                },
                "servers": [{
                    "id": SERVER_ID,
                    "owner_id": USER_ID,
                    "name": "Engines",
                    "channels": [{
                        "id": CHANNEL_ID,
                        "type": "text",
                        "name": "general",
                        "topic": "Anything goes"
                    }]
                }]
            }
        }),
    );
}

#[test]
fn invalid_session() {
    assert_json(
        &GatewayFrame {
            seq: None,
            op: GatewayOp::InvalidSession {},
        },
        json!({ "op": "INVALID_SESSION", "seq": null, "d": {} }),
    );
}

#[test]
fn heartbeat() {
    assert_json(
        &ClientFrame {
            seq: None,
            op: ClientOp::Heartbeat { last_seq: 42 },
        },
        json!({ "op": "HEARTBEAT", "seq": null, "d": { "last_seq": 42 } }),
    );
}

#[test]
fn heartbeat_ack() {
    assert_json(
        &GatewayFrame {
            seq: None,
            op: GatewayOp::HeartbeatAck {},
        },
        json!({ "op": "HEARTBEAT_ACK", "seq": null, "d": {} }),
    );
}

#[test]
fn typing() {
    assert_json(
        &ClientFrame {
            seq: None,
            op: ClientOp::Typing {
                channel_id: id(CHANNEL_ID),
            },
        },
        json!({ "op": "TYPING", "seq": null, "d": { "channel_id": CHANNEL_ID } }),
    );
}

#[test]
fn a_client_reports_online_or_idle_but_never_offline() {
    for (presence, name) in [
        (ActivePresence::Online, "online"),
        (ActivePresence::Idle, "idle"),
    ] {
        assert_json(
            &ClientFrame {
                seq: None,
                op: ClientOp::PresenceUpdate { presence },
            },
            json!({ "op": "PRESENCE_UPDATE", "seq": null, "d": { "presence": name } }),
        );
    }
    let offline = json!({ "op": "PRESENCE_UPDATE", "seq": null, "d": { "presence": "offline" } });
    assert!(serde_json::from_value::<ClientFrame>(offline).is_err());
}

fn ada() -> User {
    User {
        id: id(USER_ID),
        username: "Ada".to_owned(),
        display_name: "Ada Lovelace".to_owned(),
    }
}

fn ada_json() -> Value {
    json!({ "id": USER_ID, "username": "Ada", "display_name": "Ada Lovelace" })
}

fn engines() -> Server {
    Server {
        id: id(SERVER_ID),
        owner_id: id(USER_ID),
        name: "Engines".to_owned(),
    }
}

fn general() -> Channel {
    Channel {
        id: id(CHANNEL_ID),
        kind: ChannelType::Text,
        name: "general".to_owned(),
        topic: String::new(),
    }
}

fn general_json() -> Value {
    json!({ "id": CHANNEL_ID, "type": "text", "name": "general", "topic": "" })
}

/// Checks an event that a resume replays, so it has a `seq`.
#[track_caller]
fn assert_event(op: GatewayOp, name: &str, d: Value) {
    assert_json(
        &GatewayFrame { seq: Some(7), op },
        json!({ "op": name, "seq": 7, "d": d }),
    );
}

#[test]
fn message_create() {
    assert_event(
        GatewayOp::MessageCreate(Message {
            id: id(MESSAGE_ID),
            channel_id: id(CHANNEL_ID),
            author: ada(),
            content: "Hello".into(),
            nonce: id(NONCE),
            edited_at_ms: None,
            reply_to: None,
        }),
        "MESSAGE_CREATE",
        json!({
            "id": MESSAGE_ID,
            "channel_id": CHANNEL_ID,
            "author": ada_json(),
            "content": "Hello",
            "nonce": NONCE,
            "edited_at_ms": null,
            "reply_to": null
        }),
    );
}

#[test]
fn message_update_of_a_reply() {
    let original = OriginalMessage {
        author: ada(),
        content: "Hello".into(),
        edited_at_ms: Some(1_780_000_000_000),
    };
    let original_json = json!({
        "author": ada_json(),
        "content": "Hello",
        "edited_at_ms": 1_780_000_000_000_i64
    });
    // The original is null once it is deleted.
    for (original, original_json) in [(Some(original), original_json), (None, Value::Null)] {
        assert_event(
            GatewayOp::MessageUpdate(Message {
                id: id(MESSAGE_ID),
                channel_id: id(CHANNEL_ID),
                author: ada(),
                content: "Hi".into(),
                nonce: id(NONCE),
                edited_at_ms: Some(1_790_000_000_000),
                reply_to: Some(ReplyPreview {
                    message_id: id(ORIGINAL_ID),
                    original,
                }),
            }),
            "MESSAGE_UPDATE",
            json!({
                "id": MESSAGE_ID,
                "channel_id": CHANNEL_ID,
                "author": ada_json(),
                "content": "Hi",
                "nonce": NONCE,
                "edited_at_ms": 1_790_000_000_000_i64,
                "reply_to": { "message_id": ORIGINAL_ID, "original": original_json }
            }),
        );
    }
}

#[test]
fn message_delete() {
    assert_event(
        GatewayOp::MessageDelete {
            channel_id: id(CHANNEL_ID),
            message_id: id(MESSAGE_ID),
        },
        "MESSAGE_DELETE",
        json!({ "channel_id": CHANNEL_ID, "message_id": MESSAGE_ID }),
    );
}

#[test]
fn typing_start() {
    assert_json(
        &GatewayFrame {
            seq: None,
            op: GatewayOp::TypingStart {
                channel_id: id(CHANNEL_ID),
                user: ada(),
            },
        },
        json!({
            "op": "TYPING_START",
            "seq": null,
            "d": { "channel_id": CHANNEL_ID, "user": ada_json() }
        }),
    );
}

#[test]
fn presence_update() {
    for (presence, name) in [
        (Presence::Online, "online"),
        (Presence::Idle, "idle"),
        (Presence::Offline, "offline"),
    ] {
        assert_event(
            GatewayOp::PresenceUpdate {
                user_id: id(USER_ID),
                presence,
            },
            "PRESENCE_UPDATE",
            json!({ "user_id": USER_ID, "presence": name }),
        );
    }
}

#[test]
fn server_events() {
    assert_event(
        GatewayOp::ServerCreate(ServerWithChannels {
            server: engines(),
            channels: vec![general()],
        }),
        "SERVER_CREATE",
        json!({
            "id": SERVER_ID,
            "owner_id": USER_ID,
            "name": "Engines",
            "channels": [general_json()]
        }),
    );
    assert_event(
        GatewayOp::ServerUpdate(engines()),
        "SERVER_UPDATE",
        json!({ "id": SERVER_ID, "owner_id": USER_ID, "name": "Engines" }),
    );
    assert_event(
        GatewayOp::ServerDelete {
            server_id: id(SERVER_ID),
        },
        "SERVER_DELETE",
        json!({ "server_id": SERVER_ID }),
    );
}

#[test]
fn channel_events() {
    assert_event(
        GatewayOp::ChannelCreate {
            server_id: id(SERVER_ID),
            channel: general(),
        },
        "CHANNEL_CREATE",
        json!({ "server_id": SERVER_ID, "channel": general_json() }),
    );
    assert_event(
        GatewayOp::ChannelUpdate {
            server_id: id(SERVER_ID),
            channel: general(),
        },
        "CHANNEL_UPDATE",
        json!({ "server_id": SERVER_ID, "channel": general_json() }),
    );
    assert_event(
        GatewayOp::ChannelDelete {
            server_id: id(SERVER_ID),
            channel_id: id(CHANNEL_ID),
        },
        "CHANNEL_DELETE",
        json!({ "server_id": SERVER_ID, "channel_id": CHANNEL_ID }),
    );
}

#[test]
fn member_events() {
    assert_event(
        GatewayOp::MemberJoin {
            server_id: id(SERVER_ID),
            member: Member {
                user: ada(),
                presence: Presence::Online,
            },
        },
        "MEMBER_JOIN",
        json!({
            "server_id": SERVER_ID,
            "member": { "user": ada_json(), "presence": "online" }
        }),
    );
    assert_event(
        GatewayOp::MemberLeave {
            server_id: id(SERVER_ID),
            user_id: id(USER_ID),
        },
        "MEMBER_LEAVE",
        json!({ "server_id": SERVER_ID, "user_id": USER_ID }),
    );
    assert_event(
        GatewayOp::MemberUpdate {
            server_id: id(SERVER_ID),
            user: ada(),
        },
        "MEMBER_UPDATE",
        json!({ "server_id": SERVER_ID, "user": ada_json() }),
    );
}

#[test]
fn user_update() {
    assert_event(
        GatewayOp::UserUpdate(CurrentUser {
            id: id(USER_ID),
            username: "Ada".to_owned(),
            display_name: "Countess Ada".to_owned(),
            email: "ada@example.com".to_owned(),
        }),
        "USER_UPDATE",
        json!({
            "id": USER_ID,
            "username": "Ada",
            "display_name": "Countess Ada",
            "email": "ada@example.com"
        }),
    );
}

#[test]
fn close_codes_match_the_plan() {
    for (code, number) in [
        (CloseCode::BadFrame, 4000),
        (CloseCode::NotIdentified, 4001),
        (CloseCode::BadToken, 4002),
        (CloseCode::AlreadyIdentified, 4003),
        (CloseCode::HeartbeatTimeout, 4004),
        (CloseCode::SessionEnded, 4005),
        (CloseCode::TooSlow, 4006),
    ] {
        assert_eq!(u16::from(code), number);
    }
}
