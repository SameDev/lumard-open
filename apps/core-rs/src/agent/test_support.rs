use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::browser::BrowserClient;
use crate::config::Config;
use crate::events::bus::EventBus;
use crate::local::terminal::TerminalManager;
use crate::obsidian::ObsidianClient;
use crate::server::{AppState, SharedState};
use crate::telegram::TelegramClient;
use crate::tool_sdk::ToolRegistry;

/// No LLM provider configured at all (`Config::test_default()`), so any
/// summarization attempt fails via `LlmRouter::select` before it could
/// ever make a network call — exactly the resilience this module's
/// tests rely on to stay deterministic and offline.
pub(super) fn test_state() -> SharedState {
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
