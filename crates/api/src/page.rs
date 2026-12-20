use std::collections::BTreeMap;

use axum::{
    extract::{FromRequestParts, Query},
    http::request::Parts,
};
use murmur_common::error::ApiError;
use murmur_db::page::Page;
use serde::Deserialize;
use uuid::Uuid;

const DEFAULT_LIMIT: u32 = 50;
const MAX_LIMIT: u32 = 100;

/// Reads the `before`, `after` and `limit` of a paginated route.
pub struct PageParams(pub Page);

/// A [`murmur_protocol::PageQuery`] before parsing, so that every invalid field can be reported.
#[derive(Deserialize)]
struct RawPageQuery {
    before: Option<String>,
    after: Option<String>,
    limit: Option<String>,
}

impl<S: Send + Sync> FromRequestParts<S> for PageParams {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        // Only a repeated parameter gets here, and the rejection does not say which one.
        let Query(query) = Query::<RawPageQuery>::from_request_parts(parts, state)
            .await
            .map_err(|_| ApiError::validation_failed(BTreeMap::new()))?;

        let mut errors = BTreeMap::new();
        let mut cursor = |field: &str, value: Option<String>| {
            let id = value.map(|value| Uuid::parse_str(&value)).transpose();
            id.unwrap_or_else(|_| {
                errors.insert(field.to_owned(), "Use the ID of an item.".to_owned());
                None
            })
        };
        let before = cursor("before", query.before);
        let after = cursor("after", query.after);
        let limit = query
            .limit
            .map_or(Ok(DEFAULT_LIMIT), |limit| limit.parse())
            .ok()
            .filter(|limit| (1..=MAX_LIMIT).contains(limit));

        match limit {
            Some(limit) if errors.is_empty() => Ok(Self(Page {
                before,
                after,
                limit,
            })),
            Some(_) => Err(ApiError::validation_failed(errors)),
            None => {
                errors.insert(
                    "limit".to_owned(),
                    format!("Use a number from 1 to {MAX_LIMIT}."),
                );
                Err(ApiError::validation_failed(errors))
            }
        }
    }
}
