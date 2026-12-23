use std::sync::Arc;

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
    messages::{self, NewMessage, Sent},
    permissions::ChannelPermissions,
};
use murmur_protocol::{ErrorCode, GatewayOp, Message, MessageList, SendMessageRequest};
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
        .await??
        .ok_or_else(ApiError::not_found)?;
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
) -> murmur_db::Result<Option<Sent>> {
    let sent = messages::send(&db, channel_id, author_id, message).await?;
    if let Some(sent) = &sent
        && sent.is_new
    {
        let event = GatewayOp::MessageCreate(sent.message.clone());
        events.publish(Topic::Channel(channel_id), &event).await;
    }
    Ok(sent)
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
