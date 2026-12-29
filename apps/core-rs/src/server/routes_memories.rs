use axum::extract::{Path, State};
use axum::Json;
use lumard_language::{tr, trf};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::events::bus::LumardEvent;
use crate::util::{new_id, now};

use super::error::ApiError;
use super::{publish_event, SharedState};

const VALID_CATEGORIES: [&str; 9] = [
    "identity",
    "preference",
    "procedure",
    "project",
    "decision",
    "person",
    "idea",
    "pending",
    "knowledge",
];

/// Explicit column list (never `memories.*`/`sessions.*`) because both
/// tables have a `title` column — aliasing the joined one avoids any
/// ambiguity in `row.get("...")` lookups by name.
pub(crate) const MEMORY_SELECT: &str = "SELECT memories.id, memories.category, memories.title, memories.content, memories.source_session_id, sessions.title AS source_session_title, memories.basis, memories.evidence, memories.source_message_id, memories.created_at, memories.updated_at FROM memories LEFT JOIN sessions ON sessions.id = memories.source_session_id";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    pub id: String,
    pub category: String,
    pub title: String,
    pub content: String,
    pub source_session_id: Option<String>,
    pub source_session_title: Option<String>,
    /// `None` when the user wrote it himself; `explicit`/`inferred` when
    /// Lumard proposed it from `evidence` (his quoted words) and he
    /// confirmed it — see `tools::memory`.
    pub basis: Option<String>,
    pub evidence: Option<String>,
    pub source_message_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl Memory {
    pub(crate) fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Memory {
            id: row.get("id")?,
            category: row.get("category")?,
            title: row.get("title")?,
            content: row.get("content")?,
            source_session_id: row.get("source_session_id")?,
            source_session_title: row.get("source_session_title")?,
            basis: row.get("basis")?,
            evidence: row.get("evidence")?,
            source_message_id: row.get("source_message_id")?,
            created_at: row.get("created_at")?,
            updated_at: row.get("updated_at")?,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateMemoryInput {
    pub category: String,
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub source_session_id: Option<String>,
}

pub async fn list_memories(
    State(state): State<SharedState>,
) -> Result<Json<Vec<Memory>>, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let mut stmt = conn.prepare(&format!(
        "{MEMORY_SELECT} ORDER BY memories.updated_at DESC"
    ))?;
    let memories = stmt
        .query_map([], Memory::from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(memories))
}

pub async fn create_memory(
    State(state): State<SharedState>,
    Json(input): Json<CreateMemoryInput>,
) -> Result<(axum::http::StatusCode, Json<Memory>), ApiError> {
    if !VALID_CATEGORIES.contains(&input.category.as_str()) {
        return Err(ApiError::invalid_request(tr(
            "category inválida",
            "invalid category",
        )));
    }
    let title = input.title.trim().to_string();
    if title.is_empty() || title.chars().count() > 120 {
        return Err(ApiError::invalid_request(tr(
            "title deve ter entre 1 e 120 caracteres",
            "title must have between 1 and 120 characters",
        )));
    }
    let content = input.content.trim().to_string();
    if content.is_empty() || content.chars().count() > 10_000 {
        return Err(ApiError::invalid_request(tr(
            "content deve ter entre 1 e 10000 caracteres",
            "content must have between 1 and 10000 characters",
        )));
    }

    let conn = state.db.lock().expect("db mutex poisoned");
    let source_session_title = match input.source_session_id.as_deref() {
        Some(session_id) => Some(
            conn.query_row(
                "SELECT title FROM sessions WHERE id = ?1",
                params![session_id],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .ok_or_else(|| {
                ApiError::not_found(
                    "SESSION_NOT_FOUND",
                    tr(
                        "Sessão de origem não encontrada.",
                        "Source session not found.",
                    ),
                )
            })?,
        ),
        None => None,
    };

    let timestamp = now();
    let memory = Memory {
        id: new_id(),
        category: input.category,
        title,
        content,
        source_session_id: input.source_session_id,
        source_session_title,
        basis: None,
        evidence: None,
        source_message_id: None,
        created_at: timestamp.clone(),
        updated_at: timestamp,
    };

    conn.execute(
        "INSERT INTO memories (id, category, title, content, source_session_id, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![memory.id, memory.category, memory.title, memory.content, memory.source_session_id, memory.created_at, memory.updated_at],
    )?;
    drop(conn);

    publish_event(
        &state,
        LumardEvent::new(
            "system.notification",
            None,
            json!({ "message": trf!("Memória salva: {}", "Memory saved: {}", memory.title) }),
        ),
    );
    Ok((axum::http::StatusCode::CREATED, Json(memory)))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateMemoryInput {
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
}

pub async fn update_memory(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(input): Json<UpdateMemoryInput>,
) -> Result<Json<Memory>, ApiError> {
    if input.category.is_none() && input.title.is_none() && input.content.is_none() {
        return Err(ApiError::invalid_request(tr(
            "nenhum campo para atualizar",
            "no field to update",
        )));
    }
    if let Some(ref category) = input.category {
        if !VALID_CATEGORIES.contains(&category.as_str()) {
            return Err(ApiError::invalid_request(tr(
                "category inválida",
                "invalid category",
            )));
        }
    }
    if let Some(ref title) = input.title {
        if title.trim().is_empty() || title.trim().chars().count() > 120 {
            return Err(ApiError::invalid_request(tr(
                "title deve ter entre 1 e 120 caracteres",
                "title must have between 1 and 120 characters",
            )));
        }
    }
    if let Some(ref content) = input.content {
        if content.trim().is_empty() || content.trim().chars().count() > 10_000 {
            return Err(ApiError::invalid_request(tr(
                "content deve ter entre 1 e 10000 caracteres",
                "content must have between 1 and 10000 characters",
            )));
        }
    }

    let conn = state.db.lock().expect("db mutex poisoned");
    let mut memory = conn
        .query_row(
            &format!("{MEMORY_SELECT} WHERE memories.id = ?1"),
            params![id],
            Memory::from_row,
        )
        .optional()?
        .ok_or_else(|| {
            ApiError::not_found(
                "MEMORY_NOT_FOUND",
                tr("Memória não encontrada.", "Memory not found."),
            )
        })?;
    // The user rewriting the text himself is the strongest correction there
    // is: from then on it's his own words, not Lumard's reading of a quote.
    if input.title.is_some() || input.content.is_some() {
        memory.basis = None;
        memory.evidence = None;
        memory.source_message_id = None;
    }
    if let Some(category) = input.category {
        memory.category = category;
    }
    if let Some(title) = input.title {
        memory.title = title.trim().to_string();
    }
    if let Some(content) = input.content {
        memory.content = content.trim().to_string();
    }
    memory.updated_at = now();
    conn.execute(
        "UPDATE memories SET category=?1, title=?2, content=?3, basis=?4, evidence=?5, source_message_id=?6, updated_at=?7 WHERE id=?8",
        params![
            memory.category,
            memory.title,
            memory.content,
            memory.basis,
            memory.evidence,
            memory.source_message_id,
            memory.updated_at,
            memory.id
        ],
    )?;
    drop(conn);

    publish_event(
        &state,
        LumardEvent::new(
            "system.notification",
            None,
            json!({ "message": trf!("Memória atualizada: {}", "Memory updated: {}", memory.title) }),
        ),
    );
    Ok(Json(memory))
}

pub async fn delete_memory(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<axum::http::StatusCode, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let title: Option<String> = conn
        .query_row(
            "SELECT title FROM memories WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()?;
    let title = title.ok_or_else(|| {
        ApiError::not_found(
            "MEMORY_NOT_FOUND",
            tr("Memória não encontrada.", "Memory not found."),
        )
    })?;
    conn.execute("DELETE FROM memories WHERE id = ?1", params![id])?;
    drop(conn);

    publish_event(
        &state,
        LumardEvent::new(
            "system.notification",
            None,
            json!({ "message": trf!("Memória removida: {}", "Memory removed: {}", title) }),
        ),
    );
    Ok(axum::http::StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod provenance_tests {
    use super::*;
    use crate::browser::BrowserClient;
    use crate::config::Config;
    use crate::events::bus::EventBus;
    use crate::local::terminal::TerminalManager;
    use crate::obsidian::ObsidianClient;
    use crate::server::routes_confirmations::{confirm_id, create_pending_confirmation, reject_id};
    use crate::server::AppState;
    use crate::telegram::TelegramClient;
    use crate::tool_sdk::ToolRegistry;
    use crate::tools::memory::MemorySaveTool;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    fn test_state() -> SharedState {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("lumard.db");
        std::mem::forget(dir);
        let conn = crate::db::open(&db_path).expect("open db");
        conn.execute(
            "INSERT INTO sessions (id, title, channel, status, started_at, created_at, updated_at) VALUES ('s1', 'Conversa', 'desktop', 'active', ?1, ?1, ?1)",
            params![now()],
        )
        .unwrap();
        let db = Arc::new(Mutex::new(conn));
        let config = Config::test_default();
        let mut tools = ToolRegistry::new();
        tools.register(Arc::new(MemorySaveTool { db: db.clone() }));
        Arc::new(AppState {
            token: "test".to_string(),
            db,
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

    fn proposal() -> serde_json::Value {
        json!({
            "category": "decision",
            "title": "Banco do Lumard",
            "content": "Lumard fica em SQLite local por enquanto",
            "basis": "inferred",
            "evidence": "não quero migrar pro Postgres agora",
            "sourceSessionId": "s1",
            "sourceMessageId": "m1",
        })
    }

    fn propose(state: &SharedState) -> String {
        create_pending_confirmation(
            state,
            "memory.save",
            proposal(),
            "Salvar memória de decision (inferência)".to_string(),
            Some("s1".to_string()),
        )
        .expect("confirmation")["id"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn memories(state: &SharedState) -> Vec<Memory> {
        let conn = state.db.lock().unwrap();
        let mut statement = conn.prepare(MEMORY_SELECT).unwrap();
        statement
            .query_map([], Memory::from_row)
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap()
    }

    #[tokio::test]
    async fn nothing_is_saved_until_the_user_confirms_and_a_rejection_saves_nothing() {
        let state = test_state();
        let rejected = propose(&state);
        assert!(memories(&state).is_empty());
        reject_id(&state, &rejected).expect("reject");
        assert!(memories(&state).is_empty());

        let accepted = propose(&state);
        confirm_id(&state, &accepted, None).await.expect("confirm");

        let saved = memories(&state);
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].basis.as_deref(), Some("inferred"));
        assert_eq!(
            saved[0].evidence.as_deref(),
            Some("não quero migrar pro Postgres agora")
        );
        assert_eq!(saved[0].source_session_title.as_deref(), Some("Conversa"));
    }

    #[tokio::test]
    async fn user_rewriting_a_proposed_memory_makes_it_theirs() {
        let state = test_state();
        let id = propose(&state);
        confirm_id(&state, &id, None).await.expect("confirm");
        let memory_id = memories(&state)[0].id.clone();

        let _ = update_memory(
            State(state.clone()),
            Path(memory_id.clone()),
            Json(UpdateMemoryInput {
                category: Some("project".to_string()),
                title: None,
                content: None,
            }),
        )
        .await
        .expect("recategorize");
        assert_eq!(memories(&state)[0].basis.as_deref(), Some("inferred"));

        let Json(updated) = update_memory(
            State(state.clone()),
            Path(memory_id),
            Json(UpdateMemoryInput {
                category: None,
                title: None,
                content: Some(
                    "Lumard fica em SQLite; Postgres só quando houver multiusuário".to_string(),
                ),
            }),
        )
        .await
        .expect("rewrite");

        assert_eq!(updated.basis, None);
        assert_eq!(updated.evidence, None);
        assert_eq!(updated.source_message_id, None);
        assert_eq!(updated.source_session_id.as_deref(), Some("s1"));
    }
}
