use chrono::Utc;
use rusqlite::OptionalExtension;
use serde_json::{json, Value};

use super::{Db, AGENTS, TAIL_CHARS, TAIL_LINES};
use crate::agent_runs::{self, RunRecord, StateReading, TerminalView};
use crate::local::terminal::{agent_installed, TerminalManager};
use crate::security::redaction::redact_sensitive_text;
use crate::tool_sdk::ToolOutcome;

pub(super) fn failure(code: &'static str, message: impl Into<String>) -> ToolOutcome {
    let message = message.into();
    ToolOutcome::err(code, message.clone(), message)
}

pub(super) fn short(id: &str) -> &str {
    &id[..id.len().min(8)]
}

pub fn agent_availability() -> Value {
    let mut map = serde_json::Map::new();
    for kind in AGENTS {
        map.insert(kind.to_string(), json!(agent_installed(kind)));
    }
    Value::Object(map)
}

pub(super) fn terminal_view(terminals: &TerminalManager, run: &RunRecord) -> Option<TerminalView> {
    let descriptor = terminals.descriptor(&run.terminal_id)?;
    let (_, total_bytes) = terminals
        .activity(&run.terminal_id)
        .unwrap_or((descriptor.running, 0));
    let prompt = descriptor.running
        && terminals
            .screen_text(&run.terminal_id)
            .is_some_and(|screen| agent_runs::screen_has_prompt(&screen));
    Some(TerminalView {
        running: descriptor.running,
        exit_code: descriptor.exit_code,
        total_bytes,
        prompt,
        signal: terminals
            .agent_signal(&run.terminal_id)
            .filter(|_| descriptor.running)
            .map(|(signal, at)| (signal, at.into())),
    })
}

/// Observes the run and saves the updated output tracker.
pub(crate) fn refresh(db: &Db, terminals: &TerminalManager, run: &mut RunRecord) -> StateReading {
    let before = (run.last_bytes, run.last_change_at.clone());
    let mut reading = agent_runs::observe(run, terminal_view(terminals, run), Utc::now());
    if reading.hint == Some(agent_runs::InputHint::Permission) {
        reading.excerpt = terminals
            .screen_text(&run.terminal_id)
            .map(|screen| agent_runs::prompt_excerpt(&screen));
    }
    if before != (run.last_bytes, run.last_change_at.clone()) {
        if let Ok(conn) = db.lock() {
            let _ = agent_runs::update_tracker(&conn, &run.id, run.last_bytes, &run.last_change_at);
        }
    }
    reading
}

/// Runs still using an agent slot, with their state freshly observed.
pub(super) fn active_runs(db: &Db, terminals: &TerminalManager) -> Vec<RunRecord> {
    let runs = db
        .lock()
        .map(|conn| agent_runs::load(&conn))
        .unwrap_or_default();
    runs.into_iter()
        .filter_map(|mut run| {
            let reading = refresh(db, terminals, &mut run);
            reading.state.is_active().then_some(run)
        })
        .collect()
}

/// An active run the new one cannot share a repository with: two agents never
/// edit one working tree, but an isolated run only competes with a plain one.
pub(super) fn conflicting_run<'a>(
    active: &'a [RunRecord],
    source: &str,
    isolated: bool,
) -> Option<&'a RunRecord> {
    active
        .iter()
        .find(|run| run.source() == source && (!isolated || !run.is_isolated()))
}

pub(crate) fn run_json(run: &RunRecord, reading: &StateReading) -> Value {
    json!({
        "isolated": run.is_isolated(),
        "branch": run.branch,
        "worktreePath": run.is_isolated().then(|| run.project_path.clone()),
        "review": run.review,
        "mergedAt": run.merged_at,
        "autoChecks": run.auto_checks,
        "checks": run.checks,
        "autonomy": run.autonomy,
        "commitApprovalSession": run.commit_approval_session,
        "conflictResolution": run.conflict_source_path.is_some(),
        "conflictsApplied": run.conflicts_applied,
        "limitReached": run.limit_reached,
        "handoffFrom": run.handoff_from,
        "handoffTo": run.handoff_to,
        "id": short(&run.id),
        "fullId": run.id,
        "agent": run.agent,
        "project": run.project_name,
        "state": reading.state,
        "stateReason": reading.reason,
        "inputHint": reading.hint,
        "promptExcerpt": reading.excerpt,
        "destructivePrompt": reading.excerpt.as_deref().map(agent_runs::looks_destructive),
        "commitRequest": reading.excerpt.as_deref().map(agent_runs::is_commit_request),
        "startedAt": run.started_at,
        "terminalId": run.terminal_id,
        "task": run.task,
    })
}

pub(super) fn clip_tail(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty())
        .collect();
    let joined = lines[lines.len().saturating_sub(TAIL_LINES)..].join("\n");
    let skip = joined.chars().count().saturating_sub(TAIL_CHARS);
    redact_sensitive_text(&joined.chars().skip(skip).collect::<String>())
}

pub fn list_runs(db: &Db, terminals: &TerminalManager, limit: usize) -> Vec<Value> {
    let runs = db
        .lock()
        .map(|conn| agent_runs::load(&conn))
        .unwrap_or_default();
    runs.into_iter()
        .take(limit)
        .map(|mut run| {
            let reading = refresh(db, terminals, &mut run);
            run_json(&run, &reading)
        })
        .collect()
}

pub(super) fn project_row(db: &Db, project: &str) -> Option<(String, String, String)> {
    let conn = db.lock().ok()?;
    conn.query_row(
        "SELECT id, name, path FROM projects WHERE id=?1 OR slug=?1 OR name=?1 COLLATE NOCASE",
        [project],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
    .optional()
    .ok()
    .flatten()
}
