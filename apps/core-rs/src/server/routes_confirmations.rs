use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Duration, Utc};
use lumard_language::{tr, trf};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::events::bus::LumardEvent;
use crate::tool_sdk::{RiskLevel, ToolOutcome};
use crate::util::{new_id, now};

use super::error::ApiError;
use super::routes_tools::execute_audited_tool_for_channel;
use super::{publish_event, SharedState};

/// `dangerous` gets a shorter window than `write` — same confirmation
/// engine, less time to leave a sensitive action hanging.
fn ttl_minutes(risk: RiskLevel) -> i64 {
    match risk {
        RiskLevel::Dangerous => 2,
        _ => 5,
    }
}

#[derive(Debug, Clone)]
struct ConfirmationRow {
    id: String,
    tool_name: String,
    description: String,
    risk: String,
    channel: String,
    input_json: String,
    expires_at: String,
    confirmed_at: Option<String>,
    rejected_at: Option<String>,
    confirmed_by: Option<String>,
}

impl ConfirmationRow {
    fn from_row(row: &rusqlite::Row) -> rusqlite::Result<ConfirmationRow> {
        Ok(ConfirmationRow {
            id: row.get("id")?,
            tool_name: row.get("tool_name")?,
            description: row.get("description")?,
            risk: row.get("risk")?,
            channel: row.get("channel")?,
            input_json: row.get("input_json")?,
            expires_at: row.get("expires_at")?,
            confirmed_at: row.get("confirmed_at")?,
            rejected_at: row.get("rejected_at")?,
            confirmed_by: row.get("confirmed_by")?,
        })
    }
}

/// Confirmation status is derived, not stored — confirmedAt wins, then
/// rejectedAt, then a TTL comparison.
fn status_of(row: &ConfirmationRow) -> &'static str {
    if row.confirmed_at.is_some() {
        return "confirmed";
    }
    if row.rejected_at.is_some() {
        return "rejected";
    }
    let expires_at: DateTime<Utc> = row.expires_at.parse().unwrap_or_else(|_| Utc::now());
    if expires_at < Utc::now() {
        "expired"
    } else {
        "pending"
    }
}

/// Mirrors toConfirmationView.
fn to_view(row: &ConfirmationRow) -> Value {
    json!({
        "id": row.id,
        "toolName": row.tool_name,
        "description": row.description,
        "risk": row.risk,
        "channel": row.channel,
        "expiresAt": row.expires_at,
        "confirmedAt": row.confirmed_at,
        "rejectedAt": row.rejected_at,
        "confirmedBy": row.confirmed_by,
        "status": status_of(row),
    })
}

pub async fn list_confirmations(
    State(state): State<SharedState>,
) -> Result<Json<Vec<Value>>, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let mut stmt = conn.prepare("SELECT * FROM confirmations ORDER BY expires_at DESC")?;
    let rows = stmt
        .query_map([], ConfirmationRow::from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(rows.iter().map(to_view).collect()))
}

