use async_trait::async_trait;
use chrono::{Duration as ChronoDuration, Utc};
use lumard_language::{tr, trf};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::sync::Arc;

use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};
use crate::tools::ToolServices;

const WINDOW_HOURS: i64 = 3;

pub struct RecentActivityTool {
    pub services: Arc<ToolServices>,
}

/// Projects touched since `since` (uncommitted changes or commits seen by
/// the project watcher), most recent first. The compositor does not expose
/// the focused window on this desktop, so this is what "isso aqui" can
/// honestly be resolved against.
pub fn recent_projects(conn: &Connection, since: &str) -> Vec<Value> {
    let Ok(mut statement) = conn.prepare(
        "SELECT type, payload_json, created_at FROM events WHERE type IN ('project.file_changed', 'project.commit_created') AND created_at >= ?1 ORDER BY created_at DESC LIMIT 200",
    ) else {
        return Vec::new();
    };
    let rows = statement
        .query_map(params![since], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map(|rows| rows.filter_map(Result::ok).collect::<Vec<_>>())
        .unwrap_or_default();
    let mut projects: Vec<Value> = Vec::new();
    for (kind, payload, at) in rows {
        let Ok(payload) = serde_json::from_str::<Value>(&payload) else {
            continue;
        };
        let (Some(id), Some(name)) = (
            payload.get("projectId").and_then(Value::as_str),
            payload.get("projectName").and_then(Value::as_str),
        ) else {
            continue;
        };
        let activity = if kind == "project.commit_created" {
            "commit"
        } else {
            tr("alterações não commitadas", "uncommitted changes")
        };
        match projects.iter_mut().find(|project| project["projectId"] == id) {
            Some(existing) => {
                let activities = existing["activities"].as_array_mut().expect("array");
                if !activities.iter().any(|value| value == activity) {
                    activities.push(json!(activity));
                }
            }
            None => projects.push(
                json!({ "projectId": id, "projectName": name, "lastActivityAt": at, "activities": [activity] }),
            ),
        }
    }
    projects
}

#[async_trait]
impl LumardTool for RecentActivityTool {
    fn name(&self) -> &'static str {
        "system.recent_activity"
    }

    fn description(&self) -> &'static str {
        tr("Diz em quais projetos o usuário mexeu nas últimas horas (alterações não commitadas e commits), do mais recente ao mais antigo. Use para resolver \"isso aqui\", \"o projeto que estou fazendo\" ou \"onde eu parei\".", "Tells which projects the user worked on in the last hours (uncommitted changes and commits), from most to least recent. Use it to resolve \"this here\", \"the project I am working on\" or \"where I stopped\".")
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }

    fn timeout_ms(&self) -> u64 {
        2_000
    }

    async fn execute(&self, _ctx: &ToolContext, _input: Value) -> ToolOutcome {
        let since = (Utc::now() - ChronoDuration::hours(WINDOW_HOURS)).to_rfc3339();
        let Ok(conn) = self.services.db.lock() else {
            return ToolOutcome::err(
                "DB_UNAVAILABLE",
                tr("Banco indisponível.", "Database unavailable."),
                tr("Banco indisponível", "Database unavailable"),
            );
        };
        let projects = recent_projects(&conn, &since);
        let summary = match projects.first() {
            Some(project) => trf!(
                "Projeto mais recente: {}",
                "Most recent project: {}",
                project["projectName"].as_str().unwrap_or("?")
            ),
            None => trf!(
                "Nenhuma atividade de projeto nas últimas {WINDOW_HOURS} horas",
                "No project activity in the last {WINDOW_HOURS} hours"
            ),
        };
        ToolOutcome::ok(
            json!({ "windowHours": WINDOW_HOURS, "projects": projects }),
            summary,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let conn = Connection::open_in_memory().expect("db");
        conn.execute(
            "CREATE TABLE events (id TEXT PRIMARY KEY NOT NULL, type TEXT NOT NULL, severity TEXT NOT NULL, session_id TEXT, job_id TEXT, payload_json TEXT NOT NULL, created_at TEXT NOT NULL)",
            [],
        )
        .expect("table");
        conn
    }

    fn insert(conn: &Connection, id: &str, kind: &str, project: &str, at: &str) {
        conn.execute(
            "INSERT INTO events VALUES (?1, ?2, 'info', NULL, NULL, ?3, ?4)",
            params![
                id,
                kind,
                json!({ "projectId": project, "projectName": project }).to_string(),
                at
            ],
        )
        .expect("insert");
    }

    #[test]
    fn lists_projects_by_recency_and_merges_their_activity() {
        let conn = conn();
        insert(
            &conn,
            "1",
            "project.file_changed",
            "lumard",
            "2026-10-08T20:00:00+00:00",
        );
        insert(
            &conn,
            "2",
            "project.commit_created",
            "lumard",
            "2026-10-08T21:00:00+00:00",
        );
        insert(
            &conn,
            "3",
            "project.file_changed",
            "loja",
            "2026-10-08T22:00:00+00:00",
        );
        insert(
            &conn,
            "4",
            "project.file_changed",
            "velho",
            "2026-10-08T10:00:00+00:00",
        );
        let projects = recent_projects(&conn, "2026-10-08T19:00:00+00:00");
        assert_eq!(projects.len(), 2);
        assert_eq!(projects[0]["projectName"], "loja");
        assert_eq!(projects[1]["projectName"], "lumard");
        assert_eq!(projects[1]["lastActivityAt"], "2026-10-08T21:00:00+00:00");
        assert_eq!(
            projects[1]["activities"],
            json!(["commit", "alterações não commitadas"])
        );
    }

    #[test]
    fn ignores_events_without_a_project() {
        let conn = conn();
        conn.execute(
            "INSERT INTO events VALUES ('1', 'project.file_changed', 'info', NULL, NULL, '{}', '2026-10-08T22:00:00+00:00')",
            [],
        )
        .expect("insert");
        assert!(recent_projects(&conn, "2026-10-08T00:00:00+00:00").is_empty());
    }
}
