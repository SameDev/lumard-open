use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use lumard_language::tr;
use serde_json::{json, Value};

use super::error::ApiError;
use super::SharedState;
use crate::custom_protocols;

type Builtin = (&'static str, &'static str, &'static [&'static str]);

fn builtin() -> [Builtin; 3] {
    [
        (
            "foco",
            tr("Foco", "Focus"),
            tr(
                &["protocolo foco", "modo foco"],
                &["focus protocol", "focus mode"],
            ),
        ),
        (
            "fim_de_expediente",
            tr("Encerrar o dia", "End the day"),
            tr(
                &["encerrar o dia", "protocolo fim de expediente"],
                &["end the day", "end of day protocol"],
            ),
        ),
        (
            "reuniao",
            tr("Reunião", "Meeting"),
            tr(
                &["protocolo reunião", "modo reunião"],
                &["meeting protocol", "meeting mode"],
            ),
        ),
    ]
}

pub async fn list(State(state): State<SharedState>) -> Result<Json<Value>, ApiError> {
    let custom = {
        let conn = state.db.lock().expect("db mutex poisoned");
        custom_protocols::load(&conn)
    };
    let builtin: Vec<Value> = builtin()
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
            tr(
                "Não existe protocolo personalizado com esse id.",
                "There is no custom protocol with that id.",
            ),
        )
    })?;
    Ok(Json(json!({
        "message": run.message(),
        "done": run.done,
        "total": run.total,
        "ok": run.first_error.is_none(),
    })))
}
