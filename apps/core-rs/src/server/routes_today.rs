use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{Local, TimeZone, Utc};
use lumard_language::tr;
use rusqlite::params;
use serde::Deserialize;
use serde_json::{json, Value};

use super::error::ApiError;
use super::routes_confirmations::pending_confirmation_views;
use super::routes_terminals::enabled as local_control_enabled;
use super::routes_tools::execute_audited_tool;
use super::SharedState;
use crate::tool_sdk::ToolOutcome;
use crate::tools::local_control::{duck_spotify, spotify_now_playing, DuckSource};

const MEDIA_ACTIONS: [&str; 4] = ["pause", "resume", "next", "previous"];

fn local_midnight_utc() -> String {
    Local::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|naive| Local.from_local_datetime(&naive).single())
        .map(|local| local.with_timezone(&Utc).to_rfc3339())
        .unwrap_or_default()
}

/// What the user said today, by voice, desktop or Telegram — the "fala"
/// entries of the day's log, tagged with the project (mission) when the
/// conversation belongs to one.
fn todays_turns(state: &SharedState) -> Vec<Value> {
    let since = local_midnight_utc();
    let conn = state.db.lock().expect("db mutex poisoned");
    let Ok(mut stmt) = conn.prepare(
        "SELECT m.content, m.created_at, s.channel, p.name, m.id FROM messages m JOIN sessions s ON s.id = m.session_id LEFT JOIN projects p ON p.id = s.project_id WHERE m.role = 'user' AND m.created_at >= ?1 AND s.channel IN ('voice', 'desktop', 'telegram') ORDER BY m.created_at DESC LIMIT 8",
    ) else {
        return Vec::new();
    };
    stmt.query_map(params![since], |row| {
        let content: String = row.get(0)?;
        Ok(json!({
            "id": row.get::<_, String>(4)?,
            "text": content.chars().take(160).collect::<String>(),
            "at": row.get::<_, String>(1)?,
            "channel": row.get::<_, String>(2)?,
            "project": row.get::<_, Option<String>>(3)?,
        }))
    })
    .map(|rows| rows.filter_map(Result::ok).collect())
    .unwrap_or_default()
}

/// Today's GO / NO-GO outcomes, so the log stamps what was decided instead
/// of leaving a resolved action reading as pending.
fn todays_decisions(state: &SharedState) -> Vec<Value> {
    let since = local_midnight_utc();
    let conn = state.db.lock().expect("db mutex poisoned");
    let Ok(mut stmt) = conn.prepare(
        "SELECT description, confirmed_at, rejected_at FROM confirmations WHERE (confirmed_at >= ?1 OR rejected_at >= ?1) ORDER BY COALESCE(confirmed_at, rejected_at) DESC LIMIT 12",
    ) else {
        return Vec::new();
    };
    stmt.query_map(params![since], |row| {
        let confirmed: Option<String> = row.get(1)?;
        let rejected: Option<String> = row.get(2)?;
        Ok(json!({
            "description": row.get::<_, String>(0)?,
            "outcome": if confirmed.is_some() { "GO" } else { "NO-GO" },
            "at": confirmed.or(rejected),
        }))
    })
    .map(|rows| rows.filter_map(Result::ok).collect())
    .unwrap_or_default()
}

fn todays_alerts(state: &SharedState) -> Vec<Value> {
    let since = local_midnight_utc();
    let conn = state.db.lock().expect("db mutex poisoned");
    let Ok(mut stmt) = conn.prepare(
        "SELECT e.id, e.payload_json, e.created_at, f.verdict FROM events e LEFT JOIN notification_feedback f ON f.event_id=e.id WHERE e.type='system.notification' AND e.created_at >= ?1 ORDER BY e.created_at DESC LIMIT 40",
    ) else {
        return Vec::new();
    };
    stmt.query_map(params![since], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?, row.get::<_, Option<String>>(3)?)))
        .map(|rows| {
            rows.filter_map(Result::ok)
                .filter_map(|(id, payload, at, verdict)| {
                    let payload: Value = serde_json::from_str(&payload).ok()?;
                    (payload.get("alert") == Some(&Value::Bool(true))).then(|| {
                        json!({ "id": id, "title": payload.get("title").cloned().unwrap_or(Value::Null), "body": payload.get("body").cloned().unwrap_or(Value::Null), "at": at, "feedback": verdict })
                    })
                })
                .take(8)
                .collect()
        })
        .unwrap_or_default()
}

/// Everything the "Hoje" panel shows in one request: pending
/// confirmations, today's spoken alerts and what is playing.
pub async fn today(State(state): State<SharedState>) -> Result<Json<Value>, ApiError> {
    Ok(Json(json!({
        "confirmations": pending_confirmation_views(&state),
        "alerts": todays_alerts(&state),
        "reminders": crate::reminders::upcoming(&state, 8),
        "turns": todays_turns(&state),
        "decisions": todays_decisions(&state),
        "nowPlaying": spotify_now_playing().await,
    })))
}

pub async fn sitrep(State(state): State<SharedState>) -> Result<Json<Value>, ApiError> {
    let report = crate::sitrep::build_sitrep(&state.db).await;
    Ok(Json(serde_json::to_value(report).unwrap_or(json!({}))))
}

pub async fn cancel_reminder(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    if crate::reminders::cancel(&state, &id)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found(
            "REMINDER_NOT_FOUND",
            tr(
                "Lembrete não encontrado ou já entregue.",
                "Reminder not found or already delivered.",
            ),
        ))
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuckInput {
    pub active: bool,
}

/// Lowers Spotify while Lumard speaks. Not audited: it fires on every reply.
pub async fn duck(
    State(state): State<SharedState>,
    Json(input): Json<DuckInput>,
) -> Result<Json<Value>, ApiError> {
    if input.active {
        local_control_enabled(&state)?;
    }
    duck_spotify(DuckSource::App, input.active).await;
    Ok(Json(json!({ "ok": true })))
}

/// The panel's play/pause/next buttons: same audited `media.control` call
/// (and the same local-control gate) as the voice shortcut.
pub async fn media(
    State(state): State<SharedState>,
    Path(action): Path<String>,
) -> Result<Json<Value>, ApiError> {
    if !MEDIA_ACTIONS.contains(&action.as_str()) {
        return Err(ApiError::invalid_request(tr(
            "ação de mídia inválida",
            "invalid media action",
        )));
    }
    match execute_audited_tool(
        &state,
        "media.control",
        json!({ "action": action }),
        None,
        None,
        false,
    )
    .await
    {
        Some((_, ToolOutcome::Ok { data, summary })) => Ok(Json(
            json!({ "ok": true, "data": data, "summary": summary }),
        )),
        Some((_, ToolOutcome::Err { code, message, .. })) => Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            code,
            message,
        )),
        None => Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "TOOL_NOT_FOUND",
            tr(
                "Controle de mídia indisponível.",
                "Media control unavailable.",
            ),
        )),
    }
}
