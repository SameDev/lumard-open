use std::time::Duration;

use chrono::{DateTime, Duration as ChronoDuration, Local, NaiveTime, Utc};
use rusqlite::params;
use tokio::sync::broadcast::error::RecvError;

use crate::events::bus::LumardEvent;
use crate::server::routes_sessions::{enqueue_message, SendMessageInput};
use crate::server::SharedState;
use crate::util::{new_id, now};

const TICK: Duration = Duration::from_secs(60);
/// Floor between two runs of the same event-triggered routine, regardless of
/// how often its event fires — a backstop against event storms independent
/// of the same-session self-exclusion in `event_triggered_routines`.
const EVENT_TRIGGER_COOLDOWN: ChronoDuration = ChronoDuration::minutes(5);

/// Gives `routines` (today just a saved-prompt library, see
/// `server::routes_routines`) a second leg: a routine with `dailyAt` set
/// runs itself once a day through the same tool-calling loop an interactive
/// chat message uses (`enqueue_message` → `agent::generate_reply`), landing
/// in a dedicated `channel = "system"` session so each run stays inspectable
/// like any other conversation — nothing proactive happens off the books.
/// Nothing here bypasses the confirmation engine: a routine that tries a
/// `write`/`dangerous` tool still creates a pending confirmation exactly as
/// it would from an interactive session.
pub fn start(state: SharedState) {
    tokio::spawn(async move {
        loop {
            run_due_routines(&state).await;
            tokio::time::sleep(TICK).await;
        }
    });
}

/// A third leg alongside `start` (daily) and the saved-prompt library: a
/// routine with `eventTrigger` set runs itself whenever that event kind is
/// published on the bus, through the exact same `run_routine` path (same
/// session, same confirmation engine). Guards against a routine retriggering
/// itself from its own run's events: skips any event carrying the routine's
/// own `session_id`, and `EVENT_TRIGGER_COOLDOWN` floors how often it can
/// fire at all regardless of session.
pub fn start_event_triggers(state: SharedState) {
    tokio::spawn(async move {
        let mut receiver = state.bus.subscribe();
        loop {
            let event = match receiver.recv().await {
                Ok(event) => event,
                Err(RecvError::Closed) => break,
                Err(RecvError::Lagged(_)) => continue,
            };
            run_event_triggered_routines(&state, &event).await;
        }
    });
}

async fn run_event_triggered_routines(state: &SharedState, event: &LumardEvent) {
    let due = match event_triggered_routines(state, event) {
        Ok(routines) => routines,
        Err(error) => {
            tracing::warn!(error = %error, "routines_scheduler: falha ao consultar rotinas por evento");
            return;
        }
    };
    for routine in due {
        run_routine(state, routine).await;
    }
}

type EventTriggeredRoutineRow = (String, String, String, Option<String>, Option<String>);

/// A row is due for `event` when it's enabled, its `event_trigger` matches
/// the event's kind, the event isn't one the routine's own last run
/// produced (same `session_id`), and the cooldown since its last run (any
/// trigger, not just event ones — they share `last_run_at`) has elapsed.
fn event_triggered_routines(
    state: &SharedState,
    event: &LumardEvent,
) -> rusqlite::Result<Vec<DueRoutine>> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let mut stmt = conn.prepare(
        "SELECT id, name, prompt, last_run_at, session_id FROM routines WHERE enabled = 1 AND event_trigger = ?1",
    )?;
    let rows: Vec<EventTriggeredRoutineRow> = stmt
        .query_map(params![event.kind], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);
    drop(conn);

    let now_utc = Utc::now();
    Ok(rows
        .into_iter()
        .filter(|(_, _, _, last_run_at, session_id)| {
            let is_self_trigger =
                session_id.is_some() && session_id.as_deref() == event.session_id.as_deref();
            !is_self_trigger && event_cooldown_elapsed(last_run_at.as_deref(), now_utc)
        })
        .map(|(id, name, prompt, _, session_id)| DueRoutine {
            id,
            name,
            prompt,
            session_id,
        })
        .collect())
}

fn event_cooldown_elapsed(last_run_at: Option<&str>, now_utc: DateTime<Utc>) -> bool {
    let Some(last_run_at) = last_run_at else {
        return true;
    };
    let Ok(last_run_at) = DateTime::parse_from_rfc3339(last_run_at) else {
        return true;
    };
    now_utc - last_run_at.with_timezone(&Utc) >= EVENT_TRIGGER_COOLDOWN
}

struct DueRoutine {
    id: String,
    name: String,
    prompt: String,
    session_id: Option<String>,
}

async fn run_due_routines(state: &SharedState) {
    let due = match due_routines(state) {
        Ok(routines) => routines,
        Err(error) => {
            tracing::warn!(error = %error, "routines_scheduler: falha ao consultar rotinas");
            return;
        }
    };
    for routine in due {
        run_routine(state, routine).await;
    }
}

