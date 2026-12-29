use axum::extract::State;
use axum::Json;
use chrono::{Duration, Utc};
use lumard_language::tr;
use rusqlite::params;
use serde_json::{json, Value};

use super::error::ApiError;
use super::SharedState;

const STATS_RANGE_DAYS: i64 = 7;

pub async fn activity(State(state): State<SharedState>) -> Result<Json<Value>, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let mut entries = Vec::new();
    let mut events = conn.prepare("SELECT id, type, payload_json, severity, created_at FROM events WHERE type NOT LIKE 'tool.%' AND type <> 'agent.turn_finished' ORDER BY created_at DESC LIMIT 80")?;
    for row in events.query_map([], |row| {
        let payload: Value = serde_json::from_str::<Value>(&row.get::<_, String>(2)?).unwrap_or_else(|_| json!({}));
        let title = match row.get::<_, String>(1)?.as_str() {
            "assistant.message.completed" => tr("Resposta concluída", "Answer finished"),
            "session.created" => tr("Conversa criada", "Conversation created"),
            "terminal.opened" => tr("Terminal aberto", "Terminal opened"),
            "terminal.agent_finished" => tr("Agente terminou", "Agent finished"),
            "terminal.agent_needs_input" => tr("Agente pede sua resposta", "Agent asks for your answer"),
            "terminal.recovered" => tr("Agentes reanexados", "Agents reattached"),
            "project.changed" => tr("Projeto atualizado", "Project updated"),
            "project.file_changed" => tr("Mudanças não commitadas", "Uncommitted changes"),
            "project.commit_created" => tr("Novo commit", "New commit"),
            "system.notification" => "Lumard",
            _ => "Atividade",
        };
        let detail = payload.get("message").and_then(Value::as_str).or_else(|| payload.get("name").and_then(Value::as_str)).or_else(|| payload.get("title").and_then(Value::as_str)).map(str::to_string);
        Ok(json!({ "id": row.get::<_, String>(0)?, "kind": "event", "title": title, "detail": detail, "status": row.get::<_, String>(3)?, "createdAt": row.get::<_, String>(4)? }))
    })? {
        entries.push(row?);
    }
    let mut tools = conn.prepare("SELECT id, tool_name, status, output_summary, started_at FROM tool_calls ORDER BY started_at DESC LIMIT 80")?;
    for row in tools.query_map([], |row| Ok(json!({ "id": row.get::<_, String>(0)?, "kind": "tool", "title": row.get::<_, String>(1)?, "detail": row.get::<_, Option<String>>(3)?, "status": row.get::<_, String>(2)?, "createdAt": row.get::<_, String>(4)? })))? {
        entries.push(row?);
    }
    entries.sort_by(|left, right| {
        right
            .get("createdAt")
            .and_then(Value::as_str)
            .cmp(&left.get("createdAt").and_then(Value::as_str))
    });
    entries.truncate(100);
    Ok(Json(json!({ "entries": entries })))
}

