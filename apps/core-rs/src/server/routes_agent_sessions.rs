use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::NaiveDate;
use lumard_language::{tr, trf};
use serde::Deserialize;
use serde_json::{json, Value};

use super::error::ApiError;
use super::routes_agent_runs::DiffQuery;
use super::routes_terminals::enabled;
use super::routes_tools::execute_audited_tool;
use super::{publish_event, SharedState};
use crate::agent_history::{self, HistoryDay};
use crate::agent_hooks::{HookError, HookedAgent};
use crate::agent_permissions;
use crate::agent_sessions;
use crate::agent_turns::{self, TurnReport};
use crate::agent_usage;
use crate::events::bus::LumardEvent;
use crate::pull_watch::{self, PullStatus};
use crate::tool_sdk::ToolOutcome;

pub async fn list(State(state): State<SharedState>) -> Json<Value> {
    Json(json!({ "sessions": agent_sessions::list(&state.db).await }))
}

pub async fn usage() -> Json<Value> {
    let usage = tokio::task::spawn_blocking(agent_usage::read)
        .await
        .unwrap_or_default();
    Json(json!({ "usage": usage }))
}

#[derive(Deserialize)]
pub struct AnswersInput {
    enabled: bool,
}

pub async fn answers_status(State(state): State<SharedState>) -> Json<Value> {
    Json(json!({ "enabled": agent_permissions::is_enabled(&state.db) }))
}

pub async fn set_answers(
    State(state): State<SharedState>,
    Json(input): Json<AnswersInput>,
) -> Result<Json<Value>, ApiError> {
    if input.enabled {
        enabled(&state)?;
    }
    agent_permissions::set_enabled(&state.db, input.enabled)?;
    if let Some(dir) = agent_sessions::signal_dir().filter(|dir| dir.is_dir()) {
        agent_permissions::switch(&dir, input.enabled).map_err(|error| {
            ApiError::internal(trf!(
                "Não consegui mudar as respostas aos agentes: {error}",
                "Could not change the agent answers: {error}"
            ))
        })?;
    }
    Ok(Json(json!({ "enabled": input.enabled })))
}

pub async fn pulls(State(state): State<SharedState>) -> Json<PullStatus> {
    Json(pull_watch::status(&state.db))
}

pub async fn set_pulls(
    State(state): State<SharedState>,
    Json(input): Json<AnswersInput>,
) -> Result<Json<PullStatus>, ApiError> {
    pull_watch::set_enabled(&state.db, input.enabled)?;
    Ok(Json(pull_watch::status(&state.db)))
}

#[derive(Deserialize)]
pub struct HistoryQuery {
    date: Option<NaiveDate>,
}

pub async fn history(
    State(state): State<SharedState>,
    Query(query): Query<HistoryQuery>,
) -> Result<Json<HistoryDay>, ApiError> {
    Ok(Json(agent_history::day(&state.db, query.date)?))
}

pub async fn set_history(
    State(state): State<SharedState>,
    Json(input): Json<AnswersInput>,
) -> Result<Json<HistoryDay>, ApiError> {
    agent_history::set_enabled(&state.db, input.enabled)?;
    Ok(Json(agent_history::day(&state.db, None)?))
}

