use lumard_language::{tr, trf};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use crate::server::routes_tasks::{Task, VALID_PRIORITIES};
use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};
use crate::util::{new_id, now};

const LIST_DEFAULT_LIMIT: i64 = 20;
const LIST_MAX_LIMIT: i64 = 50;
const LIST_DETAILS_MAX_CHARS: usize = 500;

/// The user's own flat task list (`tasks`, source `lumard`) — not the ClickUp
/// one, which is read through the `clickup.*` tools.
pub struct TaskListTool {
    pub db: Arc<Mutex<Connection>>,
}
pub struct TaskCreateTool {
    pub db: Arc<Mutex<Connection>>,
}
pub struct TaskUpdateTool {
    pub db: Arc<Mutex<Connection>>,
}

fn invalid(message: &str) -> ToolOutcome {
    ToolOutcome::err(
        "INVALID_INPUT",
        message,
        tr("Entrada inválida", "Invalid input"),
    )
}

fn unavailable() -> ToolOutcome {
    ToolOutcome::err(
        "DATABASE_UNAVAILABLE",
        tr("Banco de dados indisponível.", "Database unavailable."),
        tr("Banco indisponível", "Database unavailable"),
    )
}

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        format!("{}…", text.chars().take(max - 1).collect::<String>())
    } else {
        text.to_string()
    }
}

fn validated_title(value: &Value) -> Result<String, ToolOutcome> {
    let title = value.as_str().unwrap_or("").trim().to_string();
    if title.is_empty() || title.chars().count() > 180 {
        return Err(invalid(tr(
            "title deve ter entre 1 e 180 caracteres",
            "title must have between 1 and 180 characters",
        )));
    }
    Ok(title)
}

fn validated_details(value: &Value) -> Result<Option<String>, ToolOutcome> {
    if value.is_null() {
        return Ok(None);
    }
    let Some(details) = value.as_str() else {
        return Err(invalid(tr(
            "details deve ser texto",
            "details must be text",
        )));
    };
    let details = details.trim();
    if details.chars().count() > 4_000 {
        return Err(invalid(tr(
            "details deve ter no máximo 4000 caracteres",
            "details must have at most 4000 characters",
        )));
    }
    Ok((!details.is_empty()).then(|| details.to_string()))
}

fn validated_priority(value: &Value) -> Result<String, ToolOutcome> {
    match value.as_str() {
        Some(priority) if VALID_PRIORITIES.contains(&priority) => Ok(priority.to_string()),
        _ => Err(invalid(tr(
            "priority deve ser low, normal ou high",
            "priority must be low, normal or high",
        ))),
    }
}

#[async_trait]
impl LumardTool for TaskListTool {
    fn name(&self) -> &'static str {
        "task.list"
    }
    fn description(&self) -> &'static str {
        tr(
            "Lista as tarefas pessoais locais do usuário guardadas no Lumard, por status e texto.",
            "Lists the user's local personal tasks stored in Lumard, by status and text.",
        )
    }
    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }
    fn timeout_ms(&self) -> u64 {
        5_000
    }
    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "status": { "type": "string", "enum": ["open", "completed", "all"] },
                "query": { "type": "string", "maxLength": 100 },
                "limit": { "type": "integer", "minimum": 1, "maximum": LIST_MAX_LIMIT }
            },
            "additionalProperties": false
        })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let status = input
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("open");
        if !matches!(status, "open" | "completed" | "all") {
            return invalid(tr(
                "status deve ser open, completed ou all",
                "status must be open, completed or all",
            ));
        }
        let query = input
            .get("query")
            .and_then(Value::as_str)
            .map(|query| query.trim().to_lowercase())
            .filter(|query| !query.is_empty());
        let limit = input
            .get("limit")
            .and_then(Value::as_i64)
            .unwrap_or(LIST_DEFAULT_LIMIT)
            .clamp(1, LIST_MAX_LIMIT);
        let Ok(conn) = self.db.lock() else {
            return unavailable();
        };
        // Text match in Rust, not SQL: SQLite's lower() only folds ASCII, so
        // "RAÇÃO" would never find "ração".
        let tasks = conn
            .prepare(
                "SELECT * FROM tasks WHERE (?1 = 'all' OR status = ?1) ORDER BY updated_at DESC",
            )
            .and_then(|mut statement| {
                statement
                    .query_map(params![status], Task::from_row)?
                    .collect::<rusqlite::Result<Vec<_>>>()
            });
        let Ok(tasks) = tasks else {
            return unavailable();
        };
        let tasks: Vec<Task> = tasks
            .into_iter()
            .filter(|task| {
                query.as_deref().is_none_or(|query| {
                    format!("{} {}", task.title, task.details.as_deref().unwrap_or(""))
                        .to_lowercase()
                        .contains(query)
                })
            })
            .take(limit as usize)
            .map(|mut task| {
                task.details = task
                    .details
                    .as_deref()
                    .map(|details| clip(details, LIST_DETAILS_MAX_CHARS));
                task
            })
            .collect();
        let count = tasks.len();
        ToolOutcome::ok(
            json!({ "tasks": tasks }),
            trf!(
                "{count} tarefa(s) pessoal(is) encontrada(s)",
                "{count} personal task(s) found"
            ),
        )
    }
}