pub(crate) fn pending_confirmation_views(state: &SharedState) -> Vec<Value> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let Ok(mut stmt) = conn.prepare("SELECT * FROM confirmations ORDER BY expires_at DESC") else {
        return Vec::new();
    };
    stmt.query_map([], ConfirmationRow::from_row)
        .map(|rows| {
            rows.filter_map(Result::ok)
                .filter(|row| status_of(row) == "pending")
                .map(|row| to_view(&row))
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestConfirmationInput {
    pub description: String,
    #[serde(default)]
    pub input: Value,
    #[serde(default)]
    pub session_id: Option<String>,
}

/// Mirrors confirmationActionHash: sha256("toolName:JSON(input)"). Read
/// back by `find_pending_duplicate` so the same action never has two live
/// confirmations on one channel.
fn action_hash(tool_name: &str, input: &Value) -> String {
    let mut hasher = Sha256::new();
    hasher.update(format!("{tool_name}:{input}"));
    format!("{:x}", hasher.finalize())
}

/// A pending, unexpired confirmation for the very same action on the same
/// channel. A model that repeats a call (same round or the next one) would
/// otherwise open one confirmation — and one Telegram prompt — per
/// repetition for a single thing the user has to decide. Confirmed, rejected
/// or expired rows never match, so asking again later still works.
fn find_pending_duplicate(
    state: &SharedState,
    hash: &str,
    channel: &str,
) -> Result<Option<ConfirmationRow>, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let existing = conn
        .query_row(
            "SELECT * FROM confirmations WHERE action_hash = ?1 AND channel = ?2 AND confirmed_at IS NULL AND rejected_at IS NULL AND expires_at > ?3 ORDER BY expires_at DESC LIMIT 1",
            params![hash, channel, Utc::now().to_rfc3339()],
            ConfirmationRow::from_row,
        )
        .optional()?;
    Ok(existing)
}

pub(crate) fn create_pending_confirmation(
    state: &SharedState,
    tool_name: &str,
    input: Value,
    description: String,
    session_id: Option<String>,
) -> Result<Value, ApiError> {
    let tool = state.tools.get(tool_name).ok_or_else(|| {
        ApiError::not_found(
            "TOOL_NOT_FOUND",
            tr("Ferramenta não encontrada.", "Tool not found."),
        )
    })?;
    if tool.risk() == crate::tool_sdk::RiskLevel::Read {
        return Err(ApiError::bad_request(
            "TOOL_DOES_NOT_REQUIRE_CONFIRMATION",
            tr(
                "Ferramentas de leitura não passam por confirmação.",
                "Read tools do not go through confirmation.",
            ),
        ));
    }
    if tool.requires_local_control() {
        return Err(ApiError::bad_request(
            "TOOL_NOT_CONFIRMABLE",
            tr(
                "Esta ferramenta é liberada pelo Controle local.",
                "This tool is allowed by Local control.",
            ),
        ));
    }
    let description = description.trim().to_string();
    if description.is_empty() || description.chars().count() > 400 {
        return Err(ApiError::invalid_request(tr(
            "description deve ter entre 1 e 400 caracteres",
            "description must have between 1 and 400 characters",
        )));
    }
    let row = ConfirmationRow {
        id: new_id(),
        tool_name: tool.name().to_string(),
        description,
        risk: tool.risk().as_str().to_string(),
        channel: super::routes_tools::channel_for_session(state, session_id.as_deref()).to_string(),
        input_json: input.to_string(),
        expires_at: (Utc::now() + Duration::minutes(ttl_minutes(tool.risk()))).to_rfc3339(),
        confirmed_at: None,
        rejected_at: None,
        confirmed_by: None,
    };
    let hash = action_hash(&row.tool_name, &input);
    if let Some(existing) = find_pending_duplicate(state, &hash, &row.channel)? {
        return Ok(to_view(&existing));
    }
    {
        let conn = state.db.lock().expect("db mutex poisoned");
        conn.execute(
            "INSERT INTO confirmations (id, action_hash, description, risk, channel, tool_name, input_json, expires_at, confirmed_at, rejected_at, confirmed_by) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,NULL,NULL,NULL)",
            params![row.id, hash, row.description, row.risk, row.channel, row.tool_name, row.input_json, row.expires_at],
        )?;
    }
    publish_event(
        state,
        LumardEvent::new(
            "system.notification",
            session_id,
            json!({ "message": trf!("Confirmação pendente: {}", "Pending confirmation: {}", row.description), "confirmation": true, "confirmationId": row.id, "description": row.description, "toolName": row.tool_name, "risk": row.risk }),
        ),
    );
    Ok(to_view(&row))
}

pub async fn request_confirmation(
    State(state): State<SharedState>,
    Path(name): Path<String>,
    Json(input): Json<RequestConfirmationInput>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let description = input.description.trim().to_string();
    if description.is_empty() || description.chars().count() > 400 {
        return Err(ApiError::invalid_request(tr(
            "description deve ter entre 1 e 400 caracteres",
            "description must have between 1 and 400 characters",
        )));
    }

    let tool = state.tools.get(&name).ok_or_else(|| {
        ApiError::not_found(
            "TOOL_NOT_FOUND",
            tr("Ferramenta não encontrada.", "Tool not found."),
        )
    })?;
    if tool.risk() == crate::tool_sdk::RiskLevel::Read {
        return Err(ApiError::bad_request(
            "TOOL_DOES_NOT_REQUIRE_CONFIRMATION",
            tr(
                "Ferramentas de leitura não passam por confirmação; use a rota de execução direta.",
                "Read tools do not go through confirmation; use the direct execution route.",
            ),
        ));
    }
    if tool.requires_local_control() {
        return Err(ApiError::bad_request(
            "TOOL_NOT_CONFIRMABLE",
            tr(
                "Esta ferramenta é liberada pelo Controle local, não por confirmação manual.",
                "This tool is allowed by Local control, not by manual confirmation.",
            ),
        ));
    }

    let row = ConfirmationRow {
        id: new_id(),
        tool_name: tool.name().to_string(),
        description,
        risk: tool.risk().as_str().to_string(),
        channel: super::routes_tools::channel_for_session(&state, input.session_id.as_deref())
            .to_string(),
        input_json: input.input.to_string(),
        expires_at: (Utc::now() + Duration::minutes(ttl_minutes(tool.risk()))).to_rfc3339(),
        confirmed_at: None,
        rejected_at: None,
        confirmed_by: None,
    };
    let hash = action_hash(&row.tool_name, &input.input);
    if let Some(existing) = find_pending_duplicate(&state, &hash, &row.channel)? {
        return Ok((StatusCode::OK, Json(to_view(&existing))));
    }

    {
        let conn = state.db.lock().expect("db mutex poisoned");
        conn.execute(
            "INSERT INTO confirmations (id, action_hash, description, risk, channel, tool_name, input_json, expires_at, confirmed_at, rejected_at, confirmed_by) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,NULL,NULL,NULL)",
            params![row.id, hash, row.description, row.risk, row.channel, row.tool_name, row.input_json, row.expires_at],
        )?;
    }

    let payload = json!({ "message": trf!("Confirmação pendente: {}", "Pending confirmation: {}", row.description), "confirmation": true, "confirmationId": row.id, "toolName": row.tool_name, "risk": row.risk });
    publish_event(
        &state,
        LumardEvent::new("system.notification", input.session_id, payload),
    );

    Ok((StatusCode::CREATED, Json(to_view(&row))))
}

fn load_confirmation(state: &SharedState, id: &str) -> Result<ConfirmationRow, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    conn.query_row(
        "SELECT * FROM confirmations WHERE id = ?1",
        params![id],
        ConfirmationRow::from_row,
    )
    .optional()
    .map_err(ApiError::from)?
    .ok_or_else(|| {
        ApiError::not_found(
            "CONFIRMATION_NOT_FOUND",
            tr("Confirmação não encontrada.", "Confirmation not found."),
        )
    })
}

