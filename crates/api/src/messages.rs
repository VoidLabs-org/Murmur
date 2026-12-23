use axum::{
    Json,
    extract::{FromRequest, Path, Request, State},
    http::StatusCode,
};
use murmur_common::error::ApiError;
use murmur_db::{
    messages::{self, NewMessage},
    permissions::ChannelPermissions,
};
use murmur_protocol::{ErrorCode, Message, MessageList, SendMessageRequest};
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
    let sent = messages::send(&state.db, channel_id, access.user_id, message)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let status = if sent.is_new {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(sent.message)))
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
