use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use lumard_language::{tr, trf};
use serde::Deserialize;
use serde_json::{json, Value};

use super::error::ApiError;
use super::routes_terminals::enabled;
use super::routes_tools::execute_audited_tool;
use super::{publish_event, SharedState};
use crate::agent_checks;
use crate::agent_review;
use crate::agent_runs::{self, RunRecord, RunReview};
use crate::events::bus::LumardEvent;
use crate::local::terminal::TerminalManager;
use crate::tool_sdk::ToolOutcome;
use crate::tools::agent_run::{agent_availability, build_report, list_runs, refresh, run_json};
use crate::util::now;

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    pub limit: Option<usize>,
}

pub async fn context_options(State(state): State<SharedState>) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let clickup = if state.tools.get("clickup.list_tasks").is_some() {
        match execute_audited_tool(&state, "clickup.list_tasks", serde_json::json!({"onlyMine": true}), None, None, false).await.map(|(_, outcome)| outcome) {
            Some(ToolOutcome::Ok { data, .. }) => data.get("tasks").and_then(Value::as_array).into_iter().flatten().filter_map(|task| {
                let id = task.get("id")?.as_str()?;
                let title = task.get("name")?.as_str()?;
                Some(json!({"source":"clickup", "id":id, "title":title, "status":task.get("status").and_then(|s| s.get("status"))}))
            }).collect::<Vec<_>>(),
            _ => Vec::new(),
        }
    } else {
        Vec::new()
    };
    Ok(Json(json!({ "tasks": clickup })))
}

pub async fn list(State(state): State<SharedState>, Query(query): Query<ListQuery>) -> Json<Value> {
    let terminals: TerminalManager = state.terminals.clone();
    Json(json!({
        "runs": list_runs(&state.db, &terminals, query.limit.unwrap_or(20).clamp(1, 50)),
        "availableAgents": agent_availability(),
    }))
}

pub async fn report(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    build_report(&state.db, &state.terminals, &id)
        .await
        .map(Json)
        .map_err(|message| ApiError::new(StatusCode::NOT_FOUND, "RUN_NOT_FOUND", message))
}

#[derive(Debug, Deserialize)]
pub struct DiffQuery {
    pub path: String,
}

fn load_run(state: &SharedState, id: &str) -> Result<RunRecord, ApiError> {
    state
        .db
        .lock()
        .ok()
        .and_then(|conn| agent_runs::find(&conn, id))
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::NOT_FOUND,
                "RUN_NOT_FOUND",
                tr(
                    "Sessão de agente não encontrada.",
                    "Agent session not found.",
                ),
            )
        })
}

fn save_run(state: &SharedState, run: &RunRecord) {
    if let Ok(conn) = state.db.lock() {
        let _ = agent_runs::upsert(&conn, run);
    }
}

pub async fn diff(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Query(query): Query<DiffQuery>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let run = load_run(&state, &id)?;
    agent_review::file_diff(&run, &query.path)
        .await
        .map(|diff| Json(json!(diff)))
        .map_err(|message| ApiError::bad_request("DIFF_UNAVAILABLE", &message))
}

#[derive(Debug, Deserialize)]
pub struct FeedbackBody {
    pub text: String,
}

pub async fn feedback(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(body): Json<FeedbackBody>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let mut run = load_run(&state, &id)?;
    let text = body.text.trim();
    if text.is_empty() || text.chars().count() > 2_000 {
        return Err(ApiError::bad_request(
            "FEEDBACK_INVALID",
            tr(
                "Escreva de 1 a 2000 caracteres.",
                "Write 1 to 2000 characters.",
            ),
        ));
    }
    if !refresh(&state.db, &state.terminals, &mut run)
        .state
        .is_active()
    {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "RUN_NOT_ACTIVE",
            tr(
                "O agente já não está rodando; não há para quem mandar o ajuste.",
                "The agent is no longer running; there is no one to send the feedback to.",
            ),
        ));
    }
    if !state.terminals.paste(&run.terminal_id, text) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "TERMINAL_UNAVAILABLE",
            tr(
                "Não consegui escrever no terminal do agente.",
                "Could not write to the agent terminal.",
            ),
        ));
    }
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    state.terminals.press(&run.terminal_id, &["Enter"]);
    Ok(Json(json!({ "sent": true })))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewBody {
    pub decision: String,
    #[serde(default)]
    pub confirm: bool,
    /// With `accepted` on an isolated run: commit the work on its branch.
    #[serde(default)]
    pub commit_message: Option<String>,
}