fn not_pending_error(status: &str) -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "CONFIRMATION_NOT_PENDING",
        trf!(
            "Esta confirmação já não está pendente. (status: {status})",
            "This confirmation is no longer pending. (status: {status})"
        ),
    )
}

#[cfg(test)]
pub(crate) async fn confirm_id(
    state: &SharedState,
    id: &str,
    confirm_text: Option<&str>,
) -> Result<(StatusCode, Value), ApiError> {
    confirm_id_by(state, id, "user", confirm_text).await
}

/// The Telegram chat is allowlisted to the user, so it confirms actions from
/// any channel — a routine or proactive nudge prepared while he's away is
/// exactly what he needs to answer from there — like the desktop and voice
/// already do. `confirmed_by` keeps which channel approved it in the audit.
pub(crate) async fn confirm_telegram_id(
    state: &SharedState,
    id: &str,
    confirm_text: Option<&str>,
) -> Result<(StatusCode, Value), ApiError> {
    confirm_id_by(state, id, "user:telegram", confirm_text).await
}

/// A `dangerous` confirmation also needs `confirm_text` to match the tool's
/// name (case-insensitive) — the typed-confirmation friction `write` doesn't
/// need. Checked before anything is mutated, so a wrong/missing text leaves
/// the confirmation pending for another attempt instead of burning it.
fn confirm_text_matches(row: &ConfirmationRow, confirm_text: Option<&str>) -> bool {
    if row.risk != RiskLevel::Dangerous.as_str() {
        return true;
    }
    confirm_text.is_some_and(|text| text.trim().eq_ignore_ascii_case(&row.tool_name))
}

