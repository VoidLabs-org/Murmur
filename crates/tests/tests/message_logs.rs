//! Alone in its file, because it captures the logs of the whole process.

use murmur_protocol::{MessageList, SendMessageRequest};
use murmur_tests::{
    Setup, ada, create_server_ok, delete_ok, edit_message, edit_ok, grace, logs, register_ok,
    reply_ok, send_message,
};
use reqwest::StatusCode;
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrations = false)]
async fn message_text_is_never_logged(db: PgPool) {
    logs::capture("trace");
    let murmur = Setup::new(db).start().await;
    let ada = register_ok(&murmur, &ada()).await;
    let grace = register_ok(&murmur, &grace()).await;
    let server = create_server_ok(&murmur, &ada.access_token, "Engines").await;
    let channel_id = server.channels[0].id;
    let secret = "the vault code is 4815162342";
    let murmur = &murmur;
    let send = |auth, content: String| {
        let request = SendMessageRequest {
            content: content.into(),
            nonce: Uuid::from_u128(1),
            reply_to_id: None,
        };
        async move { send_message(murmur, auth, channel_id, &request).await }
    };

    let sent = send(&ada, secret.to_owned()).await;
    assert_eq!(sent.status(), StatusCode::CREATED);
    // Each of these takes a different path through the code.
    let again = send(&ada, secret.to_owned()).await;
    assert_eq!(again.status(), StatusCode::OK);
    let too_long = send(&ada, format!("{secret}{}", "!".repeat(4000))).await;
    assert_eq!(too_long.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let stranger = send(&grace, secret.to_owned()).await;
    assert_eq!(stranger.status(), StatusCode::NOT_FOUND);
    let url = format!("http://{}/v1/channels/{channel_id}/messages", murmur.api);
    let history = murmur
        .http
        .get(url)
        .bearer_auth(ada.access_token.expose())
        .send()
        .await;
    let history: MessageList = history.unwrap().json().await.unwrap();
    let [sent] = history.messages.as_slice() else {
        panic!("expected one message, got {history:?}");
    };
    reply_ok(murmur, &ada, sent, secret).await;
    let edited = edit_ok(murmur, &ada, sent, &format!("{secret}!")).await;
    let too_long = "vault code".repeat(401);
    let refused = edit_message(murmur, &ada, channel_id, sent.id, &too_long).await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    delete_ok(murmur, &ada, &edited).await;

    let logs = logs::take();
    assert!(
        logs.contains("/v1/channels/{id}/messages"),
        "nothing was captured"
    );
    assert!(
        !logs.contains("vault code"),
        "the logs contain message text"
    );
}
