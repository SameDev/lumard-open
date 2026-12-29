use lumard_language::{tr, trf};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Duration as ChronoDuration, Local, Timelike, Utc};
use futures_util::future::join_all;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::local::project_path::git_targets;
use crate::server::routes_tools::execute_audited_tool;
use crate::server::SharedState;
use crate::tool_sdk::ToolOutcome;
use crate::tools::run_git;
use crate::util::now;

const TICK: Duration = Duration::from_secs(60);
const ANNOUNCED_KEY: &str = "proactive.announced";
const PENDING_KEY: &str = "proactive.pending";

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct PendingAlert {
    key: String,
    title: String,
    message: String,
    expires_at: DateTime<Utc>,
    urgent: bool,
    #[serde(default)]
    digest: bool,
    #[serde(default)]
    retry_at: Option<DateTime<Utc>>,
}

type PendingAlerts = HashMap<String, PendingAlert>;

fn load_announced(state: &SharedState, today: &str) -> HashSet<String> {
    let stored = state.db.lock().ok().and_then(|conn| {
        conn.query_row(
            "SELECT value_json FROM settings WHERE key=?1",
            params![ANNOUNCED_KEY],
            |row| row.get::<_, String>(0),
        )
        .ok()
    });
    stored
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .filter(|value| value.get("date").and_then(Value::as_str) == Some(today))
        .and_then(|value| value.get("keys").cloned())
        .and_then(|keys| serde_json::from_value::<HashSet<String>>(keys).ok())
        .unwrap_or_default()
}

fn save_announced(state: &SharedState, today: &str, keys: &HashSet<String>) {
    if let Ok(conn) = state.db.lock() {
        let _ = conn.execute(
            "INSERT INTO settings (key, value_json, sensitivity, updated_at) VALUES (?1, ?2, 'normal', ?3) ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json, updated_at=excluded.updated_at",
            params![ANNOUNCED_KEY, json!({ "date": today, "keys": keys }).to_string(), now()],
        );
    }
}

fn load_pending(state: &SharedState) -> PendingAlerts {
    let stored = state.db.lock().ok().and_then(|conn| {
        conn.query_row(
            "SELECT value_json FROM settings WHERE key=?1",
            params![PENDING_KEY],
            |row| row.get::<_, String>(0),
        )
        .ok()
    });
    stored
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_pending(state: &SharedState, pending: &PendingAlerts) {
    if let Ok(conn) = state.db.lock() {
        let _ = conn.execute(
            "INSERT INTO settings (key, value_json, sensitivity, updated_at) VALUES (?1, ?2, 'normal', ?3) ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json, updated_at=excluded.updated_at",
            params![PENDING_KEY, json!(pending).to_string(), now()],
        );
    }
}

/// `delivery` is the `notify.alert_user` input: `now`, `essential` or `digest`.
pub(crate) async fn alert(state: &SharedState, title: &str, message: &str, delivery: &str) -> bool {
    matches!(
        execute_audited_tool(
            state,
            "notify.alert_user",
            json!({ "title": title, "message": message, "delivery": delivery }),
            None,
            None,
            false,
        )
        .await,
        Some((_, ToolOutcome::Ok { .. }))
    )
}

async fn attempt_alert(state: &SharedState, item: &PendingAlert) -> bool {
    let delivery = match (item.digest, item.urgent) {
        (true, _) => "digest",
        (false, true) => "essential",
        (false, false) => "now",
    };
    alert(state, &item.title, &item.message, delivery).await
}

async fn alert_once(
    state: &SharedState,
    announced: &mut HashSet<String>,
    pending: &mut PendingAlerts,
    mut alert_item: PendingAlert,
) -> bool {
    if announced.contains(&alert_item.key) || pending.contains_key(&alert_item.key) {
        return false;
    }
    if attempt_alert(state, &alert_item).await {
        announced.insert(alert_item.key);
    } else {
        alert_item.retry_at = Some(next_retry_at(alert_item.urgent));
        pending.insert(alert_item.key.clone(), alert_item);
    }
    true
}

async fn retry_pending(
    state: &SharedState,
    announced: &mut HashSet<String>,
    pending: &mut PendingAlerts,
) -> bool {
    let now = Utc::now();
    let mut items = pending.values().cloned().collect::<Vec<_>>();
    items.sort_by_key(|item| (!item.urgent, item.expires_at));
    let mut changed = false;
    for item in items {
        if item.expires_at <= now || announced.contains(&item.key) {
            pending.remove(&item.key);
            changed = true;
            continue;
        }
        if !item.urgent && focus_is_running(state) {
            continue;
        }
        if item.retry_at.is_some_and(|retry_at| retry_at > now) {
            continue;
        }
        if attempt_alert(state, &item).await {
            pending.remove(&item.key);
            announced.insert(item.key);
            changed = true;
        } else {
            if let Some(queued) = pending.get_mut(&item.key) {
                queued.retry_at = Some(next_retry_at(item.urgent));
                changed = true;
            }
            // The hourly cap cannot clear within this tick. Try again later.
            break;
        }
    }
    changed
}

fn next_retry_at(urgent: bool) -> DateTime<Utc> {
    Utc::now() + ChronoDuration::minutes(if urgent { 1 } else { 5 })
}

fn pending_alert(
    key: String,
    title: &str,
    message: String,
    expires_at: DateTime<Utc>,
    urgent: bool,
) -> PendingAlert {
    PendingAlert {
        key,
        title: title.to_string(),
        message,
        expires_at,
        urgent,
        digest: false,
        retry_at: None,
    }
}

pub(crate) fn focus_is_running(state: &SharedState) -> bool {
    let Ok(conn) = state.db.lock() else {
        return false;
    };
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM focus_sessions WHERE state='focusing')",
        [],
        |row| row.get(0),
    )
    .unwrap_or(false)
}

