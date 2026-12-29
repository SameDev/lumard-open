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
    if !matches!(input.verdict.as_str(), "useful" | "incorrect") {
        return Err(ApiError::invalid_request(tr(
            "verdict deve ser useful ou incorrect",
            "verdict must be useful or incorrect",
        )));
    }
    let updated_at = now();
    {
        let conn = state.db.lock().expect("db mutex poisoned");
        let role: Option<String> = conn
            .query_row(
                "SELECT role FROM messages WHERE id=?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        if role.as_deref() != Some("assistant") {
            return Err(ApiError::not_found(
                "MESSAGE_NOT_FOUND",
                tr("Resposta não encontrada.", "Answer not found."),
            ));
        }
        conn.execute(
            "INSERT INTO message_feedback (message_id, verdict, updated_at) VALUES (?1, ?2, ?3) ON CONFLICT(message_id) DO UPDATE SET verdict=excluded.verdict, updated_at=excluded.updated_at",
            params![id, input.verdict, updated_at],
        )?;
    }
    publish_event(
        &state,
        LumardEvent::new(
            "message.feedback_recorded",
            None,
            json!({ "messageId": id, "verdict": input.verdict }),
        ),
    );
    Ok(Json(
        json!({ "messageId": id, "verdict": input.verdict, "updatedAt": updated_at }),
    ))
}
