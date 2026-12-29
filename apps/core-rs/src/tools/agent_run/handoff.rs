use lumard_language::{tr, trf};
use std::sync::{Arc, Mutex};

use rusqlite::Connection;
use serde_json::{json, Value};

use crate::agent_review;
use crate::agent_runs::{self, RunRecord};
use crate::local::terminal::{agent_installed, TerminalManager};
use crate::tool_sdk::ToolOutcome;
use crate::util::now;

use super::build_report;
use super::view::{failure, refresh, run_json};

pub struct HandoffError {
    pub code: &'static str,
    pub message: String,
}

fn error(code: &'static str, message: impl Into<String>) -> HandoffError {
    HandoffError {
        code,
        message: message.into(),
    }
}

fn save(db: &Arc<Mutex<Connection>>, run: &RunRecord) {
    if let Ok(conn) = db.lock() {
        let _ = agent_runs::upsert(&conn, run);
    }
}

/// Continues a quota-limited task in a second CLI in the same worktree.
pub async fn start_handoff(
    db: &Arc<Mutex<Connection>>,
    terminals: &TerminalManager,
    id: &str,
    target: &str,
) -> Result<Value, HandoffError> {
    const AGENTS: [&str; 4] = ["claude", "codex", "opencode", "agy"];
    if !AGENTS.contains(&target) {
        return Err(error(
            "INVALID_AGENT",
            tr(
                "A CLI deve ser claude, codex, opencode ou agy.",
                "The CLI must be claude, codex, opencode or agy.",
            ),
        ));
    }
    if !agent_installed(target) {
        return Err(error(
            "AGENT_NOT_INSTALLED",
            tr(
                "Essa CLI não está instalada neste computador.",
                "That CLI is not installed on this computer.",
            ),
        ));
    }
    let mut previous = db
        .lock()
        .ok()
        .and_then(|conn| agent_runs::find(&conn, id))
        .ok_or_else(|| {
            error(
                "RUN_NOT_FOUND",
                trf!(
                    "Não achei a sessão de agente \"{id}\".",
                    "I did not find the agent session \"{id}\"."
                ),
            )
        })?;
    if target == previous.agent {
        return Err(error(
            "HANDOFF_SAME_AGENT",
            tr(
                "Escolha uma CLI diferente da que atingiu o limite.",
                "Pick a CLI other than the one that hit the limit.",
            ),
        ));
    }
    if previous.review.is_some() || previous.handoff_to.is_some() {
        return Err(error(
            "HANDOFF_UNAVAILABLE",
            tr(
                "Esta sessão já foi revisada ou continuada.",
                "This session was already reviewed or continued.",
            ),
        ));
    }
    let descriptor = terminals.descriptor(&previous.terminal_id);
    let screen = terminals
        .screen_text(&previous.terminal_id)
        .unwrap_or_default();
    let limit_visible = agent_runs::screen_has_usage_limit(&screen, &previous.agent);
    if !previous.limit_reached
        || (descriptor.as_ref().is_some_and(|item| item.running) && !limit_visible)
    {
        return Err(error(
            "LIMIT_NOT_DETECTED",
            tr(
                "Só é possível continuar quando a tela mostra o limite de uso da CLI.",
                "You can only continue when the screen shows the CLI's usage limit.",
            ),
        ));
    }

    let competing = db
        .lock()
        .map(|conn| agent_runs::load(&conn))
        .unwrap_or_default()
        .into_iter()
        .filter(|run| run.id != previous.id && run.project_path == previous.project_path)
        .any(|mut run| refresh(db, terminals, &mut run).state.is_active());
    if competing {
        return Err(error(
            "WORKTREE_BUSY",
            tr(
                "Outra sessão ainda está ativa neste worktree.",
                "Another session is still active in this worktree.",
            ),
        ));
    }

    let report = build_report(db, terminals, &previous.id)
        .await
        .map_err(|message| error("HANDOFF_CONTEXT_FAILED", message))?;
    let git = report.get("git").cloned().unwrap_or(Value::Null);
    let paths: Vec<String> = git
        .get("changedBySession")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .chain(
            git.get("touchedPreexisting")
                .and_then(Value::as_array)
                .into_iter()
                .flatten(),
        )
        .chain(
            git.get("committedFiles")
                .and_then(Value::as_array)
                .into_iter()
                .flatten(),
        )
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    let mut diff = String::new();
    for path in paths.into_iter().take(40) {
        if diff.chars().count() >= 14_000 {
            diff.push_str(tr(
                "\n[diff acumulado truncado]\n",
                "\n[accumulated diff truncated]\n",
            ));
            break;
        }
        if let Ok(file) = agent_review::file_diff(&previous, &path).await {
            let remaining = 14_000usize.saturating_sub(diff.chars().count());
            let text: String = file.diff.chars().take(remaining).collect();
            diff.push_str(&format!("\n--- {} ---\n{}\n", file.path, text));
            if file.truncated || text.chars().count() < file.diff.chars().count() {
                diff.push_str(tr(
                    "\n[diff acumulado truncado]\n",
                    "\n[accumulated diff truncated]\n",
                ));
                break;
            }
        }
    }
    let mut task = previous.task_spec.clone();
    if task.objective.is_empty() {
        task.objective = previous.task.clone();
    }
    let git_summary = serde_json::to_string_pretty(&git).unwrap_or_default();
    let claims = report
        .get("agentClaims")
        .filter(|value| !value.is_null())
        .map(|value| serde_json::to_string_pretty(value).unwrap_or_default())
        .unwrap_or_default();
    let tail = report
        .get("terminalTail")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let prompt = agent_runs::build_handoff_prompt(&task, &git_summary, &diff, &claims, tail);

    // Stop the old process before starting its replacement in this path.
    if descriptor.as_ref().is_some_and(|item| item.running) {
        terminals.close(&previous.terminal_id);
    }
    previous.stopped_by_user = true;
    save(db, &previous);

    let child_id = uuid::Uuid::new_v4().to_string();
    let terminal = terminals
        .create_agent_run(
            target,
            &previous.project_path,
            previous.project_id.clone(),
            false,
            Some(&prompt),
            &child_id,
        )
        .map_err(|reason| {
            error(
                "HANDOFF_LAUNCH_FAILED",
                trf!("A sessão anterior foi encerrada, mas não consegui iniciar a nova CLI ({reason}).", "The previous session was closed, but I could not start the new CLI ({reason})."),
            )
        })?;
    let now = now();
    previous.handoff_to = Some(child_id.clone());
    let mut continued = RunRecord {
        id: child_id.clone(),
        agent: target.to_string(),
        project_id: previous.project_id.clone(),
        project_name: previous.project_name.clone(),
        project_path: previous.project_path.clone(),
        terminal_id: terminal.id.clone(),
        task: previous.task.clone(),
        task_spec: task.redacted(),
        started_at: now.clone(),
        baseline: previous.baseline.clone(),
        last_bytes: 0,
        last_change_at: now,
        stopped_by_user: false,
        source_path: previous.source_path.clone(),
        branch: previous.branch.clone(),
        auto_checks: previous.auto_checks,
        handoff_from: Some(previous.id.clone()),
        ..RunRecord::default()
    };
    {
        let conn = db.lock().map_err(|_| {
            error(
                "DB_UNAVAILABLE",
                tr("Banco indisponível.", "Database unavailable."),
            )
        })?;
        agent_runs::upsert(&conn, &previous).map_err(|message| error("RUN_NOT_SAVED", message))?;
        agent_runs::upsert(&conn, &continued).map_err(|message| error("RUN_NOT_SAVED", message))?;
    }
    let warnings = if target == "agy" {
        vec![tr("Antigravity inicia com --dangerously-skip-permissions; comandos destrutivos podem executar sem confirmação.", "Antigravity starts with --dangerously-skip-permissions; destructive commands may run without confirmation.").to_string()]
    } else {
        Vec::new()
    };
    let reading = refresh(db, terminals, &mut continued);
    Ok(json!({
        "run": run_json(&continued, &reading),
        "terminalId": terminal.id,
        "warnings": warnings,
        "fromRunId": previous.id,
    }))
}

pub async fn handoff_tool(
    db: &Arc<Mutex<Connection>>,
    terminals: &TerminalManager,
    id: &str,
    target: &str,
) -> ToolOutcome {
    match start_handoff(db, terminals, id, target).await {
        Ok(data) => ToolOutcome::ok(
            data.clone(),
            trf!(
                "Continuação iniciada com {} no mesmo worktree",
                "Continuation started with {} in the same worktree",
                data.get("run")
                    .and_then(|run| run.get("agent"))
                    .and_then(Value::as_str)
                    .unwrap_or(target)
            ),
        ),
        Err(err) => failure(err.code, err.message),
    }
}
