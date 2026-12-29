use axum::extract::{Path, State};
use axum::Json;
use lumard_language::{tr, trf};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::events::bus::LumardEvent;
use crate::util::{new_id, now};

use super::error::ApiError;
use super::serde_util::deserialize_double_option;
use super::{publish_event, SharedState};

/// Mirrors contracts' routineEventTriggerSchema — the curated subset of
/// LumardEvent kinds a routine may react to. Keep the two in sync.
pub(crate) const ALLOWED_EVENT_TRIGGERS: [&str; 8] = [
    "tool.failed",
    "system.notification",
    "project.changed",
    "project.file_changed",
    "project.commit_created",
    "terminal.opened",
    "ollama.pull.failed",
    "ollama.model.deleted",
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Routine {
    pub id: String,
    pub name: String,
    pub prompt: String,
    pub enabled: bool,
    pub daily_at: Option<String>,
    pub event_trigger: Option<String>,
    pub last_run_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl Routine {
    pub(crate) fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Routine {
            id: row.get("id")?,
            name: row.get("name")?,
            prompt: row.get("prompt")?,
            enabled: row.get("enabled")?,
            daily_at: row.get("daily_at")?,
            event_trigger: row.get("event_trigger")?,
            last_run_at: row.get("last_run_at")?,
            created_at: row.get("created_at")?,
            updated_at: row.get("updated_at")?,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateRoutineInput {
    pub name: String,
    pub prompt: String,
    #[serde(default)]
    pub daily_at: Option<String>,
    #[serde(default)]
    pub event_trigger: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateRoutineInput {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub daily_at: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub event_trigger: Option<Option<String>>,
}

/// `routines.daily_at` drives routines_scheduler's "run once a day at this
/// local time" check — keep this in sync with contracts' dailyAtSchema.
fn valid_daily_at(value: &str) -> bool {
    let Some((hours, minutes)) = value.split_once(':') else {
        return false;
    };
    hours.len() == 2
        && minutes.len() == 2
        && hours.parse::<u32>().is_ok_and(|value| value <= 23)
        && minutes.parse::<u32>().is_ok_and(|value| value <= 59)
}

fn valid_event_trigger(value: &str) -> bool {
    ALLOWED_EVENT_TRIGGERS.contains(&value)
}

pub async fn list_routines(
    State(state): State<SharedState>,
) -> Result<Json<Vec<Routine>>, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let mut stmt = conn.prepare("SELECT * FROM routines ORDER BY updated_at DESC")?;
    let routines = stmt
        .query_map([], Routine::from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(routines))
}

pub async fn create_routine(
    State(state): State<SharedState>,
    Json(input): Json<CreateRoutineInput>,
) -> Result<(axum::http::StatusCode, Json<Routine>), ApiError> {
    let name = input.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(ApiError::invalid_request(tr(
            "name deve ter entre 1 e 100 caracteres",
            "name must have between 1 and 100 characters",
        )));
    }
    let prompt = input.prompt.trim().to_string();
    if prompt.is_empty() || prompt.chars().count() > 8_000 {
        return Err(ApiError::invalid_request(tr(
            "prompt deve ter entre 1 e 8000 caracteres",
            "prompt must have between 1 and 8000 characters",
        )));
    }
    if let Some(ref daily_at) = input.daily_at {
        if !valid_daily_at(daily_at) {
            return Err(ApiError::invalid_request(tr(
                "dailyAt deve estar no formato HH:MM (24h)",
                "dailyAt must be in the HH:MM format (24h)",
            )));
        }
    }
    if let Some(ref event_trigger) = input.event_trigger {
        if !valid_event_trigger(event_trigger) {
            return Err(ApiError::invalid_request(tr(
                "eventTrigger deve ser um dos tipos de evento permitidos",
                "eventTrigger must be one of the allowed event types",
            )));
        }
    }

    let timestamp = now();
    let routine = Routine {
        id: new_id(),
        name,
        prompt,
        enabled: true,
        daily_at: input.daily_at,
        event_trigger: input.event_trigger,
        last_run_at: None,
        created_at: timestamp.clone(),
        updated_at: timestamp,
    };

    {
        let conn = state.db.lock().expect("db mutex poisoned");
        conn.execute(
            "INSERT INTO routines (id, name, prompt, enabled, daily_at, event_trigger, last_run_at, session_id, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?6,NULL,NULL,?7,?7)",
            params![routine.id, routine.name, routine.prompt, routine.enabled, routine.daily_at, routine.event_trigger, routine.created_at],
        )?;
    }

    publish_event(
        &state,
        LumardEvent::new(
            "system.notification",
            None,
            json!({ "message": trf!("Rotina guardada: {}", "Routine saved: {}", routine.name) }),
        ),
    );
    Ok((axum::http::StatusCode::CREATED, Json(routine)))
}

pub async fn update_routine(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(input): Json<UpdateRoutineInput>,
) -> Result<Json<Routine>, ApiError> {
    if input.enabled.is_none() && input.daily_at.is_none() && input.event_trigger.is_none() {
        return Err(ApiError::invalid_request(tr(
            "nenhum campo para atualizar",
            "no field to update",
        )));
    }
    if let Some(Some(ref daily_at)) = input.daily_at {
        if !valid_daily_at(daily_at) {
            return Err(ApiError::invalid_request(tr(
                "dailyAt deve estar no formato HH:MM (24h)",
                "dailyAt must be in the HH:MM format (24h)",
            )));
        }
    }
    if let Some(Some(ref event_trigger)) = input.event_trigger {
        if !valid_event_trigger(event_trigger) {
            return Err(ApiError::invalid_request(tr(
                "eventTrigger deve ser um dos tipos de evento permitidos",
                "eventTrigger must be one of the allowed event types",
            )));
        }
    }

    let conn = state.db.lock().expect("db mutex poisoned");
    let mut current = conn
        .query_row(
            "SELECT * FROM routines WHERE id = ?1",
            params![id],
            Routine::from_row,
        )
        .optional()?
        .ok_or_else(|| {
            ApiError::not_found(
                "ROUTINE_NOT_FOUND",
                tr("Rotina não encontrada.", "Routine not found."),
            )
        })?;

    if let Some(enabled) = input.enabled {
        current.enabled = enabled;
    }
    if let Some(daily_at) = input.daily_at {
        current.daily_at = daily_at;
    }
    if let Some(event_trigger) = input.event_trigger {
        current.event_trigger = event_trigger;
    }
    current.updated_at = now();

    conn.execute(
        "UPDATE routines SET enabled=?1, daily_at=?2, event_trigger=?3, updated_at=?4 WHERE id=?5",
        params![
            current.enabled,
            current.daily_at,
            current.event_trigger,
            current.updated_at,
            current.id
        ],
    )?;
    drop(conn);

    Ok(Json(current))
}

pub async fn delete_routine(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<axum::http::StatusCode, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let name: Option<String> = conn
        .query_row(
            "SELECT name FROM routines WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()?;
    let name = name.ok_or_else(|| {
        ApiError::not_found(
            "ROUTINE_NOT_FOUND",
            tr("Rotina não encontrada.", "Routine not found."),
        )
    })?;
    conn.execute("DELETE FROM routines WHERE id = ?1", params![id])?;
    drop(conn);

    publish_event(
        &state,
        LumardEvent::new(
            "system.notification",
            None,
            json!({ "message": trf!("Rotina removida: {}", "Routine removed: {}", name) }),
        ),
    );
    Ok(axum::http::StatusCode::NO_CONTENT)
}
