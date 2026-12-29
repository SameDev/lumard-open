use axum::extract::{Path, State};
use axum::Json;
use lumard_language::tr;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

use super::error::ApiError;
use super::{publish_event, SharedState};
use crate::events::bus::LumardEvent;
use crate::util::now;

#[derive(Deserialize)]
pub struct FeedbackInput {
    verdict: String,
}

pub async fn save(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(input): Json<FeedbackInput>,
) -> Result<Json<Value>, ApiError> {
    if !matches!(input.verdict.as_str(), "useful" | "later" | "irrelevant") {
        return Err(ApiError::invalid_request(tr(
            "verdict deve ser useful, later ou irrelevant",
            "verdict must be useful, later or irrelevant",
        )));
    }
    let updated_at = now();
    {
        let conn = state.db.lock().expect("db mutex poisoned");
        let payload: Option<String> = conn
            .query_row(
                "SELECT payload_json FROM events WHERE id = ?1 AND type = 'system.notification'",
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        let alert = payload
            .and_then(|payload| serde_json::from_str::<Value>(&payload).ok())
            .is_some_and(|payload| payload.get("alert") == Some(&Value::Bool(true)));
        if !alert {
            return Err(ApiError::not_found(
                "NOTIFICATION_NOT_FOUND",
                tr("Aviso não encontrado.", "Alert not found."),
            ));
        }
        conn.execute(
            "INSERT INTO notification_feedback (event_id, verdict, updated_at) VALUES (?1, ?2, ?3) ON CONFLICT(event_id) DO UPDATE SET verdict=excluded.verdict, updated_at=excluded.updated_at",
            params![id, input.verdict, updated_at],
        )?;
    }
    publish_event(
        &state,
        LumardEvent::new(
            "notification.feedback_recorded",
            None,
            json!({ "eventId": id, "verdict": input.verdict }),
        ),
    );
    Ok(Json(
        json!({ "eventId": id, "verdict": input.verdict, "updatedAt": updated_at }),
    ))
}
