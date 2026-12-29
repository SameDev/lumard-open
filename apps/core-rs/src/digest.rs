use lumard_language::{tr, trf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Local, NaiveTime};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::server::routes_tools::execute_audited_tool;
use crate::server::SharedState;
use crate::tool_sdk::ToolOutcome;
use crate::util::{new_id, now};

const TICK: Duration = Duration::from_secs(60);
const SETTINGS_KEY: &str = "notify.digest";
/// Local times the queued alerts go out as one notification.
const SLOTS: [(u32, u32); 2] = [(9, 30), (18, 0)];
const MAX_QUEUED: usize = 60;
const MAX_PER_TITLE: usize = 3;
const MAX_BODY_CHARS: usize = 600;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DigestItem {
    id: String,
    pub title: String,
    pub body: String,
    queued_at: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Digest {
    items: Vec<DigestItem>,
    last_slot: Option<String>,
}

fn load(conn: &Connection) -> Digest {
    conn.query_row(
        "SELECT value_json FROM settings WHERE key = ?1",
        params![SETTINGS_KEY],
        |row| row.get::<_, String>(0),
    )
    .ok()
    .and_then(|raw| serde_json::from_str(&raw).ok())
    .unwrap_or_default()
}

fn save(conn: &Connection, digest: &Digest) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO settings (key, value_json, sensitivity, updated_at) VALUES (?1, ?2, 'normal', ?3) ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json, updated_at=excluded.updated_at",
        params![SETTINGS_KEY, json!(digest).to_string(), now()],
    )?;
    Ok(())
}

/// Holds an alert for the next digest. The same text queued twice counts once.
pub fn push(db: &Arc<Mutex<Connection>>, title: &str, body: &str) -> rusqlite::Result<()> {
    let conn = db.lock().expect("db mutex poisoned");
    let mut digest = load(&conn);
    let body: String = body.chars().take(MAX_BODY_CHARS).collect();
    if digest
        .items
        .iter()
        .any(|item| item.title == title && item.body == body)
    {
        return Ok(());
    }
    digest.items.push(DigestItem {
        id: new_id(),
        title: title.to_string(),
        body,
        queued_at: now(),
    });
    let overflow = digest.items.len().saturating_sub(MAX_QUEUED);
    digest.items.drain(..overflow);
    save(&conn, &digest)
}

/// The latest slot already reached today, as a label unique to that day.
fn current_slot(at: DateTime<Local>) -> Option<String> {
    SLOTS
        .iter()
        .rev()
        .filter_map(|(hour, minute)| NaiveTime::from_hms_opt(*hour, *minute, 0))
        .find(|slot| at.time() >= *slot)
        .map(|slot| format!("{}T{}", at.date_naive(), slot.format("%H:%M")))
}

/// One line per alert, grouped by title in order of arrival; past
/// `MAX_PER_TITLE` a title only says how many more there were.
fn compose(items: &[DigestItem]) -> String {
    let mut groups: Vec<(&str, Vec<&str>)> = Vec::new();
    for item in items {
        match groups.iter_mut().find(|(title, _)| *title == item.title) {
            Some((_, bodies)) => bodies.push(&item.body),
            None => groups.push((&item.title, vec![&item.body])),
        }
    }
    let mut lines = Vec::new();
    for (title, bodies) in groups {
        lines.extend(bodies.iter().take(MAX_PER_TITLE).map(|b| b.to_string()));
        let hidden = bodies.len().saturating_sub(MAX_PER_TITLE);
        if hidden > 0 {
            lines.push(trf!("{title}: mais {hidden}.", "{title}: {hidden} more."));
        }
    }
    lines.join("\n")
}

/// Sends what is queued once per slot. An empty queue closes the slot in
/// silence; a failed delivery leaves it open for the next tick.
pub async fn deliver_due(state: &SharedState, at: DateTime<Local>) {
    let Some(slot) = current_slot(at) else {
        return;
    };
    let items = {
        let Ok(conn) = state.db.lock() else { return };
        let mut digest = load(&conn);
        if digest.last_slot.as_deref() == Some(slot.as_str()) {
            return;
        }
        if digest.items.is_empty() {
            digest.last_slot = Some(slot);
            let _ = save(&conn, &digest);
            return;
        }
        digest.items
    };
    if crate::proactive::focus_is_running(state) {
        return;
    }
    let outcome = execute_audited_tool(
        state,
        "notify.alert_user",
        json!({ "title": tr("Resumo", "Summary"), "message": compose(&items), "delivery": "essential", "items": items }),
        None,
        None,
        false,
    )
    .await;
    if !matches!(outcome, Some((_, ToolOutcome::Ok { .. }))) {
        return;
    }
    if let Ok(conn) = state.db.lock() {
        let mut digest = load(&conn);
        digest
            .items
            .retain(|queued| !items.iter().any(|sent| sent.id == queued.id));
        digest.last_slot = Some(slot);
        if let Err(error) = save(&conn, &digest) {
            tracing::warn!(%error, "resumo de avisos entregue, mas a fila não foi salva");
        }
    }
}

pub fn start(state: SharedState) {
    tokio::spawn(async move {
        loop {
            deliver_due(&state, Local::now()).await;
            tokio::time::sleep(TICK).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(hour: u32, minute: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(2026, 10, 15, hour, minute, 0)
            .single()
            .expect("unambiguous local time")
    }

    fn item(title: &str, body: &str) -> DigestItem {
        DigestItem {
            id: new_id(),
            title: title.into(),
            body: body.into(),
            queued_at: now(),
        }
    }

    #[test]
    fn picks_the_latest_slot_reached_today() {
        assert_eq!(current_slot(at(9, 29)), None);
        assert_eq!(current_slot(at(9, 30)).as_deref(), Some("2026-10-15T09:30"));
        assert_eq!(current_slot(at(23, 0)).as_deref(), Some("2026-10-15T18:00"));
    }

    #[test]
    fn groups_by_title_and_counts_the_overflow() {
        let items = [
            item("CI", "falhou a"),
            item("Pull request", "PR 1"),
            item("CI", "falhou b"),
            item("CI", "falhou c"),
            item("CI", "falhou d"),
        ];
        assert_eq!(
            compose(&items),
            "falhou a\nfalhou b\nfalhou c\nCI: mais 1.\nPR 1"
        );
    }
}