pub async fn review(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(body): Json<ReviewBody>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let mut run = load_run(&state, &id)?;
    let active = refresh(&state.db, &state.terminals, &mut run)
        .state
        .is_active();
    let outcome = match body.decision.as_str() {
        "accepted" => {
            if active {
                return Err(ApiError::new(
                    StatusCode::CONFLICT,
                    "RUN_STILL_ACTIVE",
                    tr(
                        "O agente ainda está rodando; aceite depois que ele terminar.",
                        "The agent is still running; accept after it finishes.",
                    ),
                ));
            }
            let committed = match body.commit_message.as_deref() {
                Some(message) => Some(
                    agent_review::commit_worktree(&run, message)
                        .await
                        .map_err(|message| ApiError::bad_request("COMMIT_REFUSED", &message))?,
                ),
                None => None,
            };
            json!({
                "decision": "accepted",
                "branch": run.branch,
                "worktreePath": run.is_isolated().then(|| run.project_path.clone()),
                "committed": committed,
            })
        }
        "discarded" => {
            if !body.confirm {
                return Err(ApiError::bad_request(
                    "CONFIRM_REQUIRED",
                    tr(
                        "Descartar apaga as mudanças do agente; confirme explicitamente.",
                        "Discarding deletes the agent's changes; confirm explicitly.",
                    ),
                ));
            }
            if active {
                state.terminals.close(&run.terminal_id);
                run.stopped_by_user = true;
            }
            let discarded = if run.is_isolated() {
                agent_review::discard_worktree(&run).await
            } else {
                agent_review::discard_changes(&run).await
            }
            .map_err(|message| ApiError::bad_request("DISCARD_REFUSED", &message))?;
            json!({ "decision": "discarded", "result": discarded })
        }
        _ => {
            return Err(ApiError::bad_request(
                "DECISION_INVALID",
                tr(
                    "A decisão deve ser accepted ou discarded.",
                    "The decision must be accepted or discarded.",
                ),
            ))
        }
    };
    run.review = Some(RunReview {
        decision: body.decision.clone(),
        at: now(),
    });
    save_run(&state, &run);
    publish_event(
        &state,
        LumardEvent::new(
            "agent_run.reviewed",
            None,
            json!({ "runId": run.id, "decision": body.decision }),
        ),
    );
    let reading = refresh(&state.db, &state.terminals, &mut run);
    Ok(Json(
        json!({ "run": run_json(&run, &reading), "outcome": outcome }),
    ))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnswerBody {
    pub choice: String,
    /// The dialog text the caller showed the user; the answer only goes out if
    /// the screen still says exactly that.
    pub seen: String,
    /// `aprovar`, typed, for requests that look destructive.
    #[serde(default)]
    pub confirm_text: Option<String>,
}

pub async fn answer(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(body): Json<AnswerBody>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let mut run = load_run(&state, &id)?;
    let session_commit = body.choice == "allow_session";
    let approve = match body.choice.as_str() {
        "approve" | "allow_session" => true,
        "deny" => false,
        _ => {
            return Err(ApiError::bad_request(
                "CHOICE_INVALID",
                tr(
                    "A escolha deve ser approve, allow_session ou deny.",
                    "The choice must be approve, allow_session or deny.",
                ),
            ))
        }
    };
    let reading = refresh(&state.db, &state.terminals, &mut run);
    let screen = state.terminals.screen_text(&run.terminal_id);
    let Some(screen) =
        screen.filter(|screen| reading.state.is_active() && agent_runs::screen_has_prompt(screen))
    else {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "NO_PROMPT",
            tr(
                "O agente não está mostrando um pedido agora; nada foi enviado.",
                "The agent is not showing a request now; nothing was sent.",
            ),
        ));
    };
    let excerpt = agent_runs::prompt_excerpt(&screen);
    if excerpt.trim() != body.seen.trim() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "PROMPT_CHANGED",
            tr("O pedido na tela mudou desde que você o viu; leia de novo antes de responder.", "The request on the screen changed since you saw it; read it again before answering."),
        ));
    }
    let commit_request = agent_runs::is_commit_request(&excerpt);
    if session_commit && !commit_request {
        return Err(ApiError::bad_request(
            "COMMIT_REQUEST_REQUIRED",
            tr(
                "A autorização desta sessão só vale para um pedido visível de git commit.",
                "The authorization for this session only applies to a visible git commit request.",
            ),
        ));
    }
    let required_word = if commit_request {
        ["commitar", "commit"]
    } else {
        ["aprovar", "approve"]
    };
    if approve
        && (agent_runs::looks_destructive(&excerpt) || commit_request)
        && !body
            .confirm_text
            .as_deref()
            .is_some_and(|typed| required_word.contains(&typed.trim()))
    {
        return Err(ApiError::bad_request(
            "CONFIRM_TEXT_REQUIRED",
            trf!(
                "Este pedido exige confirmação; digite \"{}\".",
                "This request requires confirmation; type \"{}\".",
                tr(required_word[0], required_word[1])
            ),
        ));
    }
    let newly_allowed_session = session_commit && !run.commit_approval_session;
    if session_commit {
        run.commit_approval_session = true;
        save_run(&state, &run);
    }
    if approve && commit_request {
        if let Err(error) = crate::local::terminal::approve_agent_commit(&run.id, session_commit) {
            crate::local::terminal::clear_agent_commit_once(&run.id);
            if newly_allowed_session {
                run.commit_approval_session = false;
                crate::local::terminal::clear_agent_commit_session(&run.id);
                save_run(&state, &run);
            }
            return Err(ApiError::internal(error));
        }
    }
    let keys = agent_runs::answer_keys(&screen, approve);
    if !state.terminals.press(&run.terminal_id, &keys) {
        if commit_request {
            crate::local::terminal::clear_agent_commit_once(&run.id);
        }
        if newly_allowed_session {
            run.commit_approval_session = false;
            crate::local::terminal::clear_agent_commit_session(&run.id);
            save_run(&state, &run);
        }
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "TERMINAL_UNAVAILABLE",
            tr(
                "Não consegui escrever no terminal do agente.",
                "Could not write to the agent terminal.",
            ),
        ));
    }
    Ok(Json(json!({ "sent": keys })))
}

