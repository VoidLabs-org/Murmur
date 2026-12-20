use axum::{Json, extract::State, http::StatusCode};
use murmur_common::error::ApiError;
use murmur_db::servers::{self, NewServer};
use murmur_protocol::{CreateServerRequest, ServerList, ServerWithChannels};

use crate::{AppState, auth::Authenticated, json::JsonBody};

pub async fn create(
    State(state): State<AppState>,
    Authenticated(access): Authenticated,
    JsonBody(request): JsonBody<CreateServerRequest>,
) -> Result<(StatusCode, Json<ServerWithChannels>), ApiError> {
    let server = NewServer::parse(request).map_err(ApiError::validation_failed)?;
    let created = servers::create(&state.db, access.user_id, server).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn list(
    State(state): State<AppState>,
    Authenticated(access): Authenticated,
) -> Result<Json<ServerList>, ApiError> {
    let servers = servers::list_for_member(&state.db, access.user_id).await?;
    Ok(Json(ServerList { servers }))
}
