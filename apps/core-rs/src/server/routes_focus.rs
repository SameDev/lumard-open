use axum::extract::{Path, State};
use axum::Json;
use chrono::Utc;
use lumard_language::tr;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::focus::{
    load_preferences, parse_deadline, save_preferences, Focus, FocusError, FocusPreferences,
    Preset, Record, StartInput,
};

use super::error::ApiError;
use super::SharedState;

impl From<FocusError> for ApiError {
    fn from(error: FocusError) -> Self {
        let message = error.message();
        match error {
            FocusError::Invalid(_) => ApiError::bad_request(error.code(), message),
            FocusError::NotFound => ApiError::not_found(error.code(), message),
            FocusError::Database => ApiError::internal(message),
            _ => ApiError::conflict(error.code(), message),
        }
    }
}

fn service(state: &SharedState) -> Focus {
    Focus::new(state.db.clone(), state.bus.clone())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartBody {
    goal: String,
    project_id: Option<String>,
    preset: Option<String>,
    cycles: Option<i64>,
    focus_minutes: Option<i64>,
    short_break_minutes: Option<i64>,
    long_break_minutes: Option<i64>,
    deadline: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct FinishBody {
    outcome: Option<String>,
    note: Option<String>,
    next_step: Option<String>,
}

pub async fn current(State(state): State<SharedState>) -> Result<Json<Value>, ApiError> {
    let focus = service(&state);
    let now = Utc::now();
    let session = focus.current(now)?;
    Ok(Json(json!({
        "session": session.as_ref().map(|session| session.to_json(now)),
        "nextStep": focus.latest_next_step(None),
    })))
}

pub async fn list(State(state): State<SharedState>) -> Result<Json<Value>, ApiError> {
    let now = Utc::now();
    let focus = service(&state);
    focus.current(now)?;
    let sessions = focus.recent(30)?;
    Ok(Json(json!(sessions
        .iter()
        .map(|session| session.to_json(now))
        .collect::<Vec<_>>())))
}

pub async fn start(
    State(state): State<SharedState>,
    Json(body): Json<StartBody>,
) -> Result<Json<Value>, ApiError> {
    let now = Utc::now();
    let preset = match body.preset.as_deref() {
        None => Preset::Deep,
        Some(value) => Preset::parse(value)
            .ok_or_else(|| ApiError::invalid_request(tr("preset inválido", "invalid preset")))?,
    };
    let deadline = body
        .deadline
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(|value| parse_deadline(value, now))
        .transpose()?;
    let started = service(&state).start(
        StartInput {
            goal: body.goal,
            project_id: body.project_id.filter(|id| !id.trim().is_empty()),
            preset,
            focus_minutes: body.focus_minutes,
            short_break_minutes: body.short_break_minutes,
            long_break_minutes: body.long_break_minutes,
            cycles: body.cycles,
            deadline,
        },
        now,
    )?;
    Ok(Json(json!({
        "session": started.session.to_json(now),
        "previousNextStep": started.previous_next_step,
    })))
}

macro_rules! transition {
    ($name:ident, $method:ident) => {
        pub async fn $name(
            State(state): State<SharedState>,
            Path(id): Path<String>,
        ) -> Result<Json<Value>, ApiError> {
            let now = Utc::now();
            let (session, changed) = service(&state).$method(Some(&id), now)?;
            Ok(Json(json!({ "changed": changed, "session": session.to_json(now) })))
        }
    };
}

transition!(pause, pause);
transition!(resume, resume);
transition!(cancel, cancel);

pub async fn finish(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    body: Option<Json<FinishBody>>,
) -> Result<Json<Value>, ApiError> {
    let now = Utc::now();
    let body = body.map(|Json(body)| body).unwrap_or_default();
    let record = Record::new(
        body.outcome.as_deref(),
        body.note.as_deref(),
        body.next_step.as_deref(),
    )?;
    let (session, changed) = service(&state).finish(Some(&id), record, now)?;
    Ok(Json(
        json!({ "changed": changed, "session": session.to_json(now) }),
    ))
}

pub async fn get_preferences(
    State(state): State<SharedState>,
) -> Result<Json<FocusPreferences>, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    Ok(Json(load_preferences(&conn)))
}

pub async fn update_preferences(
    State(state): State<SharedState>,
    Json(preferences): Json<FocusPreferences>,
) -> Result<Json<FocusPreferences>, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    save_preferences(&conn, &preferences)?;
    Ok(Json(preferences))
}