pub async fn release(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let mut run = load_run(&state, &id)?;
    if refresh(&state.db, &state.terminals, &mut run)
        .state
        .is_active()
    {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "RUN_STILL_ACTIVE",
            tr(
                "O agente ainda está rodando.",
                "The agent is still running.",
            ),
        ));
    }
    agent_review::release_worktree(&run)
        .await
        .map_err(|message| ApiError::bad_request("RELEASE_REFUSED", &message))?;
    Ok(Json(json!({ "released": true, "branch": run.branch })))
}

pub async fn apply_conflict_resolution(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let mut run = load_run(&state, &id)?;
    if refresh(&state.db, &state.terminals, &mut run)
        .state
        .is_active()
    {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "RUN_STILL_ACTIVE",
            tr(
                "Espere o agente terminar antes de aplicar a resolução.",
                "Wait for the agent to finish before applying the resolution.",
            ),
        ));
    }
    if run.conflicts_applied {
        return Err(ApiError::bad_request(
            "CONFLICTS_ALREADY_APPLIED",
            tr(
                "Esta resolução já foi aplicada.",
                "This resolution was already applied.",
            ),
        ));
    }
    let outcome = agent_review::apply_conflict_resolution(&run)
        .await
        .map_err(|message| ApiError::bad_request("CONFLICT_RESOLUTION_REFUSED", &message))?;
    run.conflicts_applied = true;
    if let Ok(conn) = state.db.lock() {
        let _ = agent_runs::upsert(&conn, &run);
    }
    Ok(Json(
        json!({ "applied": outcome.files, "backupDir": outcome.backup_dir }),
    ))
}

fn checks_for(run: &RunRecord) -> Vec<agent_checks::Check> {
    agent_checks::detect(std::path::Path::new(&run.project_path))
}

pub async fn checks(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let run = load_run(&state, &id)?;
    Ok(Json(json!({ "checks": checks_for(&run) })))
}

#[derive(Debug, Deserialize)]
pub struct RunCheckBody {
    pub id: String,
}

pub async fn run_check(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(body): Json<RunCheckBody>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let mut run = load_run(&state, &id)?;
    if refresh(&state.db, &state.terminals, &mut run)
        .state
        .is_active()
    {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "RUN_STILL_ACTIVE",
            tr(
                "Espere o agente terminar antes de rodar as verificações.",
                "Wait for the agent to finish before running the checks.",
            ),
        ));
    }
    let Some(check) = checks_for(&run)
        .into_iter()
        .find(|check| check.id == body.id)
    else {
        return Err(ApiError::bad_request(
            "CHECK_UNKNOWN",
            tr(
                "Essa verificação não é uma das que o projeto declara.",
                "That check is not one the project declares.",
            ),
        ));
    };
    Ok(Json(json!(agent_checks::run(&check).await)))
}

