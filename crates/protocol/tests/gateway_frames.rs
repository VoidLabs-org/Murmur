//! Pins the JSON of every gateway frame. A failure here means the wire format changed.

use std::fmt::Debug;

use murmur_protocol::{
    Channel, ChannelType, ClientFrame, ClientOp, CurrentUser, GatewayFrame, GatewayOp, Server,
    ServerWithChannels,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use uuid::Uuid;

const USER_ID: &str = "01890a5d-ac96-774b-bcce-b302099a8057";
const SERVER_ID: &str = "01890a5d-ac96-774b-bcce-b302099a8058";
const CHANNEL_ID: &str = "01890a5d-ac96-774b-bcce-b302099a8059";
const GATEWAY_SESSION_ID: &str = "01890a5d-ac96-774b-bcce-b302099a805a";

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
                    "channels": [{ "id": CHANNEL_ID, "type": "text", "name": "general" }]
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
