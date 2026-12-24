//! Replying to, editing and deleting messages.

use std::time::{SystemTime, UNIX_EPOCH};

use murmur_protocol::{
    ErrorCode, ErrorResponse, Message, OriginalMessage, ReplyPreview, SendMessageRequest,
};
use murmur_tests::{
    Setup, ada, assert_error, create_server_ok, delete_message, delete_ok, edit_message, edit_ok,
    grace, history, register_ok, reply_ok, send_message, send_ok, shared_server,
};
use reqwest::StatusCode;
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrations = false)]
async fn a_reply_carries_a_preview_of_the_original(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let channel_id = shared_server(&murmur, &ada, &grace).await.channels[0].id;
    let original = send_ok(&murmur, &ada, channel_id, "Question?").await;

    let reply = reply_ok(&murmur, &grace, &original, "Answer").await;

    assert_eq!(reply.content.expose(), "Answer");
    assert_eq!(
        reply.reply_to,
        Some(ReplyPreview {
            message_id: original.id,
            original: Some(OriginalMessage {
                author: original.author.clone(),
                content: "Question?".into(),
                edited_at_ms: None,
            }),
        })
    );
    assert_eq!(
        history(&murmur, &ada, channel_id, "").await,
        [reply, original]
    );
}

#[sqlx::test(migrations = false)]
async fn a_preview_holds_only_the_start_of_a_long_text(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let long = "🦀".repeat(201);
    let original = send_ok(&murmur, &ada, server.channels[0].id, &long).await;

    let reply = reply_ok(&murmur, &ada, &original, "Nice").await;

    let preview = reply.reply_to.and_then(|reply_to| reply_to.original);
    let preview = preview.expect("the original exists");
    assert_eq!(preview.content.expose(), "🦀".repeat(200));
}

#[sqlx::test(migrations = false)]
async fn a_reply_needs_a_message_in_the_same_channel(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let here = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let elsewhere = create_server_ok(&murmur, &ada.access_token, "Elsewhere").await;
    let channel_id = here.channels[0].id;
    let other = send_ok(&murmur, &ada, elsewhere.channels[0].id, "Not here").await;

    for original_id in [other.id, Uuid::now_v7()] {
        let request = SendMessageRequest {
            content: "Answer".into(),
            nonce: Uuid::new_v4(),
            reply_to_id: Some(original_id),
        };
        let response = send_message(&murmur, &ada, channel_id, &request).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let error: ErrorResponse = response.json().await.expect("the shared error shape");
        assert_eq!(error.code, ErrorCode::ValidationFailed);
        assert_eq!(error.details.keys().collect::<Vec<_>>(), ["reply_to_id"]);
    }
    assert_eq!(
        history(&murmur, &ada, channel_id, "").await,
        Vec::<Message>::new()
    );
}

#[sqlx::test(migrations = false)]
async fn an_author_edits_a_message_and_it_says_when(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let channel_id = server.channels[0].id;
    let question = send_ok(&murmur, &ada, channel_id, "Question?").await;
    let sent = reply_ok(&murmur, &ada, &question, "Anwser").await;

    let edited = edit_ok(&murmur, &ada, &sent, "Answer").await;

    let edited_at = edited.edited_at_ms.expect("it was edited");
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let now = i64::try_from(now.as_millis()).unwrap();
    // The database's clock can differ a little from this one.
    assert!((now - edited_at).abs() < 60_000, "{edited_at} is not now");
    // Everything else stays, including what it replies to.
    let expected = Message {
        content: "Answer".into(),
        edited_at_ms: Some(edited_at),
        ..sent
    };
    assert_eq!(edited, expected);

    // Later edits always have a later time, so that a client can tell which one is the newest.
    let again = edit_ok(&murmur, &ada, &edited, "An answer").await;
    assert!(again.edited_at_ms > edited.edited_at_ms);
    assert_eq!(
        history(&murmur, &ada, channel_id, "").await,
        [again, question]
    );
}