/// Starts a delegated run from the app or the CLI. It goes through the same
/// audited path as the model's `agent.delegate`, so the local-control gate, the
/// `tool_calls` row and the events are identical.
pub async fn start(
    State(state): State<SharedState>,
    Json(input): Json<Value>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    enabled(&state)?;
    let Some((_, outcome)) =
        execute_audited_tool(&state, "agent.delegate", input, None, None, false).await
    else {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "TOOL_NOT_FOUND",
            tr(
                "A delegação não está disponível.",
                "Delegation is not available.",
            ),
        ));
    };
    match outcome {
        ToolOutcome::Ok { data, .. } => Ok((StatusCode::CREATED, Json(data))),
        ToolOutcome::Err { code, message, .. } => {
            let status = match code {
                "DELEGATION_IN_PROGRESS" | "TOO_MANY_DELEGATIONS" => StatusCode::CONFLICT,
                "PROJECT_NOT_FOUND" | "REPO_NOT_FOUND" => StatusCode::NOT_FOUND,
                _ => StatusCode::BAD_REQUEST,
            };
            Err(ApiError::new(status, code, &message))
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct HandoffBody {
    pub agent: String,
}

/// Continues a quota-limited task in another CLI without leaving the current
/// worktree. The previous terminal is closed before the new CLI is started so
/// two agents cannot edit the same checkout concurrently.
pub async fn handoff(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(body): Json<HandoffBody>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    enabled(&state)?;
    let data =
        crate::tools::agent_run::start_handoff(&state.db, &state.terminals, &id, &body.agent)
            .await
            .map_err(|err| {
                let status = match err.code {
                    "WORKTREE_BUSY" | "LIMIT_NOT_DETECTED" | "HANDOFF_UNAVAILABLE" => {
                        StatusCode::CONFLICT
                    }
                    "RUN_NOT_FOUND" => StatusCode::NOT_FOUND,
                    _ => StatusCode::BAD_REQUEST,
                };
                ApiError::new(status, err.code, &err.message)
            })?;
    publish_event(
        &state,
        LumardEvent::new(
            "agent_run.handed_off",
            None,
            json!({ "fromRunId": data["fromRunId"], "run": data["run"] }),
        ),
    );
    Ok((StatusCode::CREATED, Json(data)))
}

fn known_worktrees(state: &SharedState) -> Vec<String> {
    state
        .db
        .lock()
        .map(|conn| agent_runs::load(&conn))
        .unwrap_or_default()
        .into_iter()
        .filter(RunRecord::is_isolated)
        .map(|run| run.project_path)
        .collect()
}

/// Leftovers no run record owns: worktree folders and tmux sessions.
pub async fn orphans(State(state): State<SharedState>) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    Ok(Json(json!({
        "worktrees": agent_review::orphan_worktrees(&known_worktrees(&state)).await,
        "sessions": state.terminals.orphan_sessions(),
    })))
}

#[derive(Debug, Deserialize)]
pub struct CleanBody {
    pub kind: String,
    pub target: String,
}

pub async fn clean_orphan(
    State(state): State<SharedState>,
    Json(body): Json<CleanBody>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    match body.kind.as_str() {
        "worktree" => agent_review::clean_orphan_worktree(&body.target, &known_worktrees(&state))
            .await
            .map(|result| Json(json!({ "cleaned": result })))
            .map_err(|message| ApiError::bad_request("CLEAN_REFUSED", &message)),
        "session" => {
            if state.terminals.kill_orphan_session(&body.target) {
                Ok(Json(json!({ "cleaned": body.target })))
            } else {
                Err(ApiError::bad_request(
                    "CLEAN_REFUSED",
                    tr(
                        "Essa sessão não é órfã (ou não existe).",
                        "That session is not orphaned (or does not exist).",
                    ),
                ))
            }
        }
        _ => Err(ApiError::bad_request(
            "CLEAN_REFUSED",
            tr(
                "O tipo deve ser worktree ou session.",
                "The type must be worktree or session.",
            ),
        )),
    }
}

#[derive(Debug, Deserialize)]
pub struct HunkBody {
    pub path: String,
    pub index: usize,
}

pub async fn discard_hunk(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(body): Json<HunkBody>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let mut run = load_run(&state, &id)?;
    if refresh(&state.db, &state.terminals, &mut run)
        .state
        .is_active()
    {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "RUN_STILL_ACTIVE",
            tr(
                "Espere o agente terminar antes de descartar trechos.",
                "Wait for the agent to finish before discarding hunks.",
            ),
        ));
    }
    if run.review.is_some() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "RUN_ALREADY_REVIEWED",
            tr(
                "Esta sessão já foi revisada.",
                "This session was already reviewed.",
            ),
        ));
    }
    agent_review::discard_hunk(&run, &body.path, body.index)
        .await
        .map(|result| Json(json!({ "cleaned": result })))
        .map_err(|message| ApiError::bad_request("HUNK_REFUSED", &message))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_bodies_use_the_camel_case_keys_the_clients_send() {
        let answer: AnswerBody = serde_json::from_value(
            json!({ "choice": "approve", "seen": "x", "confirmText": "aprovar" }),
        )
        .unwrap();
        assert_eq!(answer.confirm_text.as_deref(), Some("aprovar"));
        let review: ReviewBody =
            serde_json::from_value(json!({ "decision": "accepted", "commitMessage": "feat: x" }))
                .unwrap();
        assert_eq!(review.commit_message.as_deref(), Some("feat: x"));
    }
}
