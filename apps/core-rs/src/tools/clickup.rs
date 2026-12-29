use async_trait::async_trait;
use lumard_language::{tr, trf};
use serde_json::{json, Value};

use std::sync::Arc;

use crate::clickup::{summarize_task, ClickUpClient};
use crate::tool_sdk::{LumardTool, RiskLevel, ToolContext, ToolOutcome, ToolRegistry};

pub fn register_clickup_tools(registry: &mut ToolRegistry, client: Arc<ClickUpClient>) {
    registry.register(Arc::new(ClickUpListTasksTool {
        client: client.clone(),
    }));
    registry.register(Arc::new(ClickUpListListsTool {
        client: client.clone(),
    }));
    registry.register(Arc::new(ClickUpCreateTaskTool {
        client: client.clone(),
    }));
    registry.register(Arc::new(ClickUpUpdateTaskStatusTool { client }));
}

fn request_failed() -> ToolOutcome {
    ToolOutcome::err(
        "CLICKUP_REQUEST_FAILED",
        tr(
            "Não foi possível falar com o ClickUp.",
            "Could not reach ClickUp.",
        ),
        tr("Falha ao consultar o ClickUp.", "Failed to query ClickUp."),
    )
}

fn required_str<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn invalid_input(message: &'static str) -> ToolOutcome {
    ToolOutcome::err(
        "INVALID_TOOL_INPUT",
        message,
        tr("Entrada inválida.", "Invalid input."),
    )
}

pub struct ClickUpListTasksTool {
    pub client: Arc<ClickUpClient>,
}

#[async_trait]
impl LumardTool for ClickUpListTasksTool {
    fn name(&self) -> &'static str {
        "clickup.list_tasks"
    }
    fn description(&self) -> &'static str {
        tr("Lista tarefas abertas do ClickUp. Filtra por nome do espaço e, opcionalmente, só as atribuídas ao usuário.", "Lists open ClickUp tasks. Filters by space name and, optionally, only the ones assigned to the user.")
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }
    fn timeout_ms(&self) -> u64 {
        20_000
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "space": { "type": "string", "maxLength": 80 }, "onlyMine": { "type": "boolean" } }, "additionalProperties": false })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let space = required_str(&input, "space");
        let only_mine = input
            .get("onlyMine")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        match self.client.tasks(space, only_mine).await {
            Ok(tasks) => {
                let tasks: Vec<Value> = tasks.iter().map(summarize_task).collect();
                let summary = trf!(
                    "{} tarefa(s) aberta(s) no ClickUp",
                    "{} open task(s) in ClickUp",
                    tasks.len()
                );
                ToolOutcome::ok(json!({ "tasks": tasks }), summary)
            }
            Err(_) => request_failed(),
        }
    }
}

pub struct ClickUpListListsTool {
    pub client: Arc<ClickUpClient>,
}

#[async_trait]
impl LumardTool for ClickUpListListsTool {
    fn name(&self) -> &'static str {
        "clickup.list_lists"
    }
    fn description(&self) -> &'static str {
        tr("Lista as listas do ClickUp (sprints incluídas) com seus ids, necessários para criar tarefas.", "Lists the ClickUp lists (sprints included) with their ids, needed to create tasks.")
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }
    fn timeout_ms(&self) -> u64 {
        20_000
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "space": { "type": "string", "maxLength": 80 } }, "additionalProperties": false })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        match self.client.lists(required_str(&input, "space")).await {
            Ok(lists) => {
                let summary = trf!(
                    "{} lista(s) no ClickUp",
                    "{} list(s) in ClickUp",
                    lists.len()
                );
                ToolOutcome::ok(json!({ "lists": lists }), summary)
            }
            Err(_) => request_failed(),
        }
    }
}

pub struct ClickUpCreateTaskTool {
    pub client: Arc<ClickUpClient>,
}

#[async_trait]
impl LumardTool for ClickUpCreateTaskTool {
    fn name(&self) -> &'static str {
        "clickup.create_task"
    }
    fn description(&self) -> &'static str {
        tr("Cria uma tarefa em uma lista do ClickUp (use clickup.list_lists para achar o listId); exige confirmação.", "Creates a task in a ClickUp list (use clickup.list_lists to find the listId); requires confirmation.")
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }
    fn timeout_ms(&self) -> u64 {
        20_000
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "listId": { "type": "string" }, "name": { "type": "string", "minLength": 1, "maxLength": 300 }, "description": { "type": "string", "maxLength": 4000 }, "status": { "type": "string", "maxLength": 60 }, "priority": { "type": "string", "enum": ["urgente", "alta", "normal", "baixa"] }, "assignToMe": { "type": "boolean" } }, "required": ["listId", "name"], "additionalProperties": false })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let (Some(list_id), Some(name)) =
            (required_str(&input, "listId"), required_str(&input, "name"))
        else {
            return invalid_input(tr(
                "listId e name são obrigatórios.",
                "listId and name are required.",
            ));
        };
        let assign_to_me = input
            .get("assignToMe")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        match self
            .client
            .create_task(
                list_id,
                name,
                required_str(&input, "description"),
                required_str(&input, "status"),
                required_str(&input, "priority"),
                assign_to_me,
            )
            .await
        {
            Ok(task) => ToolOutcome::ok(
                json!({ "task": summarize_task(&task) }),
                trf!(
                    "Tarefa criada no ClickUp: {name}",
                    "Task created in ClickUp: {name}"
                ),
            ),
            Err(_) => request_failed(),
        }
    }
}

pub struct ClickUpUpdateTaskStatusTool {
    pub client: Arc<ClickUpClient>,
}

#[async_trait]
impl LumardTool for ClickUpUpdateTaskStatusTool {
    fn name(&self) -> &'static str {
        "clickup.update_task_status"
    }
    fn description(&self) -> &'static str {
        tr("Muda o status de uma tarefa do ClickUp (ex.: \"in progress\", \"testes\", \"complete\"); exige confirmação.", "Changes the status of a ClickUp task (e.g. \"in progress\", \"testing\", \"complete\"); requires confirmation.")
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }
    fn timeout_ms(&self) -> u64 {
        20_000
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "taskId": { "type": "string" }, "status": { "type": "string", "minLength": 1, "maxLength": 60 } }, "required": ["taskId", "status"], "additionalProperties": false })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let (Some(task_id), Some(status)) = (
            required_str(&input, "taskId"),
            required_str(&input, "status"),
        ) else {
            return invalid_input(tr(
                "taskId e status são obrigatórios.",
                "taskId and status are required.",
            ));
        };
        match self.client.update_task_status(task_id, status).await {
            Ok(task) => ToolOutcome::ok(
                json!({ "task": summarize_task(&task) }),
                trf!("Tarefa movida para {status}", "Task moved to {status}"),
            ),
            Err(_) => request_failed(),
        }
    }
}
