use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::{json, Value};

use super::error::ApiError;
use super::SharedState;
use crate::custom_protocols;

const BUILTIN: [(&str, &str, &[&str]); 3] = [
    ("foco", "Foco", &["protocolo foco", "modo foco"]),
    (
        "fim_de_expediente",
        "Encerrar o dia",
        &["encerrar o dia", "protocolo fim de expediente"],
    ),
    ("reuniao", "Reunião", &["protocolo reunião", "modo reunião"]),
];

pub async fn list(State(state): State<SharedState>) -> Result<Json<Value>, ApiError> {
    let custom = {
        let conn = state.db.lock().expect("db mutex poisoned");
        custom_protocols::load(&conn)
    };
    let builtin: Vec<Value> = BUILTIN
        .iter()
        .map(|(id, name, phrases)| json!({ "id": id, "name": name, "phrases": phrases }))
        .collect();
    Ok(Json(json!({ "builtin": builtin, "custom": custom })))
}

pub async fn run_custom(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let run = custom_protocols::run(&state, &id).await.ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "PROTOCOL_NOT_FOUND",
            "Não existe protocolo personalizado com esse id.",
        )
    })?;
    Ok(Json(json!({
        "message": run.message(),
        "done": run.done,
        "total": run.total,
        "ok": run.first_error.is_none(),
    })))
}
