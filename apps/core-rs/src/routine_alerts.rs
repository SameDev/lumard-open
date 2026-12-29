use lumard_language::{tr, trf};
use std::time::Duration;

use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveTime};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;
use serde_json::json;

use crate::server::routes_tools::execute_audited_tool;
use crate::server::SharedState;
use crate::tool_sdk::ToolOutcome;
use crate::util::{new_id, now};

const TICK: Duration = Duration::from_secs(30);
const GRACE_MINUTES: i64 = 15;
const MAX_ALERTS: i64 = 20;
const DAY_NAMES: [&str; 7] = ["seg", "ter", "qua", "qui", "sex", "sab", "dom"];

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoutineAlert {
    pub id: String,
    pub title: String,
    pub message: String,
    pub time_of_day: String,
    pub weekdays: Vec<String>,
    pub enabled: bool,
    pub skip_date: Option<String>,
    pub last_fired_date: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AlertInput {
    pub title: String,
    pub message: String,
    pub time_of_day: String,
    pub weekdays: Vec<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AlertError {
    Invalid(String),
    NotFound,
    TooMany,
    Database,
}

impl AlertError {
    pub fn code(&self) -> &'static str {
        match self {
            AlertError::Invalid(_) => "INVALID_INPUT",
            AlertError::NotFound => "ROUTINE_ALERT_NOT_FOUND",
            AlertError::TooMany => "ROUTINE_ALERT_LIMIT",
            AlertError::Database => "DATABASE_UNAVAILABLE",
        }
    }

    pub fn message(&self) -> String {
        match self {
            AlertError::Invalid(message) => message.clone(),
            AlertError::NotFound => tr(
                "Aviso de rotina não encontrado.",
                "Routine alert not found.",
            )
            .into(),
            AlertError::TooMany => trf!(
                "No máximo {MAX_ALERTS} avisos de rotina.",
                "At most {MAX_ALERTS} routine alerts."
            ),
            AlertError::Database => {
                tr("Banco de dados indisponível.", "Database unavailable.").into()
            }
        }
    }
}

impl From<rusqlite::Error> for AlertError {
    fn from(_: rusqlite::Error) -> Self {
        AlertError::Database
    }
}

fn parse_weekdays(days: &[String]) -> Result<i64, AlertError> {
    let mut mask = 0u8;
    for day in days {
        let normalized = day.trim().to_lowercase();
        let index = DAY_NAMES
            .iter()
            .position(|name| *name == normalized.replace('á', "a"))
            .ok_or_else(|| {
                AlertError::Invalid(
                    tr(
                        "weekdays aceita seg, ter, qua, qui, sex, sab e dom",
                        "weekdays takes seg, ter, qua, qui, sex, sab and dom",
                    )
                    .to_string(),
                )
            })?;
        mask |= 1 << index;
    }
    if mask == 0 {
        return Err(AlertError::Invalid(
            tr("escolha ao menos um dia", "pick at least one day").to_string(),
        ));
    }
    Ok(mask as i64)
}

fn weekday_names(mask: i64) -> Vec<String> {
    DAY_NAMES
        .iter()
        .enumerate()
        .filter(|(index, _)| mask & (1 << index) != 0)
        .map(|(_, name)| name.to_string())
        .collect()
}

fn clean(value: &str, field: &str, max: usize) -> Result<String, AlertError> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > max {
        return Err(AlertError::Invalid(trf!(
            "{field} deve ter entre 1 e {max} caracteres",
            "{field} must have between 1 and {max} characters"
        )));
    }
    Ok(value.to_string())
}

fn clock(value: &str) -> Result<String, AlertError> {
    NaiveTime::parse_from_str(value.trim(), "%H:%M")
        .map(|time| time.format("%H:%M").to_string())
        .map_err(|_| {
            AlertError::Invalid(
                tr(
                    "timeOfDay deve ser HH:MM (24h, fuso local)",
                    "timeOfDay must be HH:MM (24h, local time zone)",
                )
                .into(),
            )
        })
}

