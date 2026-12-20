use axum::{
    Json,
    extract::{FromRequest, Request},
};
use murmur_common::error::ApiError;
use murmur_protocol::ErrorCode;
use serde::de::DeserializeOwned;

/// Reads a JSON body. Use it instead of [`Json`], whose errors are plain text.
pub struct JsonBody<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for JsonBody<T> {
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, ApiError> {
        match Json::from_request(request, state).await {
            Ok(Json(body)) => Ok(Self(body)),
            // The original message can quote the body, which may hold a password.
            Err(rejection) => Err(ApiError::new(
                rejection.status(),
                ErrorCode::ValidationFailed,
                "The request body is malformed, incomplete or too large.",
            )),
        }
    }
}
