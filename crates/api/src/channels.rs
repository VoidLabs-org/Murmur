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
    channels::{self, ChannelChanges, ChannelError, NewChannel, ServerChannel},
    permissions::{ChannelPermissions, ServerRole},
};
use murmur_protocol::{
    Channel, ChannelList, CreateChannelRequest, ErrorCode, GatewayOp, UpdateChannelRequest,
};
use tracing::Instrument;
use uuid::Uuid;

use crate::{AppState, auth::Authenticated, json::JsonBody};

/// Lists every channel of a server the user is a member of.
pub async fn list(
    State(state): State<AppState>,
    Authenticated(access): Authenticated,
    Path(server_id): Path<Uuid>,
) -> Result<Json<ChannelList>, ApiError> {
    ServerRole::find(&state.db, server_id, access.user_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let channels = channels::list(&state.db, server_id).await?;
    Ok(Json(ChannelList { channels }))
}

/// Creates a text channel at the end of a server's list.
pub async fn create(
    State(state): State<AppState>,
    Authenticated(access): Authenticated,
    Path(server_id): Path<Uuid>,
    // Read after the checks below, so that a stranger gets "not found" whatever the body holds.
    request: Request,
) -> Result<(StatusCode, Json<Channel>), ApiError> {
    let role = ServerRole::find(&state.db, server_id, access.user_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    check_can_manage(role)?;
    let JsonBody(request) = JsonBody::<CreateChannelRequest>::from_request(request, &state).await?;
    let channel = NewChannel::parse(request).map_err(ApiError::validation_failed)?;
    let max_channels = state.max_channels_per_server;
    let created = create_and_publish(
        state.db.clone(),
        state.events.clone(),
        server_id,
        channel,
        max_channels,
    );
    // A task of its own, because a client that hangs up stops this handler. A channel saved but not
    // announced would not show on open connections until they reconnect.
    let created = state.background.spawn(created.in_current_span()).await?;
    let channel = created.map_err(|error| channel_error(error, max_channels))?;
    Ok((StatusCode::CREATED, Json(channel)))
}

async fn create_and_publish(
    db: PgPool,
    events: Arc<Publisher>,
    server_id: Uuid,
    channel: NewChannel,
    max_channels: u32,
) -> Result<Channel, ChannelError> {
    let channel = channels::create(&db, server_id, channel, max_channels).await?;
    let event = GatewayOp::ChannelCreate {
        server_id,
        channel: channel.clone(),
    };
    events.publish(Topic::Server(server_id), &event).await;
    Ok(channel)
}

/// Renames a channel or sets its topic.
pub async fn update(
    State(state): State<AppState>,
    Authenticated(access): Authenticated,
    Path(channel_id): Path<Uuid>,
    // Read after the checks below, as for creating.
    request: Request,
) -> Result<Json<Channel>, ApiError> {
    let permissions = ChannelPermissions::find(&state.db, channel_id, access.user_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    check_can_manage(permissions.role)?;
    let JsonBody(request) = JsonBody::<UpdateChannelRequest>::from_request(request, &state).await?;
    let changes = ChannelChanges::parse(request).map_err(ApiError::validation_failed)?;
    let updated = update_and_publish(state.db.clone(), state.events.clone(), channel_id, changes);
    // A task of its own, for the same reason as creating.
    let updated = state.background.spawn(updated.in_current_span()).await?;
    let channel = updated.map_err(|error| channel_error(error, state.max_channels_per_server))?;
    Ok(Json(channel))
}

async fn update_and_publish(
    db: PgPool,
    events: Arc<Publisher>,
    channel_id: Uuid,
    changes: ChannelChanges,
) -> Result<Channel, ChannelError> {
    let ServerChannel { server_id, channel } = channels::update(&db, channel_id, changes).await?;
    let event = GatewayOp::ChannelUpdate {
        server_id,
        channel: channel.clone(),
    };
    events.publish(Topic::Server(server_id), &event).await;
    Ok(channel)
}

/// Deletes a channel with all its messages.
pub async fn delete(
    State(state): State<AppState>,
    Authenticated(access): Authenticated,
    Path(channel_id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let permissions = ChannelPermissions::find(&state.db, channel_id, access.user_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    check_can_manage(permissions.role)?;
    let deleted = delete_and_publish(state.db.clone(), state.events.clone(), channel_id);
    // A task of its own, for the same reason as creating.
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
) -> murmur_db::Result<bool> {
    let Some(server_id) = channels::delete(&db, channel_id).await? else {
        return Ok(false);
    };
    let event = GatewayOp::ChannelDelete {
        server_id,
        channel_id,
    };
    events.publish(Topic::Server(server_id), &event).await;
    Ok(true)
}

fn check_can_manage(role: ServerRole) -> Result<(), ApiError> {
    if role.can_manage_channels() {
        Ok(())
    } else {
        Err(ApiError::new(
            StatusCode::FORBIDDEN,
            ErrorCode::Forbidden,
            "Only the owner can manage channels.",
        ))
    }
}

fn channel_error(error: ChannelError, max_channels: u32) -> ApiError {
    match error {
        ChannelError::NotFound => ApiError::not_found(),
        ChannelError::NameTaken => ApiError::new(
            StatusCode::CONFLICT,
            ErrorCode::ChannelNameTaken,
            "Another channel of this server has this name.",
        ),
        ChannelError::LimitReached => ApiError::new(
            StatusCode::CONFLICT,
            ErrorCode::ChannelLimitReached,
            &format!("A server can have at most {max_channels} channels."),
        ),
        ChannelError::Busy => ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            ErrorCode::RateLimited,
            "Another request is changing this server. Try again.",
        ),
        ChannelError::Other(error) => error.into(),
    }
}
