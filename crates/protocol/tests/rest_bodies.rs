//! Pins the JSON of REST bodies where the Rust type does not make it obvious.

use murmur_protocol::{
    CreateInviteRequest, ErrorCode, Invite, InviteExpiry, SendMessageRequest, UpdateChannelRequest,
};
use serde_json::json;
use uuid::Uuid;

#[test]
fn a_channel_update_leaves_out_what_stays_the_same() {
    let rename: UpdateChannelRequest =
        serde_json::from_value(json!({ "name": "random" })).expect("the JSON parses");
    assert_eq!(rename.name.as_deref(), Some("random"));
    assert_eq!(rename.topic, None);

    let clear_topic: UpdateChannelRequest =
        serde_json::from_value(json!({ "topic": "" })).expect("the JSON parses");
    assert_eq!(clear_topic.name, None);
    assert_eq!(clear_topic.topic.as_deref(), Some(""));
}

#[test]
fn a_message_is_sent_with_or_without_a_reply() {
    let nonce = Uuid::from_u128(1);
    let original = Uuid::from_u128(2);
    let plain: SendMessageRequest =
        serde_json::from_value(json!({ "content": "Hello", "nonce": nonce }))
            .expect("the JSON parses");
    assert_eq!(plain.content.expose(), "Hello");
    assert_eq!(plain.reply_to_id, None);

    let reply: SendMessageRequest = serde_json::from_value(
        json!({ "content": "Hello", "nonce": nonce, "reply_to_id": original }),
    )
    .expect("the JSON parses");
    assert_eq!(reply.reply_to_id, Some(original));
}

#[test]
fn an_invite_request_can_leave_everything_to_the_defaults() {
    let defaults: CreateInviteRequest = serde_json::from_value(json!({})).expect("the JSON parses");
    assert_eq!(defaults, CreateInviteRequest::default());

    for (expiry, name) in [
        (InviteExpiry::OneDay, "one_day"),
        (InviteExpiry::SevenDays, "seven_days"),
        (InviteExpiry::Never, "never"),
    ] {
        let request = CreateInviteRequest {
            expires_in: Some(expiry),
            max_uses: Some(10),
        };
        let expected = json!({ "expires_in": name, "max_uses": 10 });
        assert_eq!(
            serde_json::to_value(request).expect("the request serialises"),
            expected
        );
    }
}

#[test]
fn an_invite_without_limits_says_so_with_null() {
    let invite = Invite {
        code: "k3Jx9QmP2vLd".into(),
        expires_at_ms: None,
        max_uses: None,
    };
    assert_eq!(
        serde_json::to_value(invite).expect("the invite serialises"),
        json!({ "code": "k3Jx9QmP2vLd", "expires_at_ms": null, "max_uses": null })
    );
}

#[test]
fn error_codes_of_the_chat_routes() {
    for (code, name) in [
        (ErrorCode::Forbidden, "forbidden"),
        (ErrorCode::ChannelNameTaken, "channel_name_taken"),
        (ErrorCode::ChannelLimitReached, "channel_limit_reached"),
        (ErrorCode::ServerFull, "server_full"),
        (ErrorCode::InvalidInvite, "invalid_invite"),
        (ErrorCode::OwnerCannotLeave, "owner_cannot_leave"),
    ] {
        assert_eq!(
            serde_json::to_value(code).expect("the code serialises"),
            json!(name)
        );
    }
}