async fn confirm_id_by(
    state: &SharedState,
    id: &str,
    confirmed_by: &str,
    confirm_text: Option<&str>,
) -> Result<(StatusCode, Value), ApiError> {
    let row = load_confirmation(state, id)?;
    let status = status_of(&row);
    if status != "pending" {
        return Err(not_pending_error(status));
    }
    if !confirm_text_matches(&row, confirm_text) {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "CONFIRMATION_TEXT_MISMATCH",
            trf!(
                "Esta é uma ação sensível: confirme digitando o nome exato da ferramenta ({}).",
                "This is a sensitive action: confirm by typing the exact tool name ({}).",
                row.tool_name
            ),
        ));
    }

    let confirmed_at = now();
    {
        let conn = state.db.lock().expect("db mutex poisoned");
        conn.execute(
            "UPDATE confirmations SET confirmed_at=?1, confirmed_by=?2 WHERE id=?3",
            params![confirmed_at, confirmed_by, row.id],
        )?;
    }

    let parsed_input: Value = serde_json::from_str(&row.input_json).unwrap_or(json!({}));
    let Some((tool_call_id, outcome)) = execute_audited_tool_for_channel(
        state,
        &row.tool_name,
        parsed_input,
        Some(row.id.clone()),
        &row.channel,
    )
    .await
    else {
        return Err(ApiError::not_found(
            "TOOL_NOT_FOUND",
            tr("Ferramenta não encontrada.", "Tool not found."),
        ));
    };

    {
        let conn = state.db.lock().expect("db mutex poisoned");
        conn.execute(
            "UPDATE confirmations SET input_json='{}' WHERE id=?1",
            params![row.id],
        )?;
    }

    let mut resolved = row.clone();
    resolved.confirmed_at = Some(confirmed_at);
    resolved.confirmed_by = Some(confirmed_by.to_string());

    let (status_code, mut outcome_json) = match outcome {
        ToolOutcome::Ok { data, summary } => (
            StatusCode::OK,
            json!({ "ok": true, "data": data, "summary": summary }),
        ),
        ToolOutcome::Err {
            code,
            message,
            summary,
        } => (
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({ "ok": false, "code": code, "message": message, "summary": summary }),
        ),
    };
    outcome_json["toolCallId"] = json!(tool_call_id);
    outcome_json["confirmation"] = to_view(&resolved);

    Ok((status_code, outcome_json))
}

/// Voice confirms like the desktop does (no channel restriction) and never
/// passes a typed tool name, so a `dangerous` confirmation can't be
/// accepted by voice — it stays pending for the screen.
pub(crate) async fn confirm_voice_id(
    state: &SharedState,
    id: &str,
) -> Result<(StatusCode, Value), ApiError> {
    confirm_id_by(state, id, "user:voice", None).await
}

pub(crate) fn reject_id(state: &SharedState, id: &str) -> Result<Value, ApiError> {
    let row = load_confirmation(state, id)?;
    let status = status_of(&row);
    if status != "pending" {
        return Err(not_pending_error(status));
    }

    let rejected_at = now();
    {
        let conn = state.db.lock().expect("db mutex poisoned");
        conn.execute(
            "UPDATE confirmations SET rejected_at=?1, input_json='{}' WHERE id=?2",
            params![rejected_at, row.id],
        )?;
    }

    let mut resolved = row;
    resolved.rejected_at = Some(rejected_at);

    Ok(json!({ "confirmation": to_view(&resolved) }))
}