#[sqlx::test(migrations = false)]
async fn a_preview_shows_the_edited_text_and_when_it_changed(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let channel_id = server.channels[0].id;
    let original = send_ok(&murmur, &ada, channel_id, "Qestion?").await;
    reply_ok(&murmur, &ada, &original, "Answer").await;

    let edited = edit_ok(&murmur, &ada, &original, "Question?").await;

    let messages = history(&murmur, &ada, channel_id, "").await;
    let preview = messages[0].reply_to.clone().and_then(|to| to.original);
    let preview = preview.expect("the original exists");
    assert_eq!(preview.content.expose(), "Question?");
    assert!(preview.edited_at_ms.is_some());
    assert_eq!(preview.edited_at_ms, edited.edited_at_ms);
}

#[sqlx::test(migrations = false)]
async fn an_edited_text_follows_the_rules_of_a_new_one(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let channel_id = server.channels[0].id;
    let sent = send_ok(&murmur, &ada, channel_id, "Hello").await;

    for refused in ["a".repeat(4001), " \n".to_owned(), "a\0b".to_owned()] {
        let response = edit_message(&murmur, &ada, channel_id, sent.id, &refused).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let error: ErrorResponse = response.json().await.expect("the shared error shape");
        assert_eq!(error.code, ErrorCode::ValidationFailed);
        assert_eq!(error.details.keys().collect::<Vec<_>>(), ["content"]);
    }
    assert_eq!(history(&murmur, &ada, channel_id, "").await, [sent]);
}