fn from_row(row: &Row) -> rusqlite::Result<RoutineAlert> {
    Ok(RoutineAlert {
        id: row.get("id")?,
        title: row.get("title")?,
        message: row.get("message")?,
        time_of_day: row.get("time_of_day")?,
        weekdays: weekday_names(row.get("weekdays")?),
        enabled: row.get::<_, i64>("enabled")? != 0,
        skip_date: row.get("skip_date")?,
        last_fired_date: row.get("last_fired_date")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

pub fn list(conn: &Connection) -> Result<Vec<RoutineAlert>, AlertError> {
    let mut statement =
        conn.prepare("SELECT * FROM routine_alerts ORDER BY time_of_day ASC, created_at ASC")?;
    let alerts = statement
        .query_map([], from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(alerts)
}

fn get(conn: &Connection, id: &str) -> Result<RoutineAlert, AlertError> {
    conn.query_row(
        "SELECT * FROM routine_alerts WHERE id = ?1",
        params![id],
        from_row,
    )
    .optional()?
    .ok_or(AlertError::NotFound)
}

pub fn create(conn: &Connection, input: AlertInput) -> Result<RoutineAlert, AlertError> {
    let count: i64 = conn.query_row("SELECT count(*) FROM routine_alerts", [], |row| row.get(0))?;
    if count >= MAX_ALERTS {
        return Err(AlertError::TooMany);
    }
    let id = new_id();
    let timestamp = now();
    conn.execute(
        "INSERT INTO routine_alerts (id, title, message, time_of_day, weekdays, enabled, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?7)",
        params![
            id,
            clean(&input.title, "title", 80)?,
            clean(&input.message, "message", 300)?,
            clock(&input.time_of_day)?,
            parse_weekdays(&input.weekdays)?,
            input.enabled as i64,
            timestamp
        ],
    )?;
    get(conn, &id)
}

pub fn update(conn: &Connection, id: &str, input: AlertInput) -> Result<RoutineAlert, AlertError> {
    get(conn, id)?;
    conn.execute(
        "UPDATE routine_alerts SET title=?2, message=?3, time_of_day=?4, weekdays=?5, enabled=?6, updated_at=?7 WHERE id=?1",
        params![
            id,
            clean(&input.title, "title", 80)?,
            clean(&input.message, "message", 300)?,
            clock(&input.time_of_day)?,
            parse_weekdays(&input.weekdays)?,
            input.enabled as i64,
            now()
        ],
    )?;
    get(conn, id)
}

pub fn delete(conn: &Connection, id: &str) -> Result<(), AlertError> {
    let removed = conn.execute("DELETE FROM routine_alerts WHERE id = ?1", params![id])?;
    if removed == 0 {
        return Err(AlertError::NotFound);
    }
    Ok(())
}

/// Skips (or un-skips) only today's occurrence; the rule stays.
pub fn set_skip_today(
    conn: &Connection,
    id: &str,
    skip: bool,
    today: NaiveDate,
) -> Result<RoutineAlert, AlertError> {
    get(conn, id)?;
    conn.execute(
        "UPDATE routine_alerts SET skip_date = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, skip.then(|| today.to_string()), now()],
    )?;
    get(conn, id)
}

#[derive(Debug, PartialEq)]
pub enum Due {
    NotYet,
    Fire,
    Missed,
}

/// Whether the alert should go out at `at` (local time). A time already
/// more than `GRACE_MINUTES` past is `Missed`: it is dropped for the day
/// instead of arriving as a stale nudge after the Core was off.
pub fn due(alert: &RoutineAlert, at: DateTime<Local>) -> Due {
    let today = at.date_naive().to_string();
    let weekday = DAY_NAMES[at.weekday().num_days_from_monday() as usize];
    if !alert.enabled
        || !alert.weekdays.iter().any(|day| day == weekday)
        || alert.skip_date.as_deref() == Some(today.as_str())
        || alert.last_fired_date.as_deref() == Some(today.as_str())
    {
        return Due::NotYet;
    }
    let Ok(time) = NaiveTime::parse_from_str(&alert.time_of_day, "%H:%M") else {
        return Due::NotYet;
    };
    let minutes_past = (at.time() - time).num_minutes();
    match minutes_past {
        m if m < 0 => Due::NotYet,
        m if m <= GRACE_MINUTES => Due::Fire,
        _ => Due::Missed,
    }
}

fn mark_fired(conn: &Connection, id: &str, today: NaiveDate) {
    let _ = conn.execute(
        "UPDATE routine_alerts SET last_fired_date = ?2 WHERE id = ?1",
        params![id, today.to_string()],
    );
}

pub async fn deliver_due(state: &SharedState, at: DateTime<Local>) {
    let pending: Vec<RoutineAlert> = {
        let Ok(conn) = state.db.lock() else { return };
        let Ok(alerts) = list(&conn) else { return };
        let mut pending = Vec::new();
        for alert in alerts {
            match due(&alert, at) {
                Due::NotYet => {}
                Due::Missed => mark_fired(&conn, &alert.id, at.date_naive()),
                Due::Fire => pending.push(alert),
            }
        }
        pending
    };
    for alert in pending {
        let outcome = execute_audited_tool(
            state,
            "notify.alert_user",
            json!({ "title": alert.title, "message": alert.message, "delivery": "essential" }),
            None,
            None,
            false,
        )
        .await;
        // Rate-limited alerts stay pending and retry within the grace window.
        if matches!(outcome, Some((_, ToolOutcome::Ok { .. }))) {
            if let Ok(conn) = state.db.lock() {
                mark_fired(&conn, &alert.id, at.date_naive());
            }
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
    use crate::db;
    use chrono::TimeZone;

    fn conn() -> Connection {
        let dir = tempfile::tempdir().expect("tempdir");
        let conn = db::open(&dir.path().join("lumard.db")).expect("open db");
        std::mem::forget(dir);
        conn
    }

    fn input(days: &[&str], time: &str) -> AlertInput {
        AlertInput {
            title: "Rotina".into(),
            message: "Desacelerar".into(),
            time_of_day: time.into(),
            weekdays: days.iter().map(|day| day.to_string()).collect(),
            enabled: true,
        }
    }

    // 2026-10-15 is a Thursday.
    fn at(day: u32, hour: u32, minute: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(2026, 10, day, hour, minute, 0)
            .single()
            .expect("unambiguous local time")
    }

    #[test]
    fn stores_weekdays_and_normalizes_the_time() {
        let conn = conn();
        let alert = create(&conn, input(&["seg", "qui"], "6:15")).unwrap();
        assert_eq!(alert.time_of_day, "06:15");
        assert_eq!(alert.weekdays, vec!["seg", "qui"]);
        assert_eq!(list(&conn).unwrap(), vec![alert]);
    }

    #[test]
    fn rejects_bad_days_times_and_empty_text() {
        let conn = conn();
        assert!(matches!(
            create(&conn, input(&[], "22:00")),
            Err(AlertError::Invalid(_))
        ));
        assert!(matches!(
            create(&conn, input(&["xyz"], "22:00")),
            Err(AlertError::Invalid(_))
        ));
        assert!(matches!(
            create(&conn, input(&["seg"], "25:00")),
            Err(AlertError::Invalid(_))
        ));
        let blank = AlertInput {
            message: " ".into(),
            ..input(&["seg"], "22:00")
        };
        assert!(matches!(create(&conn, blank), Err(AlertError::Invalid(_))));
    }

    #[test]
    fn fires_only_on_its_days_inside_the_grace_window() {
        let conn = conn();
        let alert = create(&conn, input(&["seg", "qui"], "22:00")).unwrap();
        assert_eq!(due(&alert, at(15, 21, 59)), Due::NotYet);
        assert_eq!(due(&alert, at(15, 22, 0)), Due::Fire);
        assert_eq!(due(&alert, at(15, 22, 15)), Due::Fire);
        assert_eq!(due(&alert, at(15, 22, 16)), Due::Missed);
        assert_eq!(due(&alert, at(16, 22, 0)), Due::NotYet);
    }

    #[test]
    fn fires_once_per_day() {
        let conn = conn();
        let mut alert = create(&conn, input(&["qui"], "22:00")).unwrap();
        mark_fired(&conn, &alert.id, at(15, 22, 0).date_naive());
        alert = get(&conn, &alert.id).unwrap();
        assert_eq!(due(&alert, at(15, 22, 5)), Due::NotYet);
        assert_eq!(due(&alert, at(22, 22, 5)), Due::Fire);
    }

    #[test]
    fn skipping_today_keeps_the_rule_for_next_week() {
        let conn = conn();
        let alert = create(&conn, input(&["qui"], "22:00")).unwrap();
        let skipped = set_skip_today(&conn, &alert.id, true, at(15, 0, 0).date_naive()).unwrap();
        assert_eq!(due(&skipped, at(15, 22, 0)), Due::NotYet);
        assert_eq!(due(&skipped, at(22, 22, 0)), Due::Fire);
        let restored = set_skip_today(&conn, &alert.id, false, at(15, 0, 0).date_naive()).unwrap();
        assert_eq!(due(&restored, at(15, 22, 0)), Due::Fire);
    }

    #[test]
    fn disabled_alerts_never_fire_and_updates_replace_fields() {
        let conn = conn();
        let alert = create(&conn, input(&["qui"], "22:00")).unwrap();
        let off = update(
            &conn,
            &alert.id,
            AlertInput {
                enabled: false,
                ..input(&["qui"], "22:30")
            },
        )
        .unwrap();
        assert_eq!(off.time_of_day, "22:30");
        assert_eq!(due(&off, at(15, 22, 30)), Due::NotYet);
        assert_eq!(
            update(&conn, "nope", input(&["qui"], "22:00")),
            Err(AlertError::NotFound)
        );
    }

    #[test]
    fn deletes_and_caps_the_list() {
        let conn = conn();
        let alert = create(&conn, input(&["qui"], "22:00")).unwrap();
        delete(&conn, &alert.id).unwrap();
        assert_eq!(delete(&conn, &alert.id), Err(AlertError::NotFound));
        for _ in 0..MAX_ALERTS {
            create(&conn, input(&["qui"], "22:00")).unwrap();
        }
        assert_eq!(
            create(&conn, input(&["qui"], "22:00")),
            Err(AlertError::TooMany)
        );
    }
}
