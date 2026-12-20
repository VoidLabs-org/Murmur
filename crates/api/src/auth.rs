use std::net::SocketAddr;

use axum::{
    Json,
    extract::{ConnectInfo, FromRequestParts, State},
    http::{HeaderMap, StatusCode, header, request::Parts},
};
use murmur_auth::{AccessClaims, NewAccount};
use murmur_common::error::ApiError;
use murmur_db::users::CreateUserError;
use murmur_protocol::{
    AuthResponse, ErrorCode, LoginRequest, RefreshRequest, RefreshResponse, RegisterRequest,
};

use crate::{AppState, json::JsonBody};

/// Who sent the request. A route that takes this refuses requests without a valid access token.
pub struct Authenticated(pub AccessClaims);

impl FromRequestParts<AppState> for Authenticated {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok()?.split_once(' '))
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
            .and_then(|(_, token)| state.auth.check_access_token(token))
            .map(Self)
            .ok_or_else(ApiError::unauthorized)
    }
}

pub async fn register(
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    JsonBody(request): JsonBody<RegisterRequest>,
) -> Result<(StatusCode, Json<AuthResponse>), ApiError> {
    let account = NewAccount::parse(request).map_err(ApiError::validation_failed)?;
    // Counted after validation, so that typing slips do not use up the few attempts.
    state.rate_limits.check_register(client.ip()).await?;
    match state.auth.register(account, user_agent(&headers)).await {
        Ok(response) => Ok((StatusCode::CREATED, Json(response))),
        Err(CreateUserError::EmailTaken) => Err(ApiError::new(
            StatusCode::CONFLICT,
            ErrorCode::EmailTaken,
            "This email already has an account.",
        )),
        Err(CreateUserError::UsernameTaken) => Err(ApiError::new(
            StatusCode::CONFLICT,
            ErrorCode::UsernameTaken,
            "This username is taken.",
        )),
        Err(CreateUserError::Other(error)) => Err(error.into()),
    }
}

pub async fn login(
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    JsonBody(request): JsonBody<LoginRequest>,
) -> Result<Json<AuthResponse>, ApiError> {
    state.rate_limits.check_login(client.ip()).await?;
    // An email that no account can have needs no limit of its own.
    if let Some(email) = state.auth.canonical_email(&request.email).await? {
        state
            .rate_limits
            .check_login_email(client.ip(), &email)
            .await?;
    }
    let response = state.auth.login(request, user_agent(&headers)).await?;
    response.map(Json).ok_or_else(|| {
        ApiError::new(
            StatusCode::UNAUTHORIZED,
            ErrorCode::InvalidCredentials,
            "The email or password is wrong.",
        )
    })
}

pub async fn refresh(
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    JsonBody(request): JsonBody<RefreshRequest>,
) -> Result<Json<RefreshResponse>, ApiError> {
    state.rate_limits.check_refresh(client.ip()).await?;
    let response = state.auth.refresh(&request.refresh_token).await?;
    response.map(Json).ok_or_else(ApiError::unauthorized)
}

pub async fn logout(
    State(state): State<AppState>,
    Authenticated(access): Authenticated,
) -> Result<StatusCode, ApiError> {
    state.auth.logout(access.session_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn user_agent(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::USER_AGENT)?.to_str().ok()
}