/// Aggregated over `tool_calls`/`confirmations` for the last
/// `STATS_RANGE_DAYS` — "what did Lumard actually do this week", reusing
/// the existing audit trail instead of a new table or background job.
pub async fn activity_stats(State(state): State<SharedState>) -> Result<Json<Value>, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let since = (Utc::now() - Duration::days(STATS_RANGE_DAYS)).to_rfc3339();

    let (total_calls, completed, failed): (i64, i64, i64) = conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(status='completed'), 0), COALESCE(SUM(status='failed'), 0) FROM tool_calls WHERE started_at >= ?1",
        params![since],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;

    let mut by_risk_stmt = conn.prepare(
        "SELECT risk, COUNT(*) FROM tool_calls WHERE started_at >= ?1 GROUP BY risk ORDER BY COUNT(*) DESC",
    )?;
    let by_risk = by_risk_stmt
        .query_map(params![since], |row| {
            Ok(json!({ "risk": row.get::<_, String>(0)?, "count": row.get::<_, i64>(1)? }))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut by_tool_stmt = conn.prepare(
        "SELECT tool_name, COUNT(*), COALESCE(SUM(status='failed'), 0) FROM tool_calls WHERE started_at >= ?1 GROUP BY tool_name ORDER BY COUNT(*) DESC LIMIT 10",
    )?;
    let by_tool = by_tool_stmt
        .query_map(params![since], |row| {
            Ok(json!({ "toolName": row.get::<_, String>(0)?, "count": row.get::<_, i64>(1)?, "failed": row.get::<_, i64>(2)? }))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut failures_stmt = conn.prepare(
        "SELECT id, tool_name, output_summary, started_at FROM tool_calls WHERE started_at >= ?1 AND status = 'failed' ORDER BY started_at DESC LIMIT 10",
    )?;
    let recent_failures = failures_stmt
        .query_map(params![since], |row| {
            Ok(json!({ "id": row.get::<_, String>(0)?, "toolName": row.get::<_, String>(1)?, "summary": row.get::<_, Option<String>>(2)?, "startedAt": row.get::<_, String>(3)? }))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let pending_confirmations: i64 = conn.query_row(
        "SELECT COUNT(*) FROM confirmations WHERE confirmed_at IS NULL AND rejected_at IS NULL AND expires_at > ?1",
        params![Utc::now().to_rfc3339()],
        |row| row.get(0),
    )?;

    let mut by_model_stmt = conn.prepare(
        "SELECT m.provider, m.model, COUNT(*), COALESCE(SUM(json_extract(m.token_usage_json, '$.llmCalls')), 0), COALESCE(SUM(json_extract(m.token_usage_json, '$.tokens.prompt')), 0), COALESCE(SUM(json_extract(m.token_usage_json, '$.tokens.completion')), 0), COALESCE(SUM(json_extract(m.token_usage_json, '$.durationMs')), 0), COALESCE(SUM(json_extract(m.token_usage_json, '$.tokens.cachedPrompt')), 0), COALESCE(AVG(json_extract(m.token_usage_json, '$.toolsOffered')), 0), COALESCE(SUM(f.verdict='useful'), 0), COALESCE(SUM(f.verdict='incorrect'), 0) FROM messages m LEFT JOIN message_feedback f ON f.message_id=m.id WHERE m.role = 'assistant' AND m.provider IS NOT NULL AND m.model IS NOT NULL AND m.created_at >= ?1 GROUP BY m.provider, m.model ORDER BY COUNT(*) DESC LIMIT 10",
    )?;
    let by_model = by_model_stmt
        .query_map(params![since], |row| {
            Ok(json!({
                "provider": row.get::<_, Option<String>>(0)?,
                "model": row.get::<_, Option<String>>(1)?,
                "replies": row.get::<_, i64>(2)?,
                "llmCalls": row.get::<_, i64>(3)?,
                "promptTokens": row.get::<_, i64>(4)?,
                "completionTokens": row.get::<_, i64>(5)?,
                "durationMs": row.get::<_, i64>(6)?,
                "cachedPromptTokens": row.get::<_, i64>(7)?,
                "avgToolsOffered": row.get::<_, f64>(8)?,
                "useful": row.get::<_, i64>(9)?,
                "incorrect": row.get::<_, i64>(10)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut comparison = conn.prepare(
        "SELECT json_extract(m.token_usage_json, '$.requestType'), json_extract(m.token_usage_json, '$.channel'), json_extract(m.token_usage_json, '$.requestedMode'), json_extract(m.token_usage_json, '$.resolvedMode'), m.provider, m.model, COUNT(*), COUNT(json_extract(m.token_usage_json, '$.turnDurationMs')), AVG(json_extract(m.token_usage_json, '$.turnDurationMs')), COALESCE(SUM(f.verdict='useful'),0), COALESCE(SUM(f.verdict='incorrect'),0) FROM messages m LEFT JOIN message_feedback f ON f.message_id=m.id WHERE m.role='assistant' AND m.provider IS NOT NULL AND m.model IS NOT NULL AND m.created_at >= ?1 AND json_valid(m.token_usage_json) AND json_extract(m.token_usage_json, '$.requestType') IS NOT NULL AND json_extract(m.token_usage_json, '$.channel') IS NOT NULL AND json_extract(m.token_usage_json, '$.requestedMode') IS NOT NULL AND json_extract(m.token_usage_json, '$.resolvedMode') IS NOT NULL AND json_extract(m.token_usage_json, '$.mixedModels')=0 GROUP BY 1,2,3,4,5,6 ORDER BY 1,2,3,4,5,6"
    )?;
    let by_request_type = comparison.query_map(params![since], |row| Ok(json!({
        "requestType": row.get::<_, String>(0)?, "channel": row.get::<_, String>(1)?,
        "requestedMode": row.get::<_, String>(2)?, "resolvedMode": row.get::<_, String>(3)?,
        "provider": row.get::<_, String>(4)?, "model": row.get::<_, String>(5)?,
        "replies": row.get::<_, i64>(6)?, "timedReplies": row.get::<_, i64>(7)?,
        "avgTurnMs": row.get::<_, Option<f64>>(8)?, "useful": row.get::<_, i64>(9)?, "incorrect": row.get::<_, i64>(10)?
    })))?.collect::<Result<Vec<_>, _>>()?;

    let trace_rows = {
        let mut traces = conn.prepare(
            "SELECT m.turn_id, m.session_id, m.provider, m.model, m.token_usage_json, m.created_at, f.verdict FROM messages m LEFT JOIN message_feedback f ON f.message_id=m.id WHERE m.role='assistant' AND m.turn_id IS NOT NULL AND m.created_at >= ?1 ORDER BY m.created_at DESC LIMIT 30",
        )?;
        let rows = traces.query_map(params![since], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, Option<String>>(6)?,
            ))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let mut recent_traces = Vec::with_capacity(trace_rows.len());
    for (turn_id, session_id, provider, model, usage_json, created_at, feedback) in trace_rows {
        let usage: Value = usage_json
            .as_deref()
            .and_then(|raw| serde_json::from_str(raw).ok())
            .unwrap_or_else(|| json!({}));
        let tools = {
            let mut stmt = conn.prepare(
                "SELECT tool_name, status, started_at, CASE WHEN finished_at IS NULL THEN NULL ELSE MAX(0, CAST((julianday(finished_at)-julianday(started_at))*86400000 AS INTEGER)) END FROM tool_calls WHERE turn_id=?1 ORDER BY started_at ASC",
            )?;
            let rows = stmt.query_map(params![turn_id], |row| {
                Ok(json!({
                    "name": row.get::<_, String>(0)?,
                    "status": row.get::<_, String>(1)?,
                    "startedAt": row.get::<_, String>(2)?,
                    "durationMs": row.get::<_, Option<i64>>(3)?,
                }))
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        recent_traces.push(json!({
            "turnId": turn_id,
            "sessionId": session_id,
            "startedAt": created_at,
            "provider": provider,
            "model": model,
            "requestType": usage.get("requestType"),
            "channel": usage.get("channel"),
            "requestedMode": usage.get("requestedMode"),
            "resolvedMode": usage.get("resolvedMode"),
            "turnDurationMs": usage.get("turnDurationMs"),
            "feedback": feedback,
            "tools": tools,
        }));
    }

    Ok(Json(json!({
        "rangeDays": STATS_RANGE_DAYS,
        "byRequestType": by_request_type,
        "recentTraces": recent_traces,
        "byModel": by_model,
        "totalCalls": total_calls,
        "completed": completed,
        "failed": failed,
        "byRisk": by_risk,
        "byTool": by_tool,
        "recentFailures": recent_failures,
        "pendingConfirmations": pending_confirmations,
    })))
}
