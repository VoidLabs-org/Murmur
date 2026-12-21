use axum::{
    Json,
    extract::{FromRequest, Path, Request, State},
    http::StatusCode,
};
use murmur_common::error::ApiError;
use murmur_db::{
    invites::{self, ALLOWED_MAX_USES, AcceptError},
    permissions::ServerRole,
    servers::{self, CreateServerError, NewServer},
};
use murmur_protocol::{
    CreateInviteRequest, CreateServerRequest, ErrorCode, Invite, InviteExpiry, ServerList,
    ServerWithChannels,
};
use uuid::Uuid;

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

pub async fn create_invite(
    State(state): State<AppState>,
    Authenticated(access): Authenticated,
    Path(server_id): Path<Uuid>,
    // Read after the checks below, so that a stranger gets "not found" whatever the body holds.
    request: Request,
) -> Result<(StatusCode, Json<Invite>), ApiError> {
    let role = ServerRole::find(&state.db, server_id, access.user_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if !role.can_create_invites() {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            ErrorCode::Forbidden,
            "Only the owner can create invites.",
        ));
    }
    let JsonBody(request) = JsonBody::<CreateInviteRequest>::from_request(request, &state).await?;
    if request
        .max_uses
        .is_some_and(|uses| !ALLOWED_MAX_USES.contains(&uses))
    {
        return Err(ApiError::validation_failed(
            [(
                "max_uses".to_owned(),
                "Use 1, 10 or 100, or leave it out.".to_owned(),
            )]
            .into(),
        ));
    }
    let expires_in = request.expires_in.unwrap_or(InviteExpiry::SevenDays);
    let invite = invites::create(
        &state.db,
        server_id,
        access.user_id,
        expires_in,
        request.max_uses,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(invite)))
}

pub async fn accept_invite(
    State(state): State<AppState>,
    Authenticated(access): Authenticated,
    Path(code): Path<String>,
) -> Result<Json<ServerWithChannels>, ApiError> {
    let max_servers = state.max_servers_per_user;
    let max_members = state.max_members_per_server;
    match invites::accept(&state.db, access.user_id, &code, max_servers, max_members).await {
        Ok(server) => Ok(Json(server)),
        Err(AcceptError::Invalid) => Err(ApiError::new(
            StatusCode::NOT_FOUND,
            ErrorCode::InvalidInvite,
            "This invite does not work.",
        )),
        Err(AcceptError::ServerLimitReached) => Err(ApiError::new(
            StatusCode::CONFLICT,
            ErrorCode::ServerLimitReached,
            &format!("You can be a member of at most {max_servers} servers."),
        )),
        Err(AcceptError::ServerFull) => Err(ApiError::new(
            StatusCode::CONFLICT,
            ErrorCode::ServerFull,
            "This server is full.",
        )),
        Err(AcceptError::Busy) => Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            ErrorCode::RateLimited,
            "Another of your requests is still being processed. Try again.",
        )),
        Err(AcceptError::Other(error)) => Err(error.into()),
    }
}