#[async_trait]
impl LumardTool for TaskCreateTool {
    fn name(&self) -> &'static str {
        "task.create"
    }
    fn description(&self) -> &'static str {
        tr(
            "Cria uma tarefa pessoal local na lista do Lumard; exige confirmação do usuário.",
            "Creates a local personal task in the Lumard list; requires the user's confirmation.",
        )
    }
    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }
    fn timeout_ms(&self) -> u64 {
        5_000
    }
    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "title": { "type": "string", "minLength": 1, "maxLength": 180 },
                "details": { "type": "string", "maxLength": 4000 },
                "priority": { "type": "string", "enum": VALID_PRIORITIES },
                "projectId": { "type": "string" }
            },
            "required": ["title"],
            "additionalProperties": false
        })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let title = match validated_title(&input["title"]) {
            Ok(title) => title,
            Err(outcome) => return outcome,
        };
        let details = match validated_details(&input["details"]) {
            Ok(details) => details,
            Err(outcome) => return outcome,
        };
        let priority = if input["priority"].is_null() {
            "normal".to_string()
        } else {
            match validated_priority(&input["priority"]) {
                Ok(priority) => priority,
                Err(outcome) => return outcome,
            }
        };
        let project_id = input
            .get("projectId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_string);
        let Ok(conn) = self.db.lock() else {
            return unavailable();
        };
        if let Some(project_id) = &project_id {
            let exists = conn
                .query_row(
                    "SELECT 1 FROM projects WHERE id = ?1",
                    params![project_id],
                    |_| Ok(()),
                )
                .optional();
            if !matches!(exists, Ok(Some(()))) {
                return ToolOutcome::err(
                    "PROJECT_NOT_FOUND",
                    tr("Projeto não encontrado.", "Project not found."),
                    tr("Projeto não encontrado", "Project not found"),
                );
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
            source: "lumard".to_string(),
            external_id: None,
            created_at: timestamp.clone(),
            updated_at: timestamp,
        };
        if conn
            .execute(
                "INSERT INTO tasks (id, title, details, status, priority, project_id, source, external_id, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,NULL,?8,?9)",
                params![task.id, task.title, task.details, task.status, task.priority, task.project_id, task.source, task.created_at, task.updated_at],
            )
            .is_err()
        {
            return unavailable();
        }
        let summary = trf!(
            "Tarefa pessoal criada: {}",
            "Personal task created: {}",
            task.title
        );
        ToolOutcome::ok(json!({ "task": task }), summary)
    }
}

