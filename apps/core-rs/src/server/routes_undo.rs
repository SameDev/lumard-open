use axum::extract::{Path, State};
use axum::Json;
use serde_json::json;

use crate::events::bus::LumardEvent;
use crate::undo::{FileChange, UndoError, UndoStore};

use super::error::ApiError;
use super::{publish_event, SharedState};

impl From<UndoError> for ApiError {
    fn from(error: UndoError) -> Self {
        let message = error.to_string();
        match error {
            UndoError::NotFound => ApiError::not_found(error.code(), message),
            UndoError::Io(_) => ApiError::internal(message),
            _ => ApiError::conflict(error.code(), message),
        }
    }
}

pub async fn list(State(state): State<SharedState>) -> Result<Json<Vec<FileChange>>, ApiError> {
    Ok(Json(UndoStore::new(&state.config.data_dir).list().await?))
}

pub async fn apply(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<Json<FileChange>, ApiError> {
    let change = UndoStore::new(&state.config.data_dir)
        .revert(Some(&id))
        .await?;
    publish_event(
        &state,
        LumardEvent::new("file.undone", None, json!({ "change": &change })),
    );
    Ok(Json(change))
}
