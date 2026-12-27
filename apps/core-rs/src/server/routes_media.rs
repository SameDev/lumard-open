use super::{error::ApiError, SharedState};
use crate::media_generation::MediaGenerationClient;
use axum::{
    extract::{Path, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaQuery {
    session_id: Option<String>,
}

pub async fn list(
    State(state): State<SharedState>,
    Query(query): Query<MediaQuery>,
) -> Json<Value> {
    Json(
        json!({"items": MediaGenerationClient::new(&state.config).list(query.session_id.as_deref()).await}),
    )
}
pub async fn content(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let (mime, data) = MediaGenerationClient::new(&state.config)
        .content(&id)
        .await
        .map_err(|error| ApiError::not_found("MEDIA_NOT_FOUND", error))?;
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, "no-store".into()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
        ],
        data,
    )
        .into_response())
}
