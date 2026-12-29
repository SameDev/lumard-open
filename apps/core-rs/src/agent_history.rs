use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use chrono::{DateTime, Days, Local, NaiveDate, TimeZone, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::agent_sessions;
use crate::agent_turns::{self, TurnReport};
use crate::util::now;

const SETTING: &str = "agents.history";
pub const EVENT: &str = "agent.turn_finished";
const KEEP_DAYS: u64 = 30;
const MAX_COMMITS: usize = 5;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryCheck {
    pub command: String,
    pub passed: Option<bool>,
}

/// One request the user made to an agent, and what came out of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryTurn {
    pub agent: String,
    pub project: String,
    pub branch: String,
    pub task: Option<String>,
    pub started_at: String,
    pub ended_at: String,
    /// False when the starting point was not seen, so the counts are unknown.
    pub compared: bool,
    pub commits: Vec<String>,
    pub commit_count: usize,
    pub files: usize,
    pub checks: Vec<HistoryCheck>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryDay {
    pub enabled: bool,
    pub date: NaiveDate,
    pub today: NaiveDate,
    pub turns: Vec<HistoryTurn>,
}

/// When recording began. Requests from before it are never written.
fn recording_since(conn: &Connection) -> Option<DateTime<Utc>> {
    let raw: String = conn
        .query_row(
            "SELECT value_json FROM settings WHERE key=?1",
            params![SETTING],
            |row| row.get(0),
        )
        .optional()
        .ok()??;
    serde_json::from_str::<Option<DateTime<Utc>>>(&raw).ok()?
}

fn save_since(conn: &Connection, since: Option<DateTime<Utc>>) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO settings (key, value_json, sensitivity, updated_at) VALUES (?1, ?2, 'normal', ?3) ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json, updated_at=excluded.updated_at",
        params![SETTING, json!(since).to_string(), now()],
    )?;
    Ok(())
}

pub fn set_enabled(db: &Arc<Mutex<Connection>>, enabled: bool) -> rusqlite::Result<()> {
    let conn = db.lock().expect("db mutex poisoned");
    if enabled && recording_since(&conn).is_some() {
        return Ok(());
    }
    save_since(&conn, enabled.then(Utc::now))
}

pub fn clear(db: &Arc<Mutex<Connection>>) -> rusqlite::Result<()> {
    let conn = db.lock().expect("db mutex poisoned");
    conn.execute("DELETE FROM events WHERE type=?1", params![EVENT])?;
    if recording_since(&conn).is_some() {
        save_since(&conn, Some(Utc::now()))?;
    }
    Ok(())
}

fn midnight(date: NaiveDate) -> Option<String> {
    let start = date.and_hms_opt(0, 0, 0)?;
    Local
        .from_local_datetime(&start)
        .earliest()
        .map(|start| start.with_timezone(&Utc).to_rfc3339())
}

pub fn day(db: &Arc<Mutex<Connection>>, date: Option<NaiveDate>) -> rusqlite::Result<HistoryDay> {
    let today = Local::now().date_naive();
    let date = date.unwrap_or(today);
    let conn = db.lock().expect("db mutex poisoned");
    let range = midnight(date).zip(date.checked_add_days(Days::new(1)).and_then(midnight));
    let turns = match range {
        Some((from, to)) => conn
            .prepare("SELECT payload_json FROM events WHERE type=?1 AND created_at>=?2 AND created_at<?3 ORDER BY created_at DESC")?
            .query_map(params![EVENT, from, to], |row| row.get::<_, String>(0))?
            .filter_map(|raw| serde_json::from_str(&raw.ok()?).ok())
            .collect(),
        None => Vec::new(),
    };
    Ok(HistoryDay {
        enabled: recording_since(&conn).is_some(),
        date,
        today,
        turns,
    })
}

fn turn_of(
    agent: &str,
    project: String,
    task: Option<String>,
    report: TurnReport,
    started: DateTime<Utc>,
    ended: DateTime<Utc>,
) -> HistoryTurn {
    HistoryTurn {
        agent: agent.to_string(),
        project,
        branch: report.branch,
        task,
        started_at: started.to_rfc3339(),
        ended_at: ended.to_rfc3339(),
        compared: report.compared,
        commit_count: report.commits.len(),
        commits: report.commits.into_iter().take(MAX_COMMITS).collect(),
        files: report.files.len() + report.hidden_files,
        checks: report
            .checks
            .into_iter()
            .map(|check| HistoryCheck {
                command: check.command,
                passed: check.passed,
            })
            .collect(),
    }
}

