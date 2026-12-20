use axum::{Json, extract::State};
use murmur_common::error::ApiError;
use murmur_db::users;
use murmur_protocol::CurrentUser;

use crate::{AppState, auth::Authenticated};

pub async fn me(
    State(state): State<AppState>,
    Authenticated(access): Authenticated,
) -> Result<Json<CurrentUser>, ApiError> {
    let user = users::find_current(&state.db, access.user_id).await?;
    // A token can outlive its account.
    user.map(Json).ok_or_else(ApiError::unauthorized)
}
