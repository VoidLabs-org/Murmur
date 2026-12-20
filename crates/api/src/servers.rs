use axum::{Json, extract::State, http::StatusCode};
use murmur_common::error::ApiError;
use murmur_db::servers::{self, CreateServerError, NewServer};
use murmur_protocol::{CreateServerRequest, ErrorCode, ServerList, ServerWithChannels};

use crate::{AppState, auth::Authenticated, json::JsonBody, page::PageParams};

pub async fn create(
    State(state): State<AppState>,
    Authenticated(access): Authenticated,
    JsonBody(request): JsonBody<CreateServerRequest>,
) -> Result<(StatusCode, Json<ServerWithChannels>), ApiError> {
    let server = NewServer::parse(request).map_err(ApiError::validation_failed)?;
    let max_servers = state.max_servers_per_user;
    match servers::create(&state.db, access.user_id, server, max_servers).await {
        Ok(created) => Ok((StatusCode::CREATED, Json(created))),
        Err(CreateServerError::LimitReached) => Err(ApiError::new(
            StatusCode::CONFLICT,
            ErrorCode::ServerLimitReached,
            &format!("You can be a member of at most {max_servers} servers."),
        )),
        Err(CreateServerError::Busy) => Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            ErrorCode::RateLimited,
            "Another of your requests is still being processed. Try again.",
        )),
        Err(CreateServerError::Other(error)) => Err(error.into()),
    }
}

pub async fn list(
    State(state): State<AppState>,
    Authenticated(access): Authenticated,
    PageParams(page): PageParams,
) -> Result<Json<ServerList>, ApiError> {
    let servers = servers::list_for_member(&state.db, access.user_id, page).await?;
    Ok(Json(ServerList { servers }))
}