/// `body` is read as raw bytes, not `Json<T>`, so this stays backward
/// compatible with every existing caller that confirms a `write` action
/// with no body at all — only a `dangerous` confirmation needs `confirmText`
/// in it.
pub async fn confirm_confirmation(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    remote: Option<axum::extract::Extension<super::remote::RemoteOrigin>>,
    body: axum::body::Bytes,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let confirm_text = confirm_text_from_body(&body);
    let confirmed_by = if remote.is_some() {
        "user:remote"
    } else {
        "user"
    };
    let (status, value) = confirm_id_by(&state, &id, confirmed_by, confirm_text.as_deref()).await?;
    Ok((status, Json(value)))
}

fn confirm_text_from_body(body: &[u8]) -> Option<String> {
    if body.is_empty() {
        return None;
    }
    serde_json::from_slice::<Value>(body)
        .ok()?
        .get("confirmText")
        .and_then(Value::as_str)
        .map(str::to_string)
}

pub async fn reject_confirmation(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    Ok(Json(reject_id(&state, &id)?))
}

#[cfg(test)]
mod telegram_cross_channel_tests {
    use super::*;
    use crate::browser::BrowserClient;
    use crate::config::Config;
    use crate::events::bus::EventBus;
    use crate::local::terminal::TerminalManager;
    use crate::obsidian::ObsidianClient;
    use crate::server::AppState;
    use crate::telegram::TelegramClient;
    use crate::tool_sdk::{LumardTool, ToolContext, ToolRegistry};
    use async_trait::async_trait;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    struct Fake(&'static str, RiskLevel);
    #[async_trait]
    impl LumardTool for Fake {
        fn name(&self) -> &'static str {
            self.0
        }
        fn description(&self) -> &'static str {
            "test-only"
        }
        fn risk(&self) -> RiskLevel {
            self.1
        }
        fn timeout_ms(&self) -> u64 {
            1_000
        }
        async fn execute(&self, _ctx: &ToolContext, _input: Value) -> ToolOutcome {
            ToolOutcome::ok(json!({}), "feito")
        }
    }

    fn test_state() -> SharedState {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("lumard.db");
        std::mem::forget(dir);
        let conn = crate::db::open(&db_path).expect("open db");
        let timestamp = now();
        conn.execute(
            "INSERT INTO sessions (id, title, channel, status, started_at, created_at, updated_at) VALUES ('routine', 'Rotina', 'system', 'active', ?1, ?1, ?1)",
            params![timestamp],
        )
        .unwrap();
        let config = Config::test_default();
        let mut tools = ToolRegistry::new();
        tools.register(Arc::new(Fake("test.write", RiskLevel::Write)));
        tools.register(Arc::new(Fake("test.dangerous", RiskLevel::Dangerous)));
        Arc::new(AppState {
            token: "test".to_string(),
            db: Arc::new(Mutex::new(conn)),
            bus: EventBus::new(),
            config: config.clone(),
            tools,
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

    fn pending(state: &SharedState, tool: &str) -> String {
        create_pending_confirmation(
            state,
            tool,
            json!({}),
            format!("Confirmar {tool}"),
            Some("routine".to_string()),
        )
        .expect("create confirmation")["id"]
            .as_str()
            .unwrap()
            .to_string()
    }

    #[tokio::test]
    async fn telegram_confirms_a_write_prepared_by_a_routine_and_audits_who_approved() {
        let state = test_state();
        let id = pending(&state, "test.write");
        assert_eq!(load_confirmation(&state, &id).unwrap().channel, "desktop");

        let (status, value) = confirm_telegram_id(&state, &id, None).await.unwrap();

        assert!(status.is_success());
        assert_eq!(value["confirmation"]["confirmedBy"], "user:telegram");
        let audited: Option<String> = state
            .db
            .lock()
            .unwrap()
            .query_row(
                "SELECT confirmation_id FROM tool_calls WHERE tool_name='test.write'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(audited.as_deref(), Some(id.as_str()));
    }

    #[tokio::test]
    async fn telegram_still_needs_the_typed_tool_name_for_a_dangerous_action() {
        let state = test_state();
        let id = pending(&state, "test.dangerous");

        let error = confirm_telegram_id(&state, &id, None).await.unwrap_err();
        assert_eq!(error.code, "CONFIRMATION_TEXT_MISMATCH");
        assert_eq!(
            status_of(&load_confirmation(&state, &id).unwrap()),
            "pending"
        );

        let (status, _) = confirm_telegram_id(&state, &id, Some("test.dangerous"))
            .await
            .unwrap();
        assert!(status.is_success());
    }

    #[tokio::test]
    async fn an_expired_confirmation_cannot_be_confirmed_from_telegram() {
        let state = test_state();
        let id = pending(&state, "test.write");
        state
            .db
            .lock()
            .unwrap()
            .execute(
                "UPDATE confirmations SET expires_at=?1 WHERE id=?2",
                params![(Utc::now() - Duration::minutes(1)).to_rfc3339(), id],
            )
            .unwrap();

        let error = confirm_telegram_id(&state, &id, None).await.unwrap_err();
        assert_eq!(error.code, "CONFIRMATION_NOT_PENDING");
    }

    #[tokio::test]
    async fn telegram_rejects_a_desktop_confirmation() {
        let state = test_state();
        let id = pending(&state, "test.write");
        reject_id(&state, &id).unwrap();
        assert_eq!(
            status_of(&load_confirmation(&state, &id).unwrap()),
            "rejected"
        );
    }

    fn pending_with(state: &SharedState, tool: &str, input: Value) -> Value {
        create_pending_confirmation(
            state,
            tool,
            input,
            format!("Confirmar {tool}"),
            Some("routine".to_string()),
        )
        .expect("create confirmation")
    }

    fn confirmation_events(state: &SharedState) -> i64 {
        state
            .db
            .lock()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM events WHERE type='system.notification' AND payload_json LIKE '%\"confirmation\":true%'",
                [],
                |row| row.get(0),
            )
            .unwrap()
    }

    #[test]
    fn repeating_the_same_action_reuses_one_pending_confirmation_and_one_event() {
        let state = test_state();
        let first = pending_with(&state, "test.write", json!({ "a": 1 }));
        let second = pending_with(&state, "test.write", json!({ "a": 1 }));
        let third = pending_with(&state, "test.write", json!({ "a": 1 }));

        assert_eq!(first["id"], second["id"]);
        assert_eq!(first["id"], third["id"]);
        assert_eq!(confirmation_events(&state), 1);
        let rows: i64 = state
            .db
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM confirmations", [], |row| row.get(0))
            .unwrap();
        assert_eq!(rows, 1);
    }

    #[test]
    fn a_different_input_is_a_different_action_with_its_own_confirmation() {
        let state = test_state();
        let first = pending_with(&state, "test.write", json!({ "a": 1 }));
        let second = pending_with(&state, "test.write", json!({ "a": 2 }));

        assert_ne!(first["id"], second["id"]);
        assert_eq!(confirmation_events(&state), 2);
    }

    #[test]
    fn the_same_action_can_be_asked_again_after_it_was_rejected_or_expired() {
        let state = test_state();
        let first = pending_with(&state, "test.write", json!({}));
        reject_id(&state, first["id"].as_str().unwrap()).unwrap();
        let second = pending_with(&state, "test.write", json!({}));
        assert_ne!(first["id"], second["id"]);

        state
            .db
            .lock()
            .unwrap()
            .execute(
                "UPDATE confirmations SET expires_at=?1 WHERE id=?2",
                params![
                    (Utc::now() - Duration::minutes(1)).to_rfc3339(),
                    second["id"].as_str().unwrap()
                ],
            )
            .unwrap();
        let third = pending_with(&state, "test.write", json!({}));
        assert_ne!(second["id"], third["id"]);
        assert_eq!(confirmation_events(&state), 3);
    }
}
