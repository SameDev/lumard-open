use rusqlite::{params, Connection};
use serde_json::json;

use super::RunRecord;
use crate::util::now;

const SETTINGS_KEY: &str = "agent.runs";
pub(super) const MAX_RUNS: usize = 50;

pub fn load(conn: &Connection) -> Vec<RunRecord> {
    conn.query_row(
        "SELECT value_json FROM settings WHERE key=?1",
        params![SETTINGS_KEY],
        |row| row.get::<_, String>(0),
    )
    .ok()
    .and_then(|raw| serde_json::from_str(&raw).ok())
    .unwrap_or_default()
}

fn store(conn: &Connection, runs: &[RunRecord]) -> Result<(), String> {
    conn.execute(
        "INSERT INTO settings (key, value_json, sensitivity, updated_at) VALUES (?1, ?2, 'normal', ?3) ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json, updated_at=excluded.updated_at",
        params![SETTINGS_KEY, json!(runs).to_string(), now()],
    )
    .map(|_| ())
    .map_err(|error| error.to_string())
}

/// Newest first, capped; replaces a run with the same id.
pub fn upsert(conn: &Connection, run: &RunRecord) -> Result<(), String> {
    let mut runs = load(conn);
    runs.retain(|existing| existing.id != run.id);
    runs.insert(0, run.clone());
    runs.truncate(MAX_RUNS);
    store(conn, &runs)
}

/// Saves only the output tracker of a run, so a poll that read the record a
/// moment ago cannot overwrite a review, a merge or check results written since.
pub fn update_tracker(
    conn: &Connection,
    id: &str,
    last_bytes: u64,
    last_change_at: &str,
) -> Result<(), String> {
    let mut runs = load(conn);
    let Some(run) = runs.iter_mut().find(|run| run.id == id) else {
        return Ok(());
    };
    run.last_bytes = last_bytes;
    run.last_change_at = last_change_at.to_string();
    store(conn, &runs)
}

pub fn find_by_terminal(conn: &Connection, terminal_id: &str) -> Option<RunRecord> {
    load(conn)
        .into_iter()
        .find(|run| run.terminal_id == terminal_id)
}

pub fn find(conn: &Connection, id: &str) -> Option<RunRecord> {
    let id = id.trim();
    let runs = load(conn);
    runs.iter()
        .find(|run| run.id == id)
        .or_else(|| {
            let matches: Vec<&RunRecord> =
                runs.iter().filter(|run| run.id.starts_with(id)).collect();
            (id.len() >= 6 && matches.len() == 1).then(|| matches[0])
        })
        .cloned()
}
