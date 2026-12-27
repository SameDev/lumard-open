use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

fn recent_project_id(conn: &Connection) -> rusqlite::Result<Option<String>> {
    let from_session: Option<(String, String)> = conn
        .query_row(
            "SELECT s.project_id, s.updated_at FROM sessions s JOIN projects p ON p.id=s.project_id WHERE s.channel != 'system' ORDER BY s.updated_at DESC LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let from_event: Option<(String, String)> = conn
        .query_row(
            "SELECT p.id, e.created_at FROM events e JOIN projects p ON p.id=json_extract(e.payload_json, '$.projectId') WHERE e.type IN ('project.file_changed', 'project.commit_created') AND json_valid(e.payload_json) ORDER BY e.created_at DESC LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let newest = match (from_session, from_event) {
        (Some(session), Some(event)) => Some(if event.1 > session.1 {
            event.0
        } else {
            session.0
        }),
        (Some(session), None) => Some(session.0),
        (None, Some(event)) => Some(event.0),
        (None, None) => None,
    };
    if newest.is_some() {
        return Ok(newest);
    }
    conn.query_row(
        "SELECT id FROM projects ORDER BY updated_at DESC LIMIT 1",
        [],
        |row| row.get(0),
    )
    .optional()
}

pub fn snapshot(conn: &Connection, project_id: Option<&str>) -> rusqlite::Result<Option<Value>> {
    let id = match project_id {
        Some(id) => id.to_string(),
        None => match recent_project_id(conn)? {
            Some(id) => id,
            None => return Ok(None),
        },
    };
    let project: Option<(String, String)> = conn
        .query_row(
            "SELECT id, name FROM projects WHERE id = ?1",
            params![id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((id, name)) = project else {
        return Ok(None);
    };

    let last_session: Option<Value> = conn
        .query_row(
            "SELECT id, title, summary, updated_at FROM sessions WHERE project_id = ?1 AND channel != 'system' ORDER BY updated_at DESC LIMIT 1",
            params![id],
            |row| Ok(json!({ "id": row.get::<_, String>(0)?, "title": row.get::<_, String>(1)?, "summary": row.get::<_, Option<String>>(2)?, "updatedAt": row.get::<_, String>(3)? })),
        )
        .optional()?;
    let latest_focus: Option<Value> = conn
        .query_row(
            "SELECT id, next_step, outcome, COALESCE(ended_at, updated_at), goal FROM focus_sessions WHERE project_id = ?1 ORDER BY COALESCE(ended_at, started_at) DESC LIMIT 1",
            params![id],
            |row| Ok(json!({ "id": row.get::<_, String>(0)?, "nextStep": row.get::<_, Option<String>>(1)?, "outcome": row.get::<_, Option<String>>(2)?, "recordedAt": row.get::<_, String>(3)?, "goal": row.get::<_, String>(4)? })),
        )
        .optional()?;
    let next_step = latest_focus
        .as_ref()
        .and_then(|focus| focus["nextStep"].as_str())
        .filter(|step| !step.trim().is_empty());
    let next_step_source = next_step.and(latest_focus.as_ref()).map(|focus| {
        json!({
            "kind": "focus_session",
            "id": focus["id"],
            "recordedAt": focus["recordedAt"],
            "outcome": focus["outcome"],
        })
    });
    let last_decision: Option<Value> = conn
        .query_row(
            "SELECT m.id, m.title, m.content, m.updated_at, m.basis, m.evidence, m.source_session_id FROM memories m JOIN sessions s ON s.id = m.source_session_id WHERE s.project_id = ?1 AND m.category = 'decision' ORDER BY m.updated_at DESC LIMIT 1",
            params![id],
            |row| Ok(json!({ "id": row.get::<_, String>(0)?, "title": row.get::<_, String>(1)?, "content": row.get::<_, String>(2)?, "updatedAt": row.get::<_, String>(3)?, "basis": row.get::<_, Option<String>>(4)?, "evidence": row.get::<_, Option<String>>(5)?, "sourceSessionId": row.get::<_, String>(6)? })),
        )
        .optional()?;
    let mut tasks_stmt = conn.prepare(
        "SELECT id, title, priority, updated_at FROM tasks WHERE project_id = ?1 AND status = 'open' ORDER BY CASE priority WHEN 'high' THEN 0 WHEN 'normal' THEN 1 ELSE 2 END, updated_at DESC LIMIT 3",
    )?;
    let tasks = tasks_stmt
        .query_map(params![id], |row| Ok(json!({ "id": row.get::<_, String>(0)?, "title": row.get::<_, String>(1)?, "priority": row.get::<_, String>(2)?, "updatedAt": row.get::<_, String>(3)? })))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let conflicts = focus_conflicts(conn, &id, latest_focus.as_ref())?;
    let last_change: Option<Value> = conn
        .query_row(
            "SELECT id, type, created_at FROM events WHERE type IN ('project.file_changed', 'project.commit_created') AND json_valid(payload_json) AND json_extract(payload_json, '$.projectId') = ?1 ORDER BY created_at DESC LIMIT 1",
            params![id],
            |row| Ok(json!({ "id": row.get::<_, String>(0)?, "kind": row.get::<_, String>(1)?, "at": row.get::<_, String>(2)? })),
        )
        .optional()?;
    let last_commit: Option<Value> = conn
        .query_row(
            "SELECT id, created_at FROM events WHERE type = 'project.commit_created' AND json_valid(payload_json) AND json_extract(payload_json, '$.projectId') = ?1 ORDER BY created_at DESC LIMIT 1",
            params![id],
            |row| Ok(json!({ "id": row.get::<_, String>(0)?, "at": row.get::<_, String>(1)? })),
        )
        .optional()?;
    Ok(Some(json!({
        "projectId": id,
        "projectName": name,
        "lastSession": last_session,
        "nextStep": next_step,
        "nextStepSource": next_step_source,
        "lastDecision": last_decision,
        "openTasks": tasks,
        "lastChange": last_change,
        "lastCommit": last_commit,
        "conflicts": conflicts,
    })))
}

fn focus_conflicts(
    conn: &Connection,
    project: &str,
    focus: Option<&Value>,
) -> rusqlite::Result<Vec<Value>> {
    let Some(focus) = focus else {
        return Ok(vec![]);
    };
    let key = |value: &str| {
        value
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let next = key(focus["nextStep"].as_str().unwrap_or_default());
    let goal = key(focus["goal"].as_str().unwrap_or_default());
    let completed = focus["outcome"] == "completed";
    let mut statement = conn.prepare("SELECT id, title, status, updated_at FROM tasks WHERE project_id=?1 ORDER BY updated_at DESC")?;
    let rows = statement.query_map(params![project], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
        ))
    })?;
    let mut conflicts = Vec::new();
    for row in rows {
        let (id, title, status, updated_at) = row?;
        let title_key = key(&title);
        let kind = if !next.is_empty() && next == title_key && status == "completed" {
            "next_step_completed"
        } else if completed && !goal.is_empty() && goal == title_key && status == "open" {
            "completed_focus_open_task"
        } else {
            continue;
        };
        conflicts.push(json!({"kind":kind, "title":title,
            "focus": {"id":focus["id"], "recordedAt":focus["recordedAt"], "outcome":focus["outcome"]},
            "task": {"id":id, "status":status, "updatedAt":updated_at}}));
        if conflicts.len() == 3 {
            break;
        }
    }
    Ok(conflicts)
}

#[cfg(test)]
mod tests {
    use super::snapshot;
    use rusqlite::Connection;

    #[test]
    fn resumes_the_most_recent_project_from_recorded_evidence() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE projects (id TEXT, name TEXT, updated_at TEXT);
             CREATE TABLE sessions (id TEXT, project_id TEXT, channel TEXT, title TEXT, summary TEXT, updated_at TEXT);
             CREATE TABLE focus_sessions (id TEXT, project_id TEXT, next_step TEXT, outcome TEXT, ended_at TEXT, started_at TEXT, updated_at TEXT, goal TEXT);
             CREATE TABLE memories (id TEXT, source_session_id TEXT, category TEXT, title TEXT, content TEXT, updated_at TEXT, basis TEXT, evidence TEXT);
             CREATE TABLE tasks (id TEXT, project_id TEXT, title TEXT, priority TEXT, status TEXT, updated_at TEXT);
             CREATE TABLE events (id TEXT, type TEXT, payload_json TEXT, created_at TEXT);
             INSERT INTO projects VALUES ('old','Antigo','2026-10-01T09:00:00Z'), ('recent','Lumard','2026-10-01T09:00:00Z');
             INSERT INTO sessions VALUES ('s1','recent','desktop','Planejamento','Ajustar a experiência','2026-10-20T09:00:00Z');
             INSERT INTO focus_sessions VALUES ('f1','recent','Revisar o fluxo de voz','partial','2026-10-20T09:30:00Z','2026-10-20T09:00:00Z','2026-10-20T09:30:00Z','Objetivo');
             INSERT INTO memories VALUES ('m1','s1','decision','Prioridade','Começar pela retomada','2026-10-20T09:15:00Z','explicit','Vamos começar pela retomada');
             INSERT INTO tasks VALUES ('t1','recent','Conferir o painel','high','open','2026-10-20T08:00:00Z');
             INSERT INTO events VALUES ('e1','project.commit_created','{\"projectId\":\"recent\"}','2026-10-20T10:00:00Z');",
        ).unwrap();
        let result = snapshot(&conn, None).unwrap().unwrap();
        assert_eq!(result["projectId"], "recent");
        assert_eq!(result["lastSession"]["summary"], "Ajustar a experiência");
        assert_eq!(result["nextStep"], "Revisar o fluxo de voz");
        assert_eq!(result["nextStepSource"]["id"], "f1");
        assert_eq!(result["lastDecision"]["title"], "Prioridade");
        assert_eq!(result["lastDecision"]["basis"], "explicit");
        assert_eq!(result["lastDecision"]["sourceSessionId"], "s1");
        assert_eq!(result["openTasks"][0]["id"], "t1");
        assert_eq!(result["lastChange"]["kind"], "project.commit_created");
        assert_eq!(result["lastChange"]["id"], "e1");
        assert_eq!(result["lastCommit"]["id"], "e1");
    }

    #[test]
    fn newer_focus_without_next_step_does_not_repeat_an_old_one() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE projects (id TEXT, name TEXT, updated_at TEXT);
             CREATE TABLE sessions (id TEXT, project_id TEXT, channel TEXT, title TEXT, summary TEXT, updated_at TEXT);
             CREATE TABLE focus_sessions (id TEXT, project_id TEXT, next_step TEXT, outcome TEXT, ended_at TEXT, started_at TEXT, updated_at TEXT, goal TEXT);
             CREATE TABLE memories (id TEXT, source_session_id TEXT, category TEXT, title TEXT, content TEXT, updated_at TEXT, basis TEXT, evidence TEXT);
             CREATE TABLE tasks (id TEXT, project_id TEXT, title TEXT, priority TEXT, status TEXT, updated_at TEXT);
             CREATE TABLE events (id TEXT, type TEXT, payload_json TEXT, created_at TEXT);
             INSERT INTO projects VALUES ('p','Projeto','2026-10-20T10:00:00Z');
             INSERT INTO focus_sessions VALUES ('old','p','Revisar tela','partial','2026-10-20T09:00:00Z','2026-10-20T08:00:00Z','2026-10-20T09:00:00Z','Objetivo');
             INSERT INTO focus_sessions VALUES ('new','p',NULL,'completed','2026-10-20T10:00:00Z','2026-10-20T09:30:00Z','2026-10-20T10:00:00Z','Objetivo');",
        ).unwrap();
        let result = snapshot(&conn, Some("p")).unwrap().unwrap();
        assert!(result["nextStep"].is_null());
        assert!(result["nextStepSource"].is_null());
    }
}
