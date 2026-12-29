use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::Utc;
use lumard_language::{tr, trf};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

use super::error::ApiError;
use super::routes_tools::execute_audited_tool_for_job;
use super::{publish_event, SharedState};
use crate::events::bus::LumardEvent;
use crate::jobs::{tool_request, value_from_row, JOB_STATUSES};
use crate::security::redaction::redact_sensitive_value;
use crate::tool_sdk::{RiskLevel, ToolOutcome};
use crate::util::{new_id, now};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateJobInput {
    pub r#type: Option<String>,
    pub channel: Option<String>,
    pub project_id: Option<String>,
    pub requested_by: Option<String>,
    pub input: Value,
}
#[derive(Debug, Deserialize, Default)]
pub struct ListJobsQuery {
    pub status: Option<String>,
    pub limit: Option<i64>,
}

fn row(state: &SharedState, id: &str) -> Result<Option<Value>, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let mut statement = conn.prepare("SELECT id,type,status,channel,project_id,requested_by,input_json,result_json,error_json,started_at,finished_at,cancelled_at,created_at,updated_at FROM jobs WHERE id=?1")?;
    Ok(statement.query_row([id], value_from_row).optional()?)
}

pub async fn list(
    State(state): State<SharedState>,
    Query(query): Query<ListJobsQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let status = query
        .status
        .filter(|value| JOB_STATUSES.contains(&value.as_str()));
    let conn = state.db.lock().expect("db mutex poisoned");
    let mut statement = conn.prepare("SELECT id,type,status,channel,project_id,requested_by,input_json,result_json,error_json,started_at,finished_at,cancelled_at,created_at,updated_at FROM jobs WHERE (?1 IS NULL OR status=?1) ORDER BY created_at DESC LIMIT ?2")?;
    let jobs = statement
        .query_map(params![status, limit], value_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(jobs))
}

pub async fn get(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    row(&state, &id)?.map(Json).ok_or_else(|| {
        ApiError::not_found("JOB_NOT_FOUND", tr("Job não encontrado.", "Job not found."))
    })
}

pub async fn create(
    State(state): State<SharedState>,
    Json(input): Json<CreateJobInput>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let job_type = input.r#type.unwrap_or_else(|| "tool".to_string());
    if job_type != "tool" {
        return Err(ApiError::bad_request(
            "JOB_TYPE_UNSUPPORTED",
            tr(
                "Apenas jobs de ferramenta são suportados nesta etapa.",
                "Only tool jobs are supported at this stage.",
            ),
        ));
    }
    let channel = input.channel.unwrap_or_else(|| "desktop".to_string());
    if !["desktop", "voice", "cli"].contains(&channel.as_str()) {
        return Err(ApiError::invalid_request(tr(
            "channel inválido",
            "invalid channel",
        )));
    }
    let requested_by = input.requested_by.unwrap_or_else(|| "user".to_string());
    let Some((tool_name, arguments)) = tool_request(&input.input) else {
        return Err(ApiError::invalid_request(tr(
            "input deve informar toolName e arguments",
            "input must have toolName and arguments",
        )));
    };
    let Some(tool) = state.tools.get(&tool_name) else {
        return Err(ApiError::not_found(
            "TOOL_NOT_FOUND",
            tr("Ferramenta não encontrada.", "Tool not found."),
        ));
    };
    if tool.risk() != RiskLevel::Read {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "JOB_REQUIRES_CONFIRMATION",
            tr("Jobs só executam ferramentas de leitura; ações de escrita passam pela confirmação.", "Jobs only run read tools; write actions go through confirmation."),
        ));
    }
    let timestamp = now();
    let id = new_id();
    let job_input =
        json!({ "toolName": tool_name, "arguments": redact_sensitive_value(&arguments) });
    {
        let conn = state.db.lock().expect("db mutex poisoned");
        conn.execute("INSERT INTO jobs (id,type,status,channel,project_id,requested_by,input_json,result_json,error_json,started_at,finished_at,cancelled_at,created_at,updated_at) VALUES (?1,'tool','queued',?2,?3,?4,?5,NULL,NULL,NULL,NULL,NULL,?6,?6)", params![id, channel, input.project_id, requested_by, job_input.to_string(), timestamp])?;
    }
    publish_event(
        &state,
        LumardEvent::new(
            "system.notification",
            None,
            json!({ "message": trf!("Job criado: {id}", "Job created: {id}"), "jobId": id, "status": "queued" }),
        ),
    );
    let response = row(&state, &id)?.ok_or_else(|| {
        ApiError::internal(tr(
            "Job criado mas não pôde ser lido.",
            "Job created but it could not be read.",
        ))
    })?;
    let worker_state = state.clone();
    let worker_id = id.clone();
    tokio::spawn(async move {
        run_job(worker_state, worker_id, tool_name, arguments).await;
    });
    Ok((StatusCode::ACCEPTED, Json(response)))
}