pub async fn clear_history(State(state): State<SharedState>) -> Result<StatusCode, ApiError> {
    agent_history::clear(&state.db)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct PullInput {
    repository: String,
    number: u64,
}

pub async fn open_pull(
    State(state): State<SharedState>,
    Json(input): Json<PullInput>,
) -> Result<StatusCode, ApiError> {
    enabled(&state)?;
    let url = pull_watch::listed_url(&input.repository, input.number).ok_or_else(|| {
        ApiError::not_found(
            "PULL_NOT_FOUND",
            tr(
                "Esse PR não está mais na lista.",
                "That PR is no longer in the list.",
            ),
        )
    })?;
    run_desktop_tool(&state, "desktop.open_url", json!({ "url": url })).await
}

#[derive(Deserialize)]
pub struct PermissionAnswer {
    id: String,
    allow: bool,
}

/// The user's own yes or no to one tool call, never an agent tool: the id is
/// the exact request that was on screen.
pub async fn answer_permission(
    State(state): State<SharedState>,
    Path(pid): Path<u32>,
    Json(input): Json<PermissionAnswer>,
) -> Result<StatusCode, ApiError> {
    enabled(&state)?;
    if !agent_permissions::is_enabled(&state.db) {
        return Err(ApiError::conflict(
            "AGENT_ANSWERS_OFF",
            tr(
                "Responder aos agentes pelo Lumard está desligado.",
                "Answering agents through Lumard is turned off.",
            ),
        ));
    }
    let gone = || {
        ApiError::conflict(
            "PERMISSION_GONE",
            tr(
                "Esse pedido já foi respondido ou não existe mais.",
                "That request was already answered or no longer exists.",
            ),
        )
    };
    let allow = input.allow;
    let (agent, tool) = tokio::task::spawn_blocking(move || {
        let (dir, agent, request) =
            agent_sessions::permission_of(pid, &input.id).ok_or_else(gone)?;
        if let Some(reason) = request.blocked {
            return Err(ApiError::conflict("PERMISSION_NEEDS_TERMINAL", reason));
        }
        agent_permissions::answer(&dir, pid, &request, allow).map_err(|_| gone())?;
        Ok((agent, request.tool))
    })
    .await
    .map_err(|error| ApiError::internal(error.to_string()))??;
    publish_event(
        &state,
        LumardEvent::new(
            "agent.permission_answered",
            None,
            json!({ "agent": agent, "pid": pid, "tool": tool, "allowed": allow }),
        ),
    );
    Ok(StatusCode::NO_CONTENT)
}

async fn listed(pid: u32) -> Result<std::path::PathBuf, ApiError> {
    tokio::task::spawn_blocking(move || {
        agent_sessions::session_folder(pid).and(agent_sessions::signal_dir())
    })
    .await
    .ok()
    .flatten()
    .ok_or_else(|| {
        ApiError::not_found(
            "SESSION_NOT_FOUND",
            tr(
                "Essa sessão de agente já não está aberta.",
                "That agent session is no longer open.",
            ),
        )
    })
}

/// What the session did since the user's last request.
pub async fn turn_report(
    State(state): State<SharedState>,
    Path(pid): Path<u32>,
) -> Result<Json<TurnReport>, ApiError> {
    enabled(&state)?;
    let dir = listed(pid).await?;
    Ok(Json(agent_turns::report(dir, pid).await))
}

pub async fn turn_diff(
    State(state): State<SharedState>,
    Path(pid): Path<u32>,
    Query(query): Query<DiffQuery>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    listed(pid).await?;
    agent_turns::file_diff(pid, &query.path)
        .await
        .map(|diff| Json(json!(diff)))
        .map_err(|message| ApiError::bad_request("DIFF_UNAVAILABLE", &message))
}

/// Brings the window of a session to the front, through the same audited tool
/// the agent uses.
pub async fn focus(
    State(state): State<SharedState>,
    Path(pid): Path<u32>,
) -> Result<StatusCode, ApiError> {
    enabled(&state)?;
    let folder = agent_sessions::session_folder(pid).ok_or_else(|| {
        ApiError::not_found(
            "SESSION_NOT_FOUND",
            tr(
                "Essa sessão de agente já não está aberta.",
                "That agent session is no longer open.",
            ),
        )
    })?;
    run_desktop_tool(
        &state,
        "desktop.focus_window",
        json!({ "app": folder, "pid": pid }),
    )
    .await
}

async fn run_desktop_tool(
    state: &SharedState,
    tool: &str,
    input: Value,
) -> Result<StatusCode, ApiError> {
    match execute_audited_tool(state, tool, input, None, None, false).await {
        Some((_, ToolOutcome::Ok { .. })) => Ok(StatusCode::NO_CONTENT),
        Some((_, ToolOutcome::Err { code, message, .. })) => {
            Err(ApiError::new(StatusCode::CONFLICT, code, message))
        }
        None => Err(ApiError::not_found(
            "TOOL_NOT_FOUND",
            tr(
                "O controle da área de trabalho não está disponível.",
                "Desktop control is not available.",
            ),
        )),
    }
}

impl From<HookError> for ApiError {
    fn from(error: HookError) -> Self {
        match error {
            HookError::AgentNotFound => ApiError::not_found(
                "AGENT_NOT_FOUND",
                tr("Não achei a pasta de configuração deste agente. Abra-o uma vez e tente de novo.", "I did not find this agent's configuration folder. Open it once and try again."),
            ),
            HookError::Unreadable(place) => ApiError::conflict(
                "AGENT_SETTINGS_INVALID",
                trf!("O arquivo de configuração não é um JSON válido ({place}); não mexi nele.", "The configuration file is not valid JSON ({place}); I did not touch it."),
            ),
            HookError::ChangedMeanwhile => ApiError::conflict(
                "AGENT_SETTINGS_CHANGED",
                tr("O arquivo de configuração mudou enquanto eu preparava a alteração; tente de novo.", "The configuration file changed while I was preparing the edit; try again."),
            ),
            HookError::Io(error) => ApiError::internal(trf!("Não consegui acessar o arquivo de configuração do agente: {error}", "Could not access the agent's configuration file: {error}"
            )),
        }
    }
}

fn hooks_view(agent: HookedAgent, backup: Option<std::path::PathBuf>) -> Value {
    let status = if agent.is_present() {
        match agent.status() {
            Ok(status) => json!(status),
            Err(_) => json!("unreadable"),
        }
    } else {
        json!("absent")
    };
    json!({ "agent": agent.id(), "status": status, "path": agent.path(), "backup": backup })
}

pub async fn hooks_status() -> Json<Value> {
    let agents: Vec<Value> = HookedAgent::ALL
        .into_iter()
        .map(|agent| hooks_view(agent, None))
        .collect();
    Json(json!({ "agents": agents }))
}

pub async fn install_hooks(
    State(state): State<SharedState>,
    Path(agent): Path<String>,
) -> Result<Json<Value>, ApiError> {
    change_hooks(&state, &agent, true)
}

pub async fn remove_hooks(
    State(state): State<SharedState>,
    Path(agent): Path<String>,
) -> Result<Json<Value>, ApiError> {
    change_hooks(&state, &agent, false)
}

/// Only the user reaches this, from the app: it is not a tool, so the agent
/// can never rewrite another program's settings.
fn change_hooks(state: &SharedState, agent: &str, install: bool) -> Result<Json<Value>, ApiError> {
    enabled(state)?;
    let agent = HookedAgent::from_id(agent).ok_or(HookError::AgentNotFound)?;
    let backup = agent.change(&state.config.data_dir.join("backups"), install)?;
    let kind = if install {
        "agent_hooks.installed"
    } else {
        "agent_hooks.removed"
    };
    let view = hooks_view(agent, backup);
    publish_event(state, LumardEvent::new(kind, None, view.clone()));
    Ok(Json(view))
}