pub async fn check_dirty_projects(db: &Arc<Mutex<rusqlite::Connection>>) -> Vec<String> {
    let projects: Vec<(String, String)> = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(_) => return Vec::new(),
        };
        let mut stmt = match conn.prepare("SELECT id, name, path FROM projects") {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows: Vec<(String, String, String)> = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .ok()
            .map(|iter| iter.flatten().collect())
            .unwrap_or_default();
        rows.into_iter()
            .flat_map(|(id, name, path)| {
                git_targets(&conn, &id, &name, &path)
                    .into_iter()
                    .map(|target| (target.label, target.path))
                    .collect::<Vec<_>>()
            })
            .collect()
    };

    let checks = join_all(projects.into_iter().map(|(name, path)| async move {
        match run_git(&path, &["status", "--porcelain"]).await {
            Ok(out) if !out.trim().is_empty() => Some(name),
            _ => None,
        }
    }))
    .await;

    checks.into_iter().flatten().collect()
}

async fn tick_system(
    state: &SharedState,
    announced: &mut HashSet<String>,
    pending: &mut PendingAlerts,
    infra_watch: &mut crate::infra_watch::InfraWatch,
) -> bool {
    let mut changed = false;

    // 1. Memória RAM crítica (< 1.5 GB livres)
    let (free_mem, _total_mem) = crate::tools::system_status::memory_bytes().await;
    if free_mem > 0 && free_mem < 1_500_000_000 {
        let hour_key = format!("low-memory:{}", Local::now().format("%Y-%m-%d-%H"));
        if !announced.contains(&hour_key) && !pending.contains_key(&hour_key) {
            let free_gb = (free_mem as f64) / (1024.0 * 1024.0 * 1024.0);
            changed |= alert_once(
                state,
                announced,
                pending,
                pending_alert(
                    hour_key,
                    tr("Atenção ao Sistema", "System warning"),
                    trf!(
                        "A memória RAM livre está crítica: {free_gb:.1} gigabytes restantes.",
                        "Free RAM is critically low: {free_gb:.1} gigabytes left."
                    ),
                    Utc::now() + ChronoDuration::minutes(15),
                    true,
                ),
            )
            .await;
        }
    }

    // 2. Infra: containers (Docker local e do sistema), disco, temperatura, CasaOS
    let snapshot = state.infra.snapshot().await;
    let now_local = Local::now();
    let alerts = infra_watch.evaluate(
        &snapshot,
        &now_local.format("%Y-%m-%d").to_string(),
        &now_local.format("%Y-%m-%d-%H").to_string(),
        &|name| crate::infra_watch::recently_acted_on(state, name),
    );
    for infra_alert in alerts {
        changed |= alert_once(
            state,
            announced,
            pending,
            PendingAlert {
                digest: infra_alert.digest,
                ..pending_alert(
                    infra_alert.key,
                    infra_alert.title,
                    infra_alert.message,
                    Utc::now() + ChronoDuration::hours(1),
                    true,
                )
            },
        )
        .await;
    }

    changed
}

async fn tick(
    state: &SharedState,
    announced: &mut HashSet<String>,
    pending: &mut PendingAlerts,
) -> bool {
    let mut changed = false;

    // Non-urgent workday nudges wait until the current focus block ends.
    // Critical system alerts still arrive on time.
    if focus_is_running(state) {
        return changed;
    }

    // Briefing da manhã: uma vez por dia, na primeira checagem entre 6h e 12h
    if (6..12).contains(&Local::now().hour())
        && !announced.contains("morning-briefing")
        && !pending.contains_key("morning-briefing")
    {
        let report = crate::sitrep::build_sitrep(&state.db).await;
        changed |= alert_once(
            state,
            announced,
            pending,
            pending_alert(
                "morning-briefing".to_string(),
                tr("Bom dia", "Good morning"),
                report.spoken,
                Utc::now() + ChronoDuration::hours(1),
                false,
            ),
        )
        .await;
    }

    changed
}

