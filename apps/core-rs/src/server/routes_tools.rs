use lumard_language::tr;
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use rusqlite::params;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::events::bus::LumardEvent;
use crate::security::redaction::{redact_sensitive_text, redact_sensitive_value};
use crate::tool_sdk::{ToolContext, ToolOutcome};
use crate::util::{new_id, now};

use super::error::ApiError;
use super::{publish_event, SharedState};

pub async fn list_tools(
    State(state): State<SharedState>,
) -> Json<Vec<crate::tool_sdk::ToolDescriptor>> {
    Json(state.tools.list())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecuteToolInput {
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub input: Value,
}

/// Inserts a `running` tool_calls row and publishes tool.started before
/// execution, then updates the row and publishes tool.completed/tool.failed —
/// the audit triad for every actual tool execution.
pub(crate) async fn execute_audited_tool(
    state: &SharedState,
    tool_name: &str,
    input: Value,
    session_id: Option<String>,
    confirmation_id: Option<String>,
    tainted: bool,
) -> Option<(String, ToolOutcome)> {
    execute_audited_tool_internal(
        state,
        tool_name,
        input,
        session_id,
        confirmation_id,
        None,
        None,
        tainted,
        None,
    )
    .await
}

pub(crate) async fn execute_audited_tool_for_turn(
    state: &SharedState,
    tool_name: &str,
    mut input: Value,
    session_id: String,
    turn_id: &str,
    tainted: bool,
) -> Option<(String, ToolOutcome)> {
    if tool_name == "notify.alert_user" {
        crate::tools::notify::drop_reserved_delivery(&mut input);
    }
    execute_audited_tool_internal(
        state,
        tool_name,
        input,
        Some(session_id),
        None,
        None,
        None,
        tainted,
        Some(turn_id),
    )
    .await
}

pub(crate) async fn execute_audited_tool_for_channel(
    state: &SharedState,
    tool_name: &str,
    input: Value,
    confirmation_id: Option<String>,
    channel: &str,
) -> Option<(String, ToolOutcome)> {
    execute_audited_tool_internal(
        state,
        tool_name,
        input,
        None,
        confirmation_id,
        None,
        Some(channel),
        false,
        None,
    )
    .await
}

pub(crate) fn channel_for_session(state: &SharedState, session_id: Option<&str>) -> &'static str {
    let Some(session_id) = session_id else {
        return "desktop";
    };
    let Ok(conn) = state.db.lock() else {
        return "desktop";
    };
    match conn.query_row(
        "SELECT channel FROM sessions WHERE id=?1",
        [session_id],
        |row| row.get::<_, String>(0),
    ) {
        Ok(channel) if channel == "telegram" => "telegram",
        _ => "desktop",
    }
}

pub(crate) fn local_control_enabled_for_session(
    state: &SharedState,
    session_id: Option<&str>,
    channel_override: Option<&str>,
) -> bool {
    let global_enabled = state
        .db
        .lock()
        .ok()
        .and_then(|conn| {
            conn.query_row(
                "SELECT value_json FROM settings WHERE key='ui.preferences'",
                [],
                |row| row.get::<_, String>(0),
            )
            .ok()
        })
        .and_then(|value| serde_json::from_str::<Value>(&value).ok())
        .and_then(|value| value.get("localControl").and_then(Value::as_bool))
        .unwrap_or(false);
    if global_enabled {
        return true;
    }

    let channel = channel_override.unwrap_or_else(|| channel_for_session(state, session_id));
    channel == "telegram"
        && state.telegram.configured
        && state.telegram.chat_id.trim().parse::<i64>().is_ok()
}

pub(crate) async fn execute_audited_tool_for_job(
    state: &SharedState,
    tool_name: &str,
    input: Value,
    job_id: &str,
) -> Option<(String, ToolOutcome)> {
    execute_audited_tool_internal(
        state,
        tool_name,
        input,
        None,
        None,
        Some(job_id),
        None,
        false,
        None,
    )
    .await
}

