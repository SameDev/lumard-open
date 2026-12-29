use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use lumard_core::browser::BrowserClient;
use lumard_core::config::Config;
use lumard_core::events::bus::EventBus;
use lumard_core::llm::LlmRouter;
use lumard_core::local::terminal::TerminalManager;
use lumard_core::obsidian::ObsidianClient;
use lumard_core::server::AppState;
use lumard_core::telegram::TelegramClient;
use lumard_core::tool_sdk::ToolRegistry;
use lumard_core::tools::git_diff::GitDiffTool;
use lumard_core::tools::git_status::GitStatusTool;
use lumard_core::tools::project_context::ProjectGetContextTool;
use lumard_core::tools::system_status::SystemGetStatusTool;
use lumard_core::tools::ToolServices;

use async_trait::async_trait;
use lumard_core::tool_sdk::{LumardTool, RiskLevel, ToolContext, ToolOutcome};

/// A write-risk tool with no real effect, registered only in tests to
/// exercise the /v1/tools/:name/execute risk gate (real tools today are all
/// read-only, so there's nothing else to assert the 403 against).
pub struct FakeWriteTool;

#[async_trait]
impl LumardTool for FakeWriteTool {
    fn name(&self) -> &'static str {
        "test.fake_write"
    }
    fn description(&self) -> &'static str {
        "test-only tool"
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }
    fn timeout_ms(&self) -> u64 {
        1_000
    }
    async fn execute(&self, _ctx: &ToolContext, _input: serde_json::Value) -> ToolOutcome {
        ToolOutcome::ok(serde_json::json!({}), "noop")
    }
}

/// A dangerous-risk tool with no real effect, registered only in tests to
/// exercise the typed-confirmation friction `dangerous` requires on top of
/// the ordinary confirmation flow `FakeWriteTool` already covers.
pub struct FakeDangerousTool;

#[async_trait]
impl LumardTool for FakeDangerousTool {
    fn name(&self) -> &'static str {
        "test.fake_dangerous"
    }
    fn description(&self) -> &'static str {
        "test-only tool"
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Dangerous
    }
    fn timeout_ms(&self) -> u64 {
        1_000
    }
    async fn execute(&self, _ctx: &ToolContext, _input: serde_json::Value) -> ToolOutcome {
        ToolOutcome::ok(serde_json::json!({}), "noop")
    }
}

#[allow(dead_code)]
pub fn test_state(token: &str) -> Arc<AppState> {
    test_state_with(token, |_, _, _, _| {})
}

/// Same state, with a hook to register extra tools that need the DB or the
/// event bus.
#[allow(dead_code)]
pub fn test_state_with(
    token: &str,
    register: impl FnOnce(&mut ToolRegistry, &Arc<Mutex<rusqlite::Connection>>, &EventBus, &Config),
) -> Arc<AppState> {
    let dir = tempfile::tempdir().expect("tempdir");
    let data_dir = dir.path().to_path_buf();
    let db_path = data_dir.join("lumard.db");
    // leak the tempdir so its files outlive the test's DB connection
    std::mem::forget(dir);
    let conn = lumard_core::db::open(&db_path).expect("open db");
    let db = Arc::new(Mutex::new(conn));

    let config = Config {
        host: "127.0.0.1".to_string(),
        port: 0,
        log_level: "info".to_string(),
        data_dir: data_dir.clone(),
        database_path: db_path,
        local_token_path: PathBuf::new(),
        remote_token_path: PathBuf::new(),
        remote_addrs: Vec::new(),
        skills_dir: PathBuf::new(),
        skill_dirs: Vec::new(),
        auth_token_env: String::new(),
        llm_mode: "auto".to_string(),
        chromium_path: String::new(),
        ollama_base_url: "http://127.0.0.1:11434".to_string(),
        ollama_model: "qwen3:8b".to_string(),
        openai_api_key: String::new(),
        openai_base_url: "https://api.openai.com/v1".to_string(),
        openai_model: String::new(),
        openai_model_fast: String::new(),
        openai_model_think: String::new(),
        anthropic_api_key: String::new(),
        anthropic_base_url: "https://api.anthropic.com".to_string(),
        anthropic_model: String::new(),
        gemini_api_key: String::new(),
        gemini_base_url: "https://generativelanguage.googleapis.com".to_string(),
        gemini_model: String::new(),
        spotify_client_id: String::new(),
        spotify_client_secret: String::new(),
        spotify_user_id: String::new(),
        proactive_enabled: false,
        agent_wait_minutes: 3,
        env_file_error: None,
        whisper_cpp_path: String::new(),
        whisper_model_path: String::new(),
        whisper_language: "pt".to_string(),
        piper_path: String::new(),
        piper_model_path: String::new(),
        piper_model_config_path: String::new(),
        piper_noise_scale: 0.85,
        piper_noise_w: 1.0,
        piper_length_scale: 0.95,
        piper_sentence_silence: 0.2,
        obsidian_vault_path: String::new(),
        telegram_api_base_url: "https://api.telegram.org".to_string(),
        telegram_bot_token: String::new(),
        telegram_chat_id: String::new(),
        filesystem_allowed_paths: Vec::new(),
        github_token: String::new(),
        clickup_api_token: String::new(),
        wol_devices: String::new(),
        tts_engine: "piper".to_string(),
        kokoro_url: String::new(),
        kokoro_voice: "pm_alex".to_string(),
        kokoro_voice_en: "am_michael".to_string(),
        piper_model_path_en: String::new(),
        piper_model_config_path_en: String::new(),
        kokoro_speed: 1.0,
        casaos_base_url: String::new(),
        casaos_username: String::new(),
        casaos_password: String::new(),
        infra_mock: false,
    };

    let services = Arc::new(ToolServices {
        db: db.clone(),
        data_dir,
    });
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(SystemGetStatusTool));
    tools.register(Arc::new(ProjectGetContextTool {
        services: services.clone(),
    }));
    tools.register(Arc::new(GitStatusTool {
        services: services.clone(),
    }));
    tools.register(Arc::new(GitDiffTool { services }));
    tools.register(Arc::new(FakeWriteTool));
    tools.register(Arc::new(FakeDangerousTool));
    let bus = EventBus::new();
    register(&mut tools, &db, &bus, &config);

    Arc::new(AppState {
        token: token.to_string(),
        db,
        bus,
        config: config.clone(),
        tools,
        llm: Arc::new(LlmRouter::new(config.clone())),
        generation_flags: Arc::new(Mutex::new(HashMap::<String, Arc<AtomicBool>>::new())),
        terminals: TerminalManager::default(),
        obsidian: ObsidianClient::from_config(&config),
        telegram: TelegramClient::from_config(&config),
        browser: BrowserClient::from_config(&config),
        infra: lumard_core::infra::InfraHub::disabled(),
        skills: lumard_core::skills::SkillIndex::empty(),
        session_locked: std::sync::Arc::new(|| false),
    })
}