#[sqlx::test(migrations = false)]
async fn only_the_author_can_edit(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let channel_id = shared_server(&murmur, &ada, &grace).await.channels[0].id;
    let private = create_server_ok(&murmur, &ada.access_token, "Private").await;
    let private_id = private.channels[0].id;
    let from_ada = send_ok(&murmur, &ada, channel_id, "From Ada").await;
    let from_grace = send_ok(&murmur, &grace, channel_id, "From Grace").await;
    let hidden = send_ok(&murmur, &ada, private_id, "Just me").await;

    // Not even the owner. The empty text shows that who asks is checked before what they send.
    for (auth, message) in [(&grace, &from_ada), (&ada, &from_grace)] {
        for text in ["Changed", ""] {
            let response = edit_message(&murmur, auth, channel_id, message.id, text).await;
            assert_error(response, StatusCode::FORBIDDEN, ErrorCode::Forbidden).await;
        }
    }
    // A server Grace is not in, a message of another channel, and one that does not exist.
    for (channel_id, message_id) in [
        (private_id, hidden.id),
        (channel_id, hidden.id),
        (channel_id, Uuid::now_v7()),
    ] {
        let response = edit_message(&murmur, &grace, channel_id, message_id, "").await;
        assert_error(response, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
    }
    assert_eq!(
        history(&murmur, &ada, channel_id, "").await,
        [from_grace, from_ada]
    );
    assert_eq!(history(&murmur, &ada, private_id, "").await, [hidden]);
}

#[sqlx::test(migrations = false)]
async fn a_deleted_message_is_erased_and_leaves_the_history(db: PgPool) {
    let murmur = Setup::new(db.clone()).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let channel_id = server.channels[0].id;
    let first = send_ok(&murmur, &ada, channel_id, "First").await;
    let mistake = send_ok(&murmur, &ada, channel_id, "My password").await;
    let last = send_ok(&murmur, &ada, channel_id, "Last").await;

    delete_ok(&murmur, &ada, &mistake).await;

    assert_eq!(
        history(&murmur, &ada, channel_id, "").await,
        [last.clone(), first.clone()]
    );
    let after = format!("after={}", first.id);
    assert_eq!(history(&murmur, &ada, channel_id, &after).await, [last]);
    // No route shows a deleted message, so only the database can tell that its text is gone.
    let kept: String = sqlx::query_scalar("SELECT content FROM messages WHERE id = $1")
        .bind(mistake.id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(kept, "");
}

#[sqlx::test(migrations = false)]
async fn a_deleted_message_cannot_be_changed_or_replied_to(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let channel_id = server.channels[0].id;
    let request = SendMessageRequest {
        content: "Oops".into(),
        nonce: Uuid::new_v4(),
        reply_to_id: None,
    };
    let sent = send_message(&murmur, &ada, channel_id, &request).await;
    let sent: Message = sent.json().await.expect("a message");
    delete_ok(&murmur, &ada, &sent).await;

    let edited = edit_message(&murmur, &ada, channel_id, sent.id, "Back").await;
    assert_error(edited, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
    let deleted = delete_message(&murmur, &ada, channel_id, sent.id).await;
    assert_error(deleted, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
    // A client that never got the answer to its first request sends it again.
    let again = send_message(&murmur, &ada, channel_id, &request).await;
    assert_error(again, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
    let reply = SendMessageRequest {
        content: "What?".into(),
        nonce: Uuid::new_v4(),
        reply_to_id: Some(sent.id),
    };
    let reply = send_message(&murmur, &ada, channel_id, &reply).await;
    assert_eq!(reply.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let error: ErrorResponse = reply.json().await.expect("the shared error shape");
    assert_eq!(error.details.keys().collect::<Vec<_>>(), ["reply_to_id"]);

    assert_eq!(
        history(&murmur, &ada, channel_id, "").await,
        Vec::<Message>::new()
    );
}

#[sqlx::test(migrations = false)]
async fn a_reply_says_that_the_original_was_deleted(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let channel_id = server.channels[0].id;
    let original = send_ok(&murmur, &ada, channel_id, "Question?").await;
    let request = SendMessageRequest {
        content: "Answer".into(),
        nonce: Uuid::new_v4(),
        reply_to_id: Some(original.id),
    };
    let reply = send_message(&murmur, &ada, channel_id, &request).await;
    let reply: Message = reply.json().await.expect("a message");

    delete_ok(&murmur, &ada, &original).await;

    let expected = Message {
        reply_to: Some(ReplyPreview {
            message_id: original.id,
            original: None,
        }),
        ..reply
    };
    let messages = history(&murmur, &ada, channel_id, "").await;
    assert_eq!(messages, std::slice::from_ref(&expected));
    // Sending the reply again still finds it, although nobody could write a new one.
    let again = send_message(&murmur, &ada, channel_id, &request).await;
    assert_eq!(again.status(), StatusCode::OK);
    assert_eq!(again.json::<Message>().await.expect("a message"), expected);
}

#[sqlx::test(migrations = false)]
async fn only_the_author_or_the_owner_can_delete(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let channel_id = shared_server(&murmur, &ada, &grace).await.channels[0].id;
    let private = create_server_ok(&murmur, &ada.access_token, "Private").await;
    let private_id = private.channels[0].id;
    let from_ada = send_ok(&murmur, &ada, channel_id, "From Ada").await;
    let from_grace = send_ok(&murmur, &grace, channel_id, "From Grace").await;
    let also_from_grace = send_ok(&murmur, &grace, channel_id, "Also from Grace").await;
    let hidden = send_ok(&murmur, &ada, private_id, "Just me").await;

    let response = delete_message(&murmur, &grace, channel_id, from_ada.id).await;
    assert_error(response, StatusCode::FORBIDDEN, ErrorCode::Forbidden).await;
    for (channel_id, message_id) in [
        (private_id, hidden.id),
        (channel_id, hidden.id),
        (channel_id, Uuid::now_v7()),
    ] {
        let response = delete_message(&murmur, &grace, channel_id, message_id).await;
        assert_error(response, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
    }
    delete_ok(&murmur, &grace, &from_grace).await;
    delete_ok(&murmur, &ada, &also_from_grace).await;

    assert_eq!(history(&murmur, &ada, channel_id, "").await, [from_ada]);
    assert_eq!(history(&murmur, &ada, private_id, "").await, [hidden]);
}

#[sqlx::test(migrations = false)]
async fn editing_and_deleting_need_a_valid_access_token(db: PgPool) {
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let channel_id = server.channels[0].id;
    let sent = send_ok(&murmur, &ada, channel_id, "Hello").await;
    let mut stranger = ada.clone();
    stranger.access_token = "nonsense".into();

    let edited = edit_message(&murmur, &stranger, channel_id, sent.id, "Changed").await;
    assert_error(edited, StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized).await;
    let deleted = delete_message(&murmur, &stranger, channel_id, sent.id).await;
    assert_error(deleted, StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized).await;
    assert_eq!(history(&murmur, &ada, channel_id, "").await, [sent]);
}
