use axum::extract::{Path, State};
use axum::Json;
use lumard_language::{tr, trf};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::events::bus::LumardEvent;
use crate::util::{new_id, now};

use super::error::ApiError;
use super::serde_util::deserialize_double_option;
use super::{publish_event, SharedState};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub title: String,
    pub details: Option<String>,
    pub status: String,
    pub priority: String,
    pub project_id: Option<String>,
    pub source: String,
    pub external_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl Task {
    pub(crate) fn from_row(row: &rusqlite::Row) -> rusqlite::Result<Task> {
        Ok(Task {
            id: row.get("id")?,
            title: row.get("title")?,
            details: row.get("details")?,
            status: row.get("status")?,
            priority: row.get("priority")?,
            project_id: row.get("project_id")?,
            source: row.get("source")?,
            external_id: row.get("external_id")?,
            created_at: row.get("created_at")?,
            updated_at: row.get("updated_at")?,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateTaskInput {
    pub title: String,
    #[serde(default)]
    pub details: Option<String>,
    #[serde(default)]
    pub priority: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub external_id: Option<String>,
}

pub(crate) const VALID_PRIORITIES: [&str; 3] = ["low", "normal", "high"];
const VALID_SOURCES: [&str; 2] = ["lumard", "clickup"];

struct ValidatedCreateTask {
    title: String,
    details: Option<String>,
    priority: String,
    project_id: Option<String>,
    source: String,
    external_id: Option<String>,
}

/// Mirrors createTaskInputSchema: trims strings, enforces length limits, and
/// defaults priority/source the same way zod's `.default(...)` does.
fn validate_create(input: CreateTaskInput) -> Result<ValidatedCreateTask, ApiError> {
    let title = input.title.trim().to_string();
    if title.is_empty() || title.chars().count() > 180 {
        return Err(ApiError::invalid_request(tr(
            "title deve ter entre 1 e 180 caracteres",
            "title must have between 1 and 180 characters",
        )));
    }
    let details = match input.details.map(|value| value.trim().to_string()) {
        Some(value) if value.is_empty() => None,
        Some(value) if value.chars().count() > 4_000 => {
            return Err(ApiError::invalid_request(tr(
                "details deve ter no máximo 4000 caracteres",
                "details must have at most 4000 characters",
            )))
        }
        other => other,
    };
    let priority = input.priority.unwrap_or_else(|| "normal".to_string());
    if !VALID_PRIORITIES.contains(&priority.as_str()) {
        return Err(ApiError::invalid_request(tr(
            "priority inválida",
            "invalid priority",
        )));
    }
    let project_id = input.project_id.filter(|v| !v.trim().is_empty());
    let source = input.source.unwrap_or_else(|| "lumard".to_string());
    if !VALID_SOURCES.contains(&source.as_str()) {
        return Err(ApiError::invalid_request(tr(
            "source inválida",
            "invalid source",
        )));
    }
    let external_id = input.external_id.filter(|v| !v.trim().is_empty());
    if let Some(ref value) = external_id {
        if value.chars().count() > 200 {
            return Err(ApiError::invalid_request(tr(
                "externalId deve ter no máximo 200 caracteres",
                "externalId must have at most 200 characters",
            )));
        }
    }
    Ok(ValidatedCreateTask {
        title,
        details,
        priority,
        project_id,
        source,
        external_id,
    })
}

pub async fn list_tasks(State(state): State<SharedState>) -> Result<Json<Vec<Task>>, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let mut stmt = conn.prepare("SELECT * FROM tasks ORDER BY updated_at DESC")?;
    let tasks = stmt
        .query_map([], Task::from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(tasks))
}

pub async fn create_task(
    State(state): State<SharedState>,
    Json(input): Json<CreateTaskInput>,
) -> Result<(axum::http::StatusCode, Json<Task>), ApiError> {
    let ValidatedCreateTask {
        title,
        details,
        priority,
        project_id,
        source,
        external_id,
    } = validate_create(input)?;

    {
        let conn = state.db.lock().expect("db mutex poisoned");
        if let Some(ref pid) = project_id {
            let exists: Option<String> = conn
                .query_row(
                    "SELECT id FROM projects WHERE id = ?1",
                    params![pid],
                    |row| row.get(0),
                )
                .optional()?;
            if exists.is_none() {
                return Err(ApiError::not_found(
                    "PROJECT_NOT_FOUND",
                    tr("Projeto não encontrado.", "Project not found."),
                ));
            }
        }
        if let Some(ref ext_id) = external_id {
            let clash: Option<String> = conn
                .query_row(
                    "SELECT id FROM tasks WHERE external_id = ?1 AND source = ?2",
                    params![ext_id, source],
                    |row| row.get(0),
                )
                .optional()?;
            if clash.is_some() {
                return Err(ApiError::conflict(
                    "TASK_EXTERNAL_ID_ALREADY_REGISTERED",
                    tr(
                        "Já existe uma tarefa registrada com essa origem e external ID.",
                        "There is already a task registered with this source and external ID.",
                    ),
                ));
            }
        }
    }

    let timestamp = now();
    let task = Task {
        id: new_id(),
        title,
        details,
        status: "open".to_string(),
        priority,
        project_id,
        source,
        external_id,
        created_at: timestamp.clone(),
        updated_at: timestamp.clone(),
    };

    {
        let conn = state.db.lock().expect("db mutex poisoned");
        conn.execute(
            "INSERT INTO tasks (id, title, details, status, priority, project_id, source, external_id, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![task.id, task.title, task.details, task.status, task.priority, task.project_id, task.source, task.external_id, task.created_at, task.updated_at],
        )?;
    }

    publish_event(
        &state,
        LumardEvent::new(
            "system.notification",
            None,
            json!({ "message": trf!("Tarefa criada: {}", "Task created: {}", task.title) }),
        ),
    );
    Ok((axum::http::StatusCode::CREATED, Json(task)))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateTaskInput {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub details: Option<Option<String>>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub priority: Option<String>,
}

pub async fn update_task(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(input): Json<UpdateTaskInput>,
) -> Result<Json<Task>, ApiError> {
    if input.title.is_none()
        && input.details.is_none()
        && input.status.is_none()
        && input.priority.is_none()
    {
        return Err(ApiError::invalid_request(tr(
            "nenhum campo para atualizar",
            "no field to update",
        )));
    }
    if let Some(ref title) = input.title {
        let trimmed = title.trim();
        if trimmed.is_empty() || trimmed.chars().count() > 180 {
            return Err(ApiError::invalid_request(tr(
                "title deve ter entre 1 e 180 caracteres",
                "title must have between 1 and 180 characters",
            )));
        }
    }
    if let Some(ref status) = input.status {
        if status != "open" && status != "completed" {
            return Err(ApiError::invalid_request(tr(
                "status inválido",
                "invalid status",
            )));
        }
    }
    if let Some(ref priority) = input.priority {
        if !VALID_PRIORITIES.contains(&priority.as_str()) {
            return Err(ApiError::invalid_request(tr(
                "priority inválida",
                "invalid priority",
            )));
        }
    }

    let conn = state.db.lock().expect("db mutex poisoned");
    let mut current = conn
        .query_row(
            "SELECT * FROM tasks WHERE id = ?1",
            params![id],
            Task::from_row,
        )
        .optional()?
        .ok_or_else(|| {
            ApiError::not_found(
                "TASK_NOT_FOUND",
                tr("Tarefa não encontrada.", "Task not found."),
            )
        })?;

    if let Some(title) = input.title {
        current.title = title.trim().to_string();
    }
    if let Some(details) = input.details {
        current.details = details.map(|value| value.trim().to_string());
    }
    if let Some(status) = input.status {
        current.status = status;
    }
    if let Some(priority) = input.priority {
        current.priority = priority;
    }
    current.updated_at = now();

    conn.execute(
        "UPDATE tasks SET title=?1, details=?2, status=?3, priority=?4, updated_at=?5 WHERE id=?6",
        params![
            current.title,
            current.details,
            current.status,
            current.priority,
            current.updated_at,
            current.id
        ],
    )?;
    drop(conn);

    publish_event(
        &state,
        LumardEvent::new(
            "system.notification",
            None,
            json!({ "message": trf!("Tarefa atualizada: {}", "Task updated: {}", current.title) }),
        ),
    );
    Ok(Json(current))
}

pub async fn delete_task(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<axum::http::StatusCode, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let title: Option<String> = conn
        .query_row(
            "SELECT title FROM tasks WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()?;
    let title = title.ok_or_else(|| {
        ApiError::not_found(
            "TASK_NOT_FOUND",
            tr("Tarefa não encontrada.", "Task not found."),
        )
    })?;
    conn.execute("DELETE FROM tasks WHERE id = ?1", params![id])?;
    drop(conn);

    publish_event(
        &state,
        LumardEvent::new(
            "system.notification",
            None,
            json!({ "message": trf!("Tarefa removida: {}", "Task removed: {}", title) }),
        ),
    );
    Ok(axum::http::StatusCode::NO_CONTENT)
}
