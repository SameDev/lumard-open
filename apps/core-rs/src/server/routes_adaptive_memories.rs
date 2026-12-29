use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use lumard_language::tr;
use serde_json::{json, Value};

use crate::adaptive_memory;
use crate::util::now;

use super::error::ApiError;
use super::SharedState;

pub async fn list_adaptive_memories(
    State(state): State<SharedState>,
) -> Result<Json<Vec<Value>>, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    Ok(Json(adaptive_memory::list(&conn)?))
}

pub async fn export_adaptive_memories(
    State(state): State<SharedState>,
) -> Result<Json<Value>, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    Ok(Json(json!({
        "version": 1,
        "exportedAt": now(),
        "memories": adaptive_memory::list(&conn)?,
    })))
}

pub async fn dismiss_adaptive_memory(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    if adaptive_memory::dismiss(&conn, &id)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found(
            "ADAPTIVE_MEMORY_NOT_FOUND",
            tr(
                "Memória adaptativa não encontrada.",
                "Adaptive memory not found.",
            ),
        ))
    }
}