/// Lumard speaking first: a morning briefing and system health alerts.
pub fn start(state: SharedState) {
    if !state.config.proactive_enabled {
        return;
    }
    if let Some(problem) = state.config.env_file_error.clone() {
        let state = state.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(15)).await;
            alert(
                &state,
                tr("Configuração", "Configuration"),
                &problem,
                "essential",
            )
            .await;
        });
    }
    tokio::spawn(async move {
        let mut infra_watch = crate::infra_watch::InfraWatch::default();
        loop {
            let today = Local::now().date_naive().to_string();
            let mut announced = load_announced(&state, &today);
            let mut pending = load_pending(&state);
            let changed_pending = retry_pending(&state, &mut announced, &mut pending).await;
            let changed_nudge = tick(&state, &mut announced, &mut pending).await;
            let changed_sys =
                tick_system(&state, &mut announced, &mut pending, &mut infra_watch).await;
            if changed_pending || changed_nudge || changed_sys {
                save_announced(&state, &today, &announced);
                save_pending(&state, &pending);
            }
            tokio::time::sleep(TICK).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::BrowserClient;
    use crate::config::Config;
    use crate::events::bus::EventBus;
    use crate::infra::InfraHub;
    use crate::llm::LlmRouter;
    use crate::local::terminal::TerminalManager;
    use crate::obsidian::ObsidianClient;
    use crate::server::AppState;
    use crate::skills::SkillIndex;
    use crate::telegram::TelegramClient;
    use crate::tool_sdk::{LumardTool, RiskLevel, ToolContext, ToolRegistry};
    use async_trait::async_trait;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct DenyOnceAlert(Arc<AtomicUsize>);

    #[async_trait]
    impl LumardTool for DenyOnceAlert {
        fn name(&self) -> &'static str {
            "notify.alert_user"
        }
        fn description(&self) -> &'static str {
            "test alert"
        }
        fn risk(&self) -> RiskLevel {
            RiskLevel::Read
        }
        fn timeout_ms(&self) -> u64 {
            1_000
        }
        async fn execute(&self, _ctx: &ToolContext, _input: Value) -> ToolOutcome {
            if self.0.fetch_add(1, Ordering::SeqCst) == 0 {
                ToolOutcome::err("NOTIFY_RATE_LIMITED", "limit", "limit")
            } else {
                ToolOutcome::ok(json!({}), "delivered")
            }
        }
    }

    fn test_delivery_state(attempts: Arc<AtomicUsize>) -> SharedState {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("lumard.db");
        let conn = crate::db::open(&db_path).unwrap();
        std::mem::forget(dir);
        let db = Arc::new(Mutex::new(conn));
        let config = Config::test_default();
        let bus = EventBus::new();
        let mut tools = ToolRegistry::new();
        tools.register(Arc::new(DenyOnceAlert(attempts)));
        Arc::new(AppState {
            token: "test".to_string(),
            db,
            bus,
            config: config.clone(),
            tools,
            llm: Arc::new(LlmRouter::new(config.clone())),
            generation_flags: Arc::new(Mutex::new(HashMap::new())),
            terminals: TerminalManager::default(),
            obsidian: ObsidianClient::from_config(&config),
            telegram: TelegramClient::from_config(&config),
            browser: BrowserClient::from_config(&config),
            infra: InfraHub::disabled(),
            skills: SkillIndex::empty(),
            session_locked: Arc::new(|| false),
        })
    }

    #[tokio::test]
    async fn rate_limited_alert_stays_pending_until_delivery() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let state = test_delivery_state(attempts.clone());
        let mut announced = HashSet::new();
        let mut pending = PendingAlerts::new();
        let item = pending_alert(
            "event:1".to_string(),
            "Aviso",
            "Algo aconteceu".to_string(),
            Utc::now() + ChronoDuration::minutes(10),
            true,
        );
        assert!(alert_once(&state, &mut announced, &mut pending, item).await);
        assert!(announced.is_empty());
        assert!(pending.contains_key("event:1"));
        save_pending(&state, &pending);
        let mut pending = load_pending(&state);
        assert!(pending["event:1"]
            .retry_at
            .is_some_and(|at| at > Utc::now()));
        assert!(!retry_pending(&state, &mut announced, &mut pending).await);
        assert_eq!(attempts.load(Ordering::SeqCst), 1);
        pending.get_mut("event:1").unwrap().retry_at =
            Some(Utc::now() - ChronoDuration::seconds(1));
        assert!(retry_pending(&state, &mut announced, &mut pending).await);
        assert!(announced.contains("event:1"));
        assert!(pending.is_empty());
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        assert!(!retry_pending(&state, &mut announced, &mut pending).await);
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn expired_alert_is_discarded_without_delivery() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let state = test_delivery_state(attempts.clone());
        let mut announced = HashSet::new();
        let mut pending = PendingAlerts::new();
        let item = pending_alert(
            "event:late".to_string(),
            "Aviso",
            "Algo aconteceu".to_string(),
            Utc::now() - ChronoDuration::seconds(1),
            true,
        );
        pending.insert(item.key.clone(), item);
        assert!(retry_pending(&state, &mut announced, &mut pending).await);
        assert!(announced.is_empty());
        assert!(pending.is_empty());
        assert_eq!(attempts.load(Ordering::SeqCst), 0);
    }
}