/// A routine is due once local time has passed its `dailyAt` and it hasn't
/// already run today (comparing `lastRunAt`, converted to local time, so a
/// run just before midnight UTC doesn't get mistaken for "ran today" in a
/// timezone where it was still yesterday).
fn is_due(daily_at: &str, last_run_at: Option<&str>, now_local: DateTime<Local>) -> bool {
    let Ok(scheduled) = NaiveTime::parse_from_str(daily_at, "%H:%M") else {
        return false;
    };
    if now_local.time() < scheduled {
        return false;
    }
    let already_ran_today = last_run_at
        .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        .is_some_and(|last| last.with_timezone(&Local).date_naive() == now_local.date_naive());
    !already_ran_today
}

type RoutineRow = (
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
);

fn due_routines(state: &SharedState) -> rusqlite::Result<Vec<DueRoutine>> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let mut stmt = conn.prepare(
        "SELECT id, name, prompt, daily_at, last_run_at, session_id FROM routines WHERE enabled = 1 AND daily_at IS NOT NULL",
    )?;
    let rows: Vec<RoutineRow> = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);
    drop(conn);

    let now_local = Local::now();
    Ok(rows
        .into_iter()
        .filter(|(_, _, _, daily_at, last_run_at, _)| {
            is_due(daily_at, last_run_at.as_deref(), now_local)
        })
        .map(|(id, name, prompt, _, _, session_id)| DueRoutine {
            id,
            name,
            prompt,
            session_id,
        })
        .collect())
}

async fn run_routine(state: &SharedState, routine: DueRoutine) {
    let session_id = match routine.session_id {
        Some(id) => id,
        None => match create_session(state, &routine.id, &routine.name) {
            Ok(id) => id,
            Err(error) => {
                tracing::warn!(error = %error, routine = %routine.name, "routines_scheduler: falha ao criar sessão");
                return;
            }
        },
    };

    // Mark the run before enqueuing, not after: enqueue_message only inserts
    // the prompt and spawns the agent loop in the background, it doesn't
    // wait for a reply, so marking late would let a slow run still be
    // "unmarked" on the next tick and fire twice today.
    if let Err(error) = mark_run(state, &routine.id) {
        tracing::warn!(error = %error, routine = %routine.name, "routines_scheduler: falha ao marcar execução");
        return;
    }

    let input = SendMessageInput {
        content: routine.prompt,
        mode: None,
        provider_id: None,
        model: None,
        images: Vec::new(),
        voice: false,
    };
    if let Err(error) = enqueue_message(state.clone(), session_id, input).await {
        tracing::warn!(error = %error.message, routine = %routine.name, "routines_scheduler: falha ao executar rotina");
    }
}

fn create_session(state: &SharedState, routine_id: &str, name: &str) -> rusqlite::Result<String> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let id = new_id();
    let timestamp = now();
    conn.execute(
        "INSERT INTO sessions (id,title,channel,project_id,status,started_at,ended_at,summary,created_at,updated_at) VALUES (?1,?2,'system',NULL,'active',?3,NULL,NULL,?3,?3)",
        params![id, name, timestamp],
    )?;
    conn.execute(
        "UPDATE routines SET session_id=?1 WHERE id=?2",
        params![id, routine_id],
    )?;
    Ok(id)
}

