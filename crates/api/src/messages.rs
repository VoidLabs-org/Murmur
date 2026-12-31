use std::{collections::BTreeMap, sync::Arc};

use axum::{
    Json,
    extract::{FromRequest, Path, Request, State},
    http::StatusCode,
};
use murmur_common::{
    error::ApiError,
    events::{Publisher, Topic},
};
use murmur_db::{
    PgPool,
    messages::{self, NewMessage, NewText, SendError, Sent},
    permissions::ChannelPermissions,
};
use murmur_protocol::{
    EditMessageRequest, ErrorCode, GatewayOp, Message, MessageList, SendMessageRequest,
};
use tracing::Instrument;
use uuid::Uuid;

use crate::{AppState, auth::Authenticated, json::JsonBody, page::PageParams};

/// Answers 201 with a new message, or 200 with the one an earlier request with the same nonce sent.
pub async fn send(
    State(state): State<AppState>,
    Authenticated(access): Authenticated,
    Path(channel_id): Path<Uuid>,
    // Read after the checks below, so that a stranger gets "not found" whatever the body holds.
    request: Request,
) -> Result<(StatusCode, Json<Message>), ApiError> {
    let permissions = ChannelPermissions::find(&state.db, channel_id, access.user_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if !permissions.can_send_messages() {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            ErrorCode::Forbidden,
            "You cannot send messages in this channel.",
        ));
    }
    let JsonBody(request) = JsonBody::<SendMessageRequest>::from_request(request, &state).await?;
    let message = NewMessage::parse(request).map_err(ApiError::validation_failed)?;
    // Sending a saved message again is not limited, because its author may not know that it arrived.
    let sent = messages::find_sent(&state.db, channel_id, access.user_id, message.nonce()).await?;
    if let Some(sent) = sent {
        return Ok((StatusCode::OK, Json(sent)));
    }
    // Counted after validation, so that a text that is empty or too long does not use up the limit.
    state.rate_limits.check_message(access.user_id).await?;
    let saved = save_and_publish(
        state.db.clone(),
        state.events.clone(),
        channel_id,
        access.user_id,
        message,
    );
    // A task of its own, because a client that hangs up stops this handler. A message saved but not
    // published would never appear live, not even when the client sends it again.
    let sent = state
        .background
        .spawn(saved.in_current_span())
        .await?
        .map_err(|error| match error {
            SendError::NotFound => ApiError::not_found(),
            SendError::OriginalNotFound => ApiError::validation_failed(BTreeMap::from([(
                "reply_to_id".to_owned(),
                "Reply to a message that is still in this channel.".to_owned(),
            )])),
            SendError::Other(error) => error.into(),
        })?;
    let status = if sent.is_new {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(sent.message)))
}

async fn save_and_publish(
    db: PgPool,
    events: Arc<Publisher>,
    channel_id: Uuid,
    author_id: Uuid,
    message: NewMessage,
) -> Result<Sent, SendError> {
    let sent = messages::send(&db, channel_id, author_id, message).await?;
    if sent.is_new {
        let event = GatewayOp::MessageCreate(sent.message.clone());
        events.publish(Topic::Channel(channel_id), &event).await;
    }
    Ok(sent)
}

/// Changes the text of the user's own message.
pub async fn edit(
    State(state): State<AppState>,
    Authenticated(access): Authenticated,
    Path((channel_id, message_id)): Path<(Uuid, Uuid)>,
    // Read after the checks below, as for sending.
    request: Request,
) -> Result<Json<Message>, ApiError> {
    let (permissions, is_author) =
        find_message_access(&state.db, channel_id, message_id, access.user_id).await?;
    if !permissions.can_edit_message(is_author) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            ErrorCode::Forbidden,
            "You can only edit your own messages.",
        ));
    }
    let JsonBody(request) = JsonBody::<EditMessageRequest>::from_request(request, &state).await?;
    let text = NewText::parse(request).map_err(ApiError::validation_failed)?;
    let edited = edit_and_publish(
        state.db.clone(),
        state.events.clone(),
        channel_id,
        message_id,
        text,
    );
    // A task of its own, for the same reason as sending.
    let edited = state
        .background
        .spawn(edited.in_current_span())
        .await??
        .ok_or_else(ApiError::not_found)?;
    Ok(Json(edited))
}

async fn edit_and_publish(
    db: PgPool,
    events: Arc<Publisher>,
    channel_id: Uuid,
    message_id: Uuid,
    text: NewText,
) -> murmur_db::Result<Option<Message>> {
    let edited = messages::edit(&db, channel_id, message_id, text).await?;
    if let Some(message) = &edited {
        let event = GatewayOp::MessageUpdate(message.clone());
        events.publish(Topic::Channel(channel_id), &event).await;
    }
    Ok(edited)
}

/// Deletes the user's own message, or anyone's if they own the server.
pub async fn delete(
    State(state): State<AppState>,
    Authenticated(access): Authenticated,
    Path((channel_id, message_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let (permissions, is_author) =
        find_message_access(&state.db, channel_id, message_id, access.user_id).await?;
    if !permissions.can_delete_message(is_author) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            ErrorCode::Forbidden,
            "Only the author and the server's owner can delete this message.",
        ));
    }
    let deleted = delete_and_publish(
        state.db.clone(),
        state.events.clone(),
        channel_id,
        message_id,
    );
    // A task of its own, for the same reason as sending.
    let deleted = state.background.spawn(deleted.in_current_span()).await??;
    if !deleted {
        return Err(ApiError::not_found());
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_and_publish(
    db: PgPool,
    events: Arc<Publisher>,
    channel_id: Uuid,
    message_id: Uuid,
) -> murmur_db::Result<bool> {
    let deleted = messages::delete(&db, channel_id, message_id).await?;
    if deleted {
        let event = GatewayOp::MessageDelete {
            channel_id,
            message_id,
        };
        events.publish(Topic::Channel(channel_id), &event).await;
    }
    Ok(deleted)
}

/// Returns the user's permissions in the channel and whether they wrote the message, or "not found"
/// if they cannot read it.
async fn find_message_access(
    db: &PgPool,
    channel_id: Uuid,
    message_id: Uuid,
    user_id: Uuid,
) -> Result<(ChannelPermissions, bool), ApiError> {
    let permissions = ChannelPermissions::find(db, channel_id, user_id)
        .await?
        .filter(|permissions| permissions.can_read_messages())
        .ok_or_else(ApiError::not_found)?;
    let author_id = messages::find_author(db, channel_id, message_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok((permissions, author_id == user_id))
}

pub async fn history(
    State(state): State<AppState>,
    Authenticated(access): Authenticated,
    Path(channel_id): Path<Uuid>,
    PageParams(page): PageParams,
) -> Result<Json<MessageList>, ApiError> {
    let permissions = ChannelPermissions::find(&state.db, channel_id, access.user_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    // Not "forbidden", which would tell that the channel exists.
    if !permissions.can_read_messages() {
        return Err(ApiError::not_found());
    }
    let messages = messages::history(&state.db, channel_id, page).await?;
    Ok(Json(MessageList { messages }))
}