pub async fn cancel(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let current = row(&state, &id)?.ok_or_else(|| {
        ApiError::not_found("JOB_NOT_FOUND", tr("Job não encontrado.", "Job not found."))
    })?;
    let status = current.get("status").and_then(Value::as_str).unwrap_or("");
    if !["queued", "running"].contains(&status) {
        return Err(ApiError::conflict(
            "JOB_NOT_CANCELLABLE",
            tr("Este job já terminou.", "This job already ended."),
        ));
    }
    let timestamp = now();
    {
        let conn = state.db.lock().expect("db mutex poisoned");
        conn.execute(
            "UPDATE jobs SET status='cancelled', cancelled_at=?1, finished_at=?1, updated_at=?1 WHERE id=?2",
            params![timestamp, id],
        )?;
    }
    publish_event(
        &state,
        LumardEvent::new(
            "system.notification",
            None,
            json!({ "message": trf!("Job cancelado: {id}", "Job cancelled: {id}"), "jobId": id, "status": "cancelled" }),
        ),
    );
    Ok(Json(row(&state, &id)?.unwrap_or(current)))
}

async fn run_job(state: SharedState, id: String, tool_name: String, arguments: Value) {
    if !mark_running(&state, &id) {
        return;
    }
    if state
        .tools
        .get(&tool_name)
        .is_none_or(|tool| tool.risk() != RiskLevel::Read)
    {
        finish_job(
            &state,
            &id,
            "failed",
            None,
            Some(json!({ "code": "JOB_REQUIRES_READ_TOOL", "message": tr("O job não pode executar esta ferramenta.", "The job cannot run this tool.") }).to_string()),
        );
        return;
    }
    let result = execute_audited_tool_for_job(&state, &tool_name, arguments, &id).await;
    let (status, result_json, error_json) = match result {
        Some((_call_id, ToolOutcome::Ok { data, summary })) => (
            "completed",
            Some(json!({ "data": data, "summary": summary }).to_string()),
            None,
        ),
        Some((
            _call_id,
            ToolOutcome::Err {
                code,
                message,
                summary,
            },
        )) => (
            "failed",
            None,
            Some(json!({ "code": code, "message": message, "summary": summary }).to_string()),
        ),
        None => (
            "failed",
            None,
            Some(
                json!({ "code": "TOOL_NOT_FOUND", "message": tr("Ferramenta não encontrada.", "Tool not found.") })
                    .to_string(),
            ),
        ),
    };
    finish_job(&state, &id, status, result_json, error_json);
}

fn finish_job(
    state: &SharedState,
    id: &str,
    status: &str,
    result_json: Option<String>,
    error_json: Option<String>,
) -> bool {
    let timestamp = now();
    let changed = state
        .db
        .lock()
        .ok()
        .and_then(|conn| {
            conn.execute(
                "UPDATE jobs SET status=?1,result_json=?2,error_json=?3,finished_at=?4,updated_at=?4 WHERE id=?5 AND status IN ('queued','running')",
                params![status, result_json, error_json, timestamp, id],
            )
            .ok()
        })
        .unwrap_or(0);
    if changed == 0 {
        return false;
    }
    publish_event(
        state,
        LumardEvent::new(
            "system.notification",
            None,
            json!({ "message": trf!("Job finalizado: {id}", "Job finished: {id}"), "jobId": id, "status": status }),
        ),
    );
    true
}

pub fn resume_pending_jobs(state: SharedState) {
    let timestamp = now();
    let pending = {
        let Ok(conn) = state.db.lock() else {
            return;
        };
        let _ = conn.execute(
            "UPDATE jobs SET status='queued', started_at=NULL, finished_at=NULL, cancelled_at=NULL, updated_at=?1 WHERE status='running'",
            params![timestamp],
        );
        let Ok(mut statement) =
            conn.prepare("SELECT id,input_json FROM jobs WHERE status='queued'")
        else {
            return;
        };
        statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .ok()
            .map(|rows| rows.filter_map(Result::ok).collect::<Vec<_>>())
            .unwrap_or_default()
    };
    for (id, input_json) in pending {
        let Some((tool_name, arguments)) = serde_json::from_str::<Value>(&input_json)
            .ok()
            .and_then(|input| tool_request(&input))
        else {
            finish_job(
                &state,
                &id,
                "failed",
                None,
                Some(
                    json!({ "code": "JOB_INPUT_INVALID", "message": tr("Input do job inválido.", "Invalid job input.") })
                        .to_string(),
                ),
            );
            continue;
        };
        let worker_state = state.clone();
        tokio::spawn(async move {
            run_job(worker_state, id, tool_name, arguments).await;
        });
    }
}

fn mark_running(state: &SharedState, id: &str) -> bool {
    let Ok(conn) = state.db.lock() else {
        return false;
    };
    let changed = conn.execute("UPDATE jobs SET status='running',started_at=?1,updated_at=?1 WHERE id=?2 AND status='queued'", params![Utc::now().to_rfc3339(), id]).unwrap_or(0);
    changed > 0
}