// Shared by the 3 public wrappers above (plain tool-loop execution,
// confirmation-engine execution, job execution), each of which only ever
// fills in a few of these — a params struct would just rename the same
// positional `None`s without cutting any of them.
#[allow(clippy::too_many_arguments)]
async fn execute_audited_tool_internal(
    state: &SharedState,
    tool_name: &str,
    input: Value,
    session_id: Option<String>,
    confirmation_id: Option<String>,
    job_id: Option<&str>,
    channel_override: Option<&str>,
    tainted: bool,
    turn_id: Option<&str>,
) -> Option<(String, ToolOutcome)> {
    let tool = state.tools.get(tool_name)?;

    let tool_call_id = new_id();
    let redacted_input = redact_sensitive_value(&input);
    let started_at = now();
    let channel = channel_override.unwrap_or(channel_for_session(state, session_id.as_deref()));
    {
        let conn = state.db.lock().expect("db mutex poisoned");
        let _ = conn.execute(
            "INSERT INTO tool_calls (id, job_id, session_id, turn_id, tool_name, risk, channel, input_redacted_json, output_summary, status, confirmation_id, started_at, finished_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, 'running', ?9, ?10, NULL)",
            params![tool_call_id, job_id, session_id, turn_id, tool.name(), tool.risk().as_str(), channel, redacted_input.to_string(), confirmation_id, started_at],
        );
    }
    let mut started_payload =
        json!({ "toolCallId": tool_call_id, "tool": tool.name(), "risk": tool.risk().as_str() });
    if let Some(job_id) = job_id {
        started_payload["jobId"] = json!(job_id);
    }
    publish_event(
        state,
        LumardEvent::new("tool.started", session_id.clone(), started_payload),
    );

    let ctx = ToolContext {
        correlation_id: tool_call_id.clone(),
        local_control: local_control_enabled_for_session(
            state,
            session_id.as_deref(),
            channel_override,
        ),
        tainted,
    };
    let outcome = match tokio::time::timeout(
        Duration::from_millis(tool.timeout_ms()),
        tool.execute(&ctx, input),
    )
    .await
    {
        Ok(outcome) => outcome,
        Err(_) => ToolOutcome::err(
            "TOOL_TIMEOUT",
            tr(
                "A ferramenta excedeu o tempo limite.",
                "The tool went over the time limit.",
            ),
            tr("Tempo limite excedido.", "Time limit exceeded."),
        ),
    };

    if matches!(
        tool.name(),
        "agent.open_project" | "agent.open_diagnostics" | "agent.delegate"
    ) {
        if let ToolOutcome::Ok { data, .. } = &outcome {
            if let Some(terminal_id) = data.get("terminalId").and_then(Value::as_str) {
                let title = format!(
                    "{} · {}",
                    data.get("agent")
                        .and_then(Value::as_str)
                        .unwrap_or(tr("agente", "agent")),
                    data.get("project")
                        .or_else(|| data.get("projectName"))
                        .and_then(Value::as_str)
                        .unwrap_or(tr("projeto", "project"))
                );
                crate::agent_watch::watch(
                    state.clone(),
                    session_id.clone(),
                    terminal_id.to_string(),
                    title,
                );
            }
        }
    }

    let (status, output_summary, event_type, event_payload) = match &outcome {
        ToolOutcome::Ok { data, summary } => {
            let redacted_data = redact_sensitive_value(data);
            (
                "completed",
                summary.clone(),
                "tool.completed",
                json!({ "toolCallId": tool_call_id, "tool": tool.name(), "risk": tool.risk().as_str(), "ok": true, "data": redacted_data, "summary": summary }),
            )
        }
        ToolOutcome::Err {
            code,
            message,
            summary,
        } => {
            let redacted_message = redact_sensitive_text(message);
            (
                "failed",
                summary.clone(),
                "tool.failed",
                json!({ "toolCallId": tool_call_id, "tool": tool.name(), "risk": tool.risk().as_str(), "ok": false, "code": code, "message": redacted_message, "summary": summary }),
            )
        }
    };

    let finished_at = now();
    {
        let conn = state.db.lock().expect("db mutex poisoned");
        let _ = conn.execute(
            "UPDATE tool_calls SET status=?1, output_summary=?2, finished_at=?3 WHERE id=?4",
            params![status, output_summary, finished_at, tool_call_id],
        );
    }
    let mut event_payload = event_payload;
    if let Some(job_id) = job_id {
        event_payload["jobId"] = json!(job_id);
    }
    publish_event(
        state,
        LumardEvent::new(event_type, session_id, event_payload),
    );

    // Return the same redacted outcome we just persisted/published — never
    // the raw unredacted one.
    let redacted_outcome = match outcome {
        ToolOutcome::Ok { data, summary } => ToolOutcome::Ok {
            data: redact_sensitive_value(&data),
            summary,
        },
        ToolOutcome::Err {
            code,
            message,
            summary,
        } => ToolOutcome::Err {
            code,
            message: redact_sensitive_text(&message),
            summary,
        },
    };

    Some((tool_call_id, redacted_outcome))
}

pub async fn execute_tool(
    State(state): State<SharedState>,
    Path(name): Path<String>,
    Json(input): Json<ExecuteToolInput>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let tool = state.tools.get(&name).ok_or_else(|| {
        ApiError::not_found(
            "TOOL_NOT_FOUND",
            tr("Ferramenta não encontrada.", "Tool not found."),
        )
    })?;
    if tool.risk() != crate::tool_sdk::RiskLevel::Read {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "TOOL_REQUIRES_CONFIRMATION",
            tr(
                "Esta rota executa somente ferramentas de leitura.",
                "This route only runs read tools.",
            ),
        ));
    }

    let Some((tool_call_id, outcome)) =
        execute_audited_tool(&state, &name, input.input, input.session_id, None, false).await
    else {
        return Err(ApiError::not_found(
            "TOOL_NOT_FOUND",
            tr("Ferramenta não encontrada.", "Tool not found."),
        ));
    };

    let (status, body) = match outcome {
        ToolOutcome::Ok { data, summary } => (
            StatusCode::OK,
            json!({ "toolCallId": tool_call_id, "ok": true, "data": data, "summary": summary }),
        ),
        ToolOutcome::Err {
            code,
            message,
            summary,
        } => (
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({ "toolCallId": tool_call_id, "ok": false, "code": code, "message": message, "summary": summary }),
        ),
    };
    Ok((status, Json(body)))
}