fn mark_run(state: &SharedState, routine_id: &str) -> rusqlite::Result<()> {
    let conn = state.db.lock().expect("db mutex poisoned");
    conn.execute(
        "UPDATE routines SET last_run_at=?1, updated_at=?1 WHERE id=?2",
        params![now(), routine_id],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn local_at(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(year, month, day, hour, minute, 0)
            .single()
            .expect("unambiguous local time")
    }

    #[test]
    fn not_due_before_the_scheduled_time() {
        let now = local_at(2026, 10, 2, 7, 59);
        assert!(!is_due("08:00", None, now));
    }

    #[test]
    fn due_at_or_after_the_scheduled_time_when_never_run() {
        let now = local_at(2026, 10, 2, 8, 0);
        assert!(is_due("08:00", None, now));
        assert!(is_due("08:00", None, local_at(2026, 10, 2, 23, 30)));
    }

    #[test]
    fn not_due_again_after_already_running_today() {
        let now = local_at(2026, 10, 2, 9, 0);
        let last_run = local_at(2026, 10, 2, 8, 0).to_rfc3339();
        assert!(!is_due("08:00", Some(&last_run), now));
    }

    #[test]
    fn due_again_once_a_new_local_day_starts() {
        let now = local_at(2026, 10, 3, 8, 0);
        let last_run = local_at(2026, 10, 2, 8, 0).to_rfc3339();
        assert!(is_due("08:00", Some(&last_run), now));
    }

    #[test]
    fn ignores_a_malformed_daily_at() {
        assert!(!is_due("not-a-time", None, Local::now()));
    }

    #[test]
    fn event_cooldown_elapsed_when_never_run() {
        assert!(event_cooldown_elapsed(None, Utc::now()));
    }

    #[test]
    fn event_cooldown_blocks_a_run_within_the_floor() {
        let now = Utc::now();
        let last_run = (now - ChronoDuration::minutes(1)).to_rfc3339();
        assert!(!event_cooldown_elapsed(Some(&last_run), now));
    }

    #[test]
    fn event_cooldown_allows_a_run_once_the_floor_elapses() {
        let now = Utc::now();
        let last_run = (now - ChronoDuration::minutes(6)).to_rfc3339();
        assert!(event_cooldown_elapsed(Some(&last_run), now));
    }

    #[test]
    fn event_cooldown_ignores_a_malformed_timestamp() {
        assert!(event_cooldown_elapsed(Some("not-a-timestamp"), Utc::now()));
    }
}

#[cfg(test)]
mod event_trigger_query_tests {
    use super::*;
    use crate::browser::BrowserClient;
    use crate::config::Config;
    use crate::events::bus::EventBus;
    use crate::local::terminal::TerminalManager;
    use crate::obsidian::ObsidianClient;
    use crate::server::AppState;
    use crate::telegram::TelegramClient;
    use crate::tool_sdk::ToolRegistry;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    fn test_state() -> SharedState {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("lumard.db");
        std::mem::forget(dir);
        let conn = crate::db::open(&db_path).expect("open db");
        let db = Arc::new(Mutex::new(conn));
        let config = Config::test_default();
        Arc::new(AppState {
            token: "test".to_string(),
            db,
            bus: EventBus::new(),
            config: config.clone(),
            tools: ToolRegistry::new(),
            llm: Arc::new(crate::llm::LlmRouter::new(config.clone())),
            generation_flags: Arc::new(Mutex::new(HashMap::new())),
            terminals: TerminalManager::default(),
            obsidian: ObsidianClient::from_config(&config),
            telegram: TelegramClient::from_config(&config),
            browser: BrowserClient::from_config(&config),
            infra: crate::infra::InfraHub::disabled(),
            skills: crate::skills::SkillIndex::empty(),
            session_locked: std::sync::Arc::new(|| false),
        })
    }

    fn insert_routine(
        conn: &rusqlite::Connection,
        id: &str,
        event_trigger: Option<&str>,
        enabled: bool,
        session_id: Option<&str>,
    ) {
        let timestamp = now();
        conn.execute(
            "INSERT INTO routines (id, name, prompt, enabled, daily_at, event_trigger, last_run_at, session_id, created_at, updated_at) VALUES (?1, 'Vigia', 'avise', ?2, NULL, ?3, NULL, ?4, ?5, ?5)",
            params![id, enabled, event_trigger, session_id, timestamp],
        )
        .expect("insert routine");
    }

    #[test]
    fn matches_an_enabled_routine_with_the_same_event_trigger() {
        let state = test_state();
        insert_routine(
            &state.db.lock().unwrap(),
            "r1",
            Some("tool.failed"),
            true,
            None,
        );
        let event = LumardEvent::new(
            "tool.failed",
            Some("other-session".to_string()),
            serde_json::json!({}),
        );

        let due = event_triggered_routines(&state, &event).expect("query");
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].id, "r1");
    }

    #[test]
    fn ignores_a_disabled_routine() {
        let state = test_state();
        insert_routine(
            &state.db.lock().unwrap(),
            "r1",
            Some("tool.failed"),
            false,
            None,
        );
        let event = LumardEvent::new("tool.failed", None, serde_json::json!({}));

        assert!(event_triggered_routines(&state, &event)
            .expect("query")
            .is_empty());
    }

    #[test]
    fn ignores_an_event_of_a_different_kind() {
        let state = test_state();
        insert_routine(
            &state.db.lock().unwrap(),
            "r1",
            Some("tool.failed"),
            true,
            None,
        );
        let event = LumardEvent::new("project.changed", None, serde_json::json!({}));

        assert!(event_triggered_routines(&state, &event)
            .expect("query")
            .is_empty());
    }

    #[test]
    fn excludes_a_routine_from_retriggering_on_its_own_session() {
        let state = test_state();
        insert_routine(
            &state.db.lock().unwrap(),
            "r1",
            Some("tool.failed"),
            true,
            Some("r1-session"),
        );
        let event = LumardEvent::new(
            "tool.failed",
            Some("r1-session".to_string()),
            serde_json::json!({}),
        );

        assert!(event_triggered_routines(&state, &event)
            .expect("query")
            .is_empty());
    }
}