/// An agent that wakes itself up ends the same request more than once, so the
/// last end wins. A turn found again after a restart has no starting point and
/// never replaces what was already written.
fn store(conn: &Connection, id: &str, turn: &HistoryTurn) -> rusqlite::Result<()> {
    let verb = if turn.compared { "REPLACE" } else { "IGNORE" };
    conn.execute(
        &format!("INSERT OR {verb} INTO events (id, type, severity, payload_json, created_at) VALUES (?1, ?2, 'info', ?3, ?4)"),
        params![id, EVENT, json!(turn).to_string(), turn.started_at],
    )?;
    if let Some(limit) = Local::now()
        .date_naive()
        .checked_sub_days(Days::new(KEEP_DAYS))
        .and_then(midnight)
    {
        conn.execute(
            "DELETE FROM events WHERE type=?1 AND created_at<?2",
            params![EVENT, limit],
        )?;
    }
    Ok(())
}

pub struct Ended {
    pub pid: u32,
    pub start_ticks: u64,
    pub prompted_at: SystemTime,
    pub done_at: SystemTime,
}

fn wanted(db: &Arc<Mutex<Connection>>, started: DateTime<Utc>) -> bool {
    db.lock()
        .is_ok_and(|conn| recording_since(&conn).is_some_and(|since| started >= since))
}

pub async fn record(db: Arc<Mutex<Connection>>, dir: PathBuf, ended: Ended) {
    let started = DateTime::<Utc>::from(ended.prompted_at);
    if !wanted(&db, started) {
        return;
    }
    let report = agent_turns::report(dir, ended.pid).await;
    let Some((agent, project, task)) = agent_sessions::described(&db, ended.pid).await else {
        return;
    };
    let turn = turn_of(agent, project, task, report, started, ended.done_at.into());
    let id = format!(
        "turn-{}-{}-{}",
        ended.pid,
        ended.start_ticks,
        started.timestamp_millis()
    );
    // Turned off or erased while the report was being read.
    if !wanted(&db, started) {
        return;
    }
    if let Err(error) = store(&db.lock().expect("db mutex poisoned"), &id, &turn) {
        tracing::warn!(%error, "não consegui guardar o histórico do agente");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Arc<Mutex<Connection>> {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!(
            "../../../packages/database/drizzle/0000_initial.sql"
        ))
        .unwrap();
        Arc::new(Mutex::new(conn))
    }

    fn turn(task: &str, started: DateTime<Utc>, compared: bool) -> HistoryTurn {
        let report = TurnReport {
            compared,
            commits: (0..7).map(|number| format!("c{number}")).collect(),
            ..TurnReport::default()
        };
        turn_of(
            "claude",
            "Horta".to_string(),
            Some(task.to_string()),
            report,
            started,
            started,
        )
    }

    fn tasks(db: &Arc<Mutex<Connection>>, date: NaiveDate) -> Vec<String> {
        day(db, Some(date))
            .unwrap()
            .turns
            .into_iter()
            .filter_map(|turn| turn.task)
            .collect()
    }

    #[test]
    fn the_last_end_wins_and_a_restart_never_erases_what_was_known() {
        let db = database();
        let noon = Local::now()
            .date_naive()
            .and_hms_opt(12, 0, 0)
            .and_then(|noon| Local.from_local_datetime(&noon).earliest())
            .unwrap()
            .with_timezone(&Utc);
        let today = noon.with_timezone(&Local).date_naive();
        let old = noon - chrono::Duration::days(40);
        {
            let conn = db.lock().unwrap();
            store(&conn, "a", &turn("primeiro fim", noon, true)).unwrap();
            store(&conn, "a", &turn("segundo fim", noon, true)).unwrap();
            store(&conn, "a", &turn("depois de reiniciar", noon, false)).unwrap();
            store(&conn, "b", &turn("antigo", old, true)).unwrap();
        }
        assert_eq!(tasks(&db, today), ["segundo fim"]);
        assert!(tasks(&db, old.with_timezone(&Local).date_naive()).is_empty());
        assert!(tasks(&db, today.pred_opt().unwrap()).is_empty());
        let kept = &day(&db, None).unwrap().turns[0];
        assert_eq!((kept.commits.len(), kept.commit_count), (MAX_COMMITS, 7));
        clear(&db).unwrap();
        assert!(tasks(&db, today).is_empty());
    }

    #[test]
    fn nothing_from_before_it_was_turned_on_or_erased_is_wanted() {
        let db = database();
        assert!(!wanted(&db, Utc::now()));
        let before = Utc::now();
        set_enabled(&db, true).unwrap();
        assert!(!wanted(&db, before - chrono::Duration::seconds(1)));
        let after = Utc::now();
        assert!(wanted(&db, after));
        clear(&db).unwrap();
        assert!(!wanted(&db, after - chrono::Duration::milliseconds(1)));
        assert!(wanted(&db, Utc::now()));
        set_enabled(&db, false).unwrap();
        assert!(!wanted(&db, Utc::now()));
    }
}