#[async_trait]
impl LumardTool for TaskUpdateTool {
    fn name(&self) -> &'static str {
        "task.update"
    }
    fn description(&self) -> &'static str {
        tr("Atualiza título, detalhes, status (open/completed) ou prioridade de uma tarefa pessoal local do Lumard; exige confirmação do usuário.", "Updates title, details, status (open/completed) or priority of a local personal task in Lumard; requires the user's confirmation.")
    }
    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }
    fn timeout_ms(&self) -> u64 {
        5_000
    }
    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": { "type": "string", "minLength": 1 },
                "title": { "type": "string", "minLength": 1, "maxLength": 180 },
                "details": { "type": ["string", "null"], "maxLength": 4000 },
                "status": { "type": "string", "enum": ["open", "completed"] },
                "priority": { "type": "string", "enum": VALID_PRIORITIES }
            },
            "required": ["id"],
            "additionalProperties": false
        })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let id = input.get("id").and_then(Value::as_str).unwrap_or("").trim();
        if id.is_empty() {
            return invalid(tr("id é obrigatório", "id is required"));
        }
        let has = |field: &str| input.get(field).is_some();
        if !["title", "details", "status", "priority"]
            .iter()
            .any(|field| has(field))
        {
            return invalid(tr("nenhum campo para atualizar", "no field to update"));
        }
        let Ok(conn) = self.db.lock() else {
            return unavailable();
        };
        let Ok(current) = conn
            .query_row(
                "SELECT * FROM tasks WHERE id = ?1",
                params![id],
                Task::from_row,
            )
            .optional()
        else {
            return unavailable();
        };
        let Some(mut task) = current else {
            return ToolOutcome::err(
                "TASK_NOT_FOUND",
                tr("Tarefa não encontrada.", "Task not found."),
                tr("Tarefa não encontrada", "Task not found"),
            );
        };
        if task.source != "lumard" {
            return ToolOutcome::err(
                "TASK_NOT_LOCAL",
                tr("Essa tarefa foi sincronizada de uma integração externa; altere-a na origem, não pela lista pessoal do Lumard.", "That task was synced from an external integration; change it at the source, not through Lumard's personal list."),
                tr("Tarefa não é local", "Task is not local"),
            );
        }
        if has("title") {
            match validated_title(&input["title"]) {
                Ok(title) => task.title = title,
                Err(outcome) => return outcome,
            }
        }
        if has("details") {
            match validated_details(&input["details"]) {
                Ok(details) => task.details = details,
                Err(outcome) => return outcome,
            }
        }
        if has("status") {
            match input["status"].as_str() {
                Some(status @ ("open" | "completed")) => task.status = status.to_string(),
                _ => {
                    return invalid(tr(
                        "status deve ser open ou completed",
                        "status must be open or completed",
                    ))
                }
            }
        }
        if has("priority") {
            match validated_priority(&input["priority"]) {
                Ok(priority) => task.priority = priority,
                Err(outcome) => return outcome,
            }
        }
        task.updated_at = now();
        if conn
            .execute(
                "UPDATE tasks SET title=?1, details=?2, status=?3, priority=?4, updated_at=?5 WHERE id=?6",
                params![task.title, task.details, task.status, task.priority, task.updated_at, task.id],
            )
            .is_err()
        {
            return unavailable();
        }
        let summary = trf!(
            "Tarefa pessoal atualizada: {}",
            "Personal task updated: {}",
            task.title
        );
        ToolOutcome::ok(json!({ "task": task }), summary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Arc<Mutex<Connection>> {
        let dir = tempfile::tempdir().expect("tempdir");
        let conn = crate::db::open(&dir.path().join("lumard.db")).expect("open db");
        std::mem::forget(dir);
        Arc::new(Mutex::new(conn))
    }

    fn ctx() -> ToolContext {
        ToolContext {
            correlation_id: "test".to_string(),
            local_control: false,
            tainted: false,
        }
    }

    fn ok_data(outcome: ToolOutcome) -> Value {
        match outcome {
            ToolOutcome::Ok { data, .. } => data,
            ToolOutcome::Err { code, message, .. } => panic!("{code}: {message}"),
        }
    }

    fn err_code(outcome: ToolOutcome) -> &'static str {
        match outcome {
            ToolOutcome::Err { code, .. } => code,
            ToolOutcome::Ok { .. } => panic!("expected an error"),
        }
    }

    #[test]
    fn write_tools_go_through_confirmation_not_local_control() {
        let db = db();
        let create = TaskCreateTool { db: db.clone() };
        let update = TaskUpdateTool { db: db.clone() };
        let list = TaskListTool { db };
        assert_eq!(create.risk(), RiskLevel::Write);
        assert_eq!(update.risk(), RiskLevel::Write);
        assert!(!create.requires_local_control());
        assert!(!update.requires_local_control());
        assert_eq!(list.risk(), RiskLevel::Read);
    }

    #[tokio::test]
    async fn creates_lists_and_completes_a_personal_task() {
        let db = db();
        let created = ok_data(
            TaskCreateTool { db: db.clone() }
                .execute(
                    &ctx(),
                    json!({ "title": "  Comprar ração  ", "priority": "high" }),
                )
                .await,
        );
        assert_eq!(created["task"]["title"], "Comprar ração");
        assert_eq!(created["task"]["source"], "lumard");
        let id = created["task"]["id"].as_str().unwrap().to_string();

        let listed = ok_data(
            TaskListTool { db: db.clone() }
                .execute(&ctx(), json!({ "query": "RAÇÃO" }))
                .await,
        );
        assert_eq!(listed["tasks"].as_array().unwrap().len(), 1);

        let updated = ok_data(
            TaskUpdateTool { db: db.clone() }
                .execute(&ctx(), json!({ "id": id, "status": "completed" }))
                .await,
        );
        assert_eq!(updated["task"]["status"], "completed");

        let open = ok_data(TaskListTool { db }.execute(&ctx(), json!({})).await);
        assert!(open["tasks"].as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn refuses_to_edit_a_task_synced_from_an_integration() {
        let db = db();
        db.lock()
            .unwrap()
            .execute(
                "INSERT INTO tasks (id, title, status, priority, source, external_id, created_at, updated_at) VALUES ('r1', 'Card', 'open', 'normal', 'clickup', 'X-1', '2026-10-08T00:00:00+00:00', '2026-10-08T00:00:00+00:00')",
                [],
            )
            .unwrap();
        let outcome = TaskUpdateTool { db }
            .execute(&ctx(), json!({ "id": "r1", "status": "completed" }))
            .await;
        assert_eq!(err_code(outcome), "TASK_NOT_LOCAL");
    }

    #[tokio::test]
    async fn validates_input_like_the_tasks_route() {
        let db = db();
        let create = TaskCreateTool { db: db.clone() };
        assert_eq!(
            err_code(create.execute(&ctx(), json!({ "title": "  " })).await),
            "INVALID_INPUT"
        );
        assert_eq!(
            err_code(
                create
                    .execute(&ctx(), json!({ "title": "x", "priority": "urgent" }))
                    .await
            ),
            "INVALID_INPUT"
        );
        assert_eq!(
            err_code(
                create
                    .execute(&ctx(), json!({ "title": "x", "projectId": "nope" }))
                    .await
            ),
            "PROJECT_NOT_FOUND"
        );
        assert_eq!(
            err_code(
                TaskUpdateTool { db }
                    .execute(&ctx(), json!({ "id": "x" }))
                    .await
            ),
            "INVALID_INPUT"
        );
    }
}
