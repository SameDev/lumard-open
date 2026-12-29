use lumard_language::trf;
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use lumard_core::browser::BrowserClient;
use lumard_core::clickup::ClickUpClient;
use lumard_core::config::Config;
use lumard_core::db;
use lumard_core::events::bus::EventBus;
use lumard_core::github::GithubClient;
use lumard_core::llm::LlmRouter;
use lumard_core::local::terminal::TerminalManager;
use lumard_core::obsidian::ObsidianClient;
use lumard_core::server::{self, AppState};
use lumard_core::spotify::SpotifyClient;
use lumard_core::telegram::TelegramClient;
use lumard_core::tool_sdk::ToolRegistry;
use lumard_core::tools::browser::BrowserOpenTool;
use lumard_core::tools::clickup::register_clickup_tools;
use lumard_core::tools::focus::{
    FocusCancelTool, FocusFinishTool, FocusPauseTool, FocusPlanTool, FocusResumeTool,
    FocusStartTool, FocusStatusTool,
};
use lumard_core::tools::git_diff::GitDiffTool;
use lumard_core::tools::git_status::GitStatusTool;
use lumard_core::tools::github::register_github_tools;
use lumard_core::tools::knowledge::{Action as KnowledgeAction, KnowledgeTool};
use lumard_core::tools::local::{
    OpenDiagnosticAgentTool, OpenProjectAgentTool, ReadAgentTerminalTool, ReadFileTool,
    SendAgentTerminalInputTool, WriteFileTool,
};
use lumard_core::tools::local_control::{
    DesktopOpenAppTool, MediaControlTool, MediaPlayPlaylistTool, MediaPlayTrackTool,
};
use lumard_core::tools::memory::{MemoryForgetTool, MemorySaveTool};
use lumard_core::tools::notify::AlertUserTool;
use lumard_core::tools::obsidian::{ObsidianReadTool, ObsidianSearchTool, ObsidianWriteTool};
use lumard_core::tools::power::{
    parse_devices, PendingPower, PowerActionTool, PowerCancelTool, WakeDeviceTool,
};
use lumard_core::tools::project_context::ProjectGetContextTool;
use lumard_core::tools::project_path::{ProjectLocateTool, ProjectUpdatePathTool};
use lumard_core::tools::protocol::SystemProtocolTool;
use lumard_core::tools::routine_alert::{
    RoutineAlertListTool, RoutineAlertSaveTool, RoutineAlertSkipTool,
};
use lumard_core::tools::sitrep::SystemSitrepTool;
use lumard_core::tools::system_status::SystemGetStatusTool;
use lumard_core::tools::tasks::{TaskCreateTool, TaskListTool, TaskUpdateTool};
use lumard_core::tools::telegram::{TelegramSendTool, TelegramStatusTool, TelegramUpdatesTool};
use lumard_core::tools::web_search::WebSearchTool;
use lumard_core::tools::ToolServices;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    let cfg = Config::load();

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_new(&cfg.log_level).unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr()))
        .init();

    if let Some(problem) = &cfg.env_file_error {
        tracing::error!("{problem}");
    }

    let token = cfg
        .ensure_local_token()
        .expect("failed to load/generate local auth token");

    let conn = db::open(&cfg.database_path).expect("failed to open database / run migrations");
    lumard_core::server::routes_settings::apply_saved_language(&conn)
        .expect("failed to read the saved language");
    let addr = format!("{}:{}", cfg.host, cfg.port);
    let db = Arc::new(Mutex::new(conn));
    let terminals = TerminalManager::persistent();
    let recovered = terminals.recover();
    if recovered > 0 {
        tracing::info!(
            recovered,
            "re-attached agent terminals that survived a restart"
        );
    }
    let browser = BrowserClient::from_config(&cfg);
    let obsidian = ObsidianClient::from_config(&cfg);
    let undo = lumard_core::undo::UndoStore::new(&cfg.data_dir);
    let telegram = TelegramClient::from_config(&cfg);
    let spotify = SpotifyClient::from_config(&cfg);
    let bus = EventBus::new();
    let local_enabled = {
        let db = db.clone();
        Arc::new(move || {
            db.lock()
                .ok()
                .and_then(|conn| {
                    conn.query_row(
                        "SELECT value_json FROM settings WHERE key='ui.preferences'",
                        [],
                        |row| row.get::<_, String>(0),
                    )
                    .ok()
                })
                .and_then(|value| serde_json::from_str::<serde_json::Value>(&value).ok())
                .and_then(|value| {
                    value
                        .get("localControl")
                        .and_then(serde_json::Value::as_bool)
                })
                .unwrap_or(false)
        }) as Arc<dyn Fn() -> bool + Send + Sync>
    };

    let tool_services = Arc::new(ToolServices {
        db: db.clone(),
        data_dir: cfg.data_dir.clone(),
    });
    lumard_core::shadow::init(&cfg.data_dir.join("models"));
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(SystemGetStatusTool));
    tools.register(Arc::new(lumard_core::tools::math::MathCalculateTool));
    tools.register(Arc::new(lumard_core::tools::math::MathPlotTool));
    tools.register(Arc::new(ProjectGetContextTool {
        services: tool_services.clone(),
    }));
    tools.register(Arc::new(
        lumard_core::tools::documents::DocumentsSearchTool {
            services: tool_services.clone(),
            obsidian: obsidian.clone(),
        },
    ));
    for action in [
        KnowledgeAction::Sources,
        KnowledgeAction::Add,
        KnowledgeAction::Remove,
        KnowledgeAction::Index,
        KnowledgeAction::Search,
        KnowledgeAction::Model,
    ] {
        tools.register(Arc::new(KnowledgeTool {
            services: tool_services.clone(),
            action,
            obsidian_root: obsidian.vault_path().map(std::path::Path::to_path_buf),
        }));
    }
    tools.register(Arc::new(GitStatusTool {
        services: tool_services.clone(),
    }));
    tools.register(Arc::new(GitDiffTool {
        services: tool_services.clone(),
    }));
    let github = Arc::new(GithubClient::from_config(&cfg));
    if github.configured {
        let services = Arc::new(ToolServices {
            db: db.clone(),
            data_dir: cfg.data_dir.clone(),
        });
        register_github_tools(&mut tools, services, github.clone());
    }
    let clickup = Arc::new(ClickUpClient::from_config(&cfg));
    if clickup.configured {
        register_clickup_tools(&mut tools, clickup.clone());
    }
    let llm = Arc::new(LlmRouter::new(cfg.clone()));
    let media_client = lumard_core::media_generation::MediaGenerationClient::new(&cfg);
    tools.register(Arc::new(
        lumard_core::tools::media_generation::GenerateMediaTool {
            client: media_client.clone(),
            llm: llm.clone(),
        },
    ));
    tools.register(Arc::new(
        lumard_core::tools::media_generation::GetMediaResultTool {
            client: media_client,
        },
    ));
    tools.register(Arc::new(WebSearchTool {
        configured: browser.configured,
    }));
    tools.register(Arc::new(BrowserOpenTool {
        client: browser.clone(),
    }));
    tools.register(Arc::new(ObsidianSearchTool {
        client: obsidian.clone(),
    }));
    tools.register(Arc::new(ObsidianReadTool {
        client: obsidian.clone(),
    }));
    tools.register(Arc::new(ObsidianWriteTool {
        undo: undo.clone(),
        client: obsidian.clone(),
    }));
    tools.register(Arc::new(TelegramStatusTool {
        client: telegram.clone(),
    }));
    tools.register(Arc::new(TelegramUpdatesTool {
        client: telegram.clone(),
    }));
    tools.register(Arc::new(TelegramSendTool {
        client: telegram.clone(),
    }));
    tools.register(Arc::new(TaskListTool { db: db.clone() }));
    tools.register(Arc::new(TaskCreateTool { db: db.clone() }));
    tools.register(Arc::new(TaskUpdateTool { db: db.clone() }));
    let focus = lumard_core::focus::Focus::new(db.clone(), bus.clone());
    tools.register(Arc::new(FocusStatusTool {
        focus: focus.clone(),
    }));
    tools.register(Arc::new(FocusPlanTool {
        focus: focus.clone(),
        db: db.clone(),
    }));
    tools.register(Arc::new(FocusStartTool {
        focus: focus.clone(),
    }));
    tools.register(Arc::new(FocusPauseTool {
        focus: focus.clone(),
    }));
    tools.register(Arc::new(FocusResumeTool {
        focus: focus.clone(),
    }));
    tools.register(Arc::new(FocusFinishTool {
        focus: focus.clone(),
    }));
    tools.register(Arc::new(FocusCancelTool {
        focus: focus.clone(),
    }));
    tools.register(Arc::new(RoutineAlertListTool { db: db.clone() }));
    tools.register(Arc::new(RoutineAlertSaveTool { db: db.clone() }));
    tools.register(Arc::new(RoutineAlertSkipTool { db: db.clone() }));
    tools.register(Arc::new(MemorySaveTool { db: db.clone() }));
    tools.register(Arc::new(MemoryForgetTool { db: db.clone() }));
    tools.register(Arc::new(ProjectLocateTool { db: db.clone() }));
    tools.register(Arc::new(ProjectUpdatePathTool { db: db.clone() }));
    tools.register(Arc::new(OpenProjectAgentTool {
        db: db.clone(),
        terminals: terminals.clone(),
        enabled: local_enabled.clone(),
        data_dir: cfg.data_dir.clone(),
    }));
    tools.register(Arc::new(OpenDiagnosticAgentTool {
        terminals: terminals.clone(),
        enabled: local_enabled.clone(),
    }));
    tools.register(Arc::new(lumard_core::tools::agent_run::AgentDelegateTool {
        db: db.clone(),
        terminals: terminals.clone(),
        enabled: local_enabled.clone(),
        services: tool_services.clone(),
        clickup: clickup.configured.then_some(clickup),
    }));
    tools.register(Arc::new(lumard_core::tools::agent_run::AgentRunsTool {
        db: db.clone(),
        terminals: terminals.clone(),
    }));
    tools.register(Arc::new(
        lumard_core::tools::agent_run::AgentRunHandoffTool {
            db: db.clone(),
            terminals: terminals.clone(),
            enabled: local_enabled.clone(),
        },
    ));
    tools.register(Arc::new(
        lumard_core::tools::agent_run::AgentRunReportTool {
            db: db.clone(),
            terminals: terminals.clone(),
            enabled: local_enabled.clone(),
        },
    ));
    tools.register(Arc::new(lumard_core::tools::agent_run::AgentRunMergeTool {
        db: db.clone(),
        terminals: terminals.clone(),
    }));
    tools.register(Arc::new(lumard_core::tools::agent_run::AgentRunStopTool {
        db: db.clone(),
        terminals: terminals.clone(),
        enabled: local_enabled.clone(),
    }));
    tools.register(Arc::new(ReadAgentTerminalTool {
        terminals: terminals.clone(),
        enabled: local_enabled.clone(),
    }));
    tools.register(Arc::new(SendAgentTerminalInputTool {
        terminals: terminals.clone(),
        enabled: local_enabled.clone(),
    }));
    tools.register(Arc::new(ReadFileTool {
        enabled: local_enabled.clone(),
        allowed_paths: cfg.filesystem_allowed_paths.clone(),
    }));
    tools.register(Arc::new(lumard_core::tools::undo::UndoListTool {
        undo: undo.clone(),
        enabled: local_enabled.clone(),
    }));
    tools.register(Arc::new(lumard_core::tools::undo::UndoApplyTool {
        undo: undo.clone(),
        enabled: local_enabled.clone(),
    }));
    tools.register(Arc::new(WriteFileTool {
        undo: undo.clone(),
        enabled: local_enabled.clone(),
        allowed_paths: cfg.filesystem_allowed_paths.clone(),
    }));
    tools.register(Arc::new(lumard_core::tools::code::CodeReadTool {
        db: db.clone(),
        enabled: local_enabled.clone(),
    }));
    tools.register(Arc::new(lumard_core::tools::code::CodeSearchTool {
        db: db.clone(),
        enabled: local_enabled.clone(),
    }));
    tools.register(Arc::new(lumard_core::tools::code::CodeEditTool {
        undo: undo.clone(),
        db: db.clone(),
        enabled: local_enabled.clone(),
    }));
    tools.register(Arc::new(lumard_core::tools::code::CodeRunTool {
        db: db.clone(),
        enabled: local_enabled.clone(),
    }));
    tools.register(Arc::new(DesktopOpenAppTool {
        enabled: local_enabled.clone(),
    }));
    tools.register(Arc::new(lumard_core::tools::desktop::DesktopOpenUrlTool {
        enabled: local_enabled.clone(),
    }));
    tools.register(Arc::new(
        lumard_core::tools::desktop::DesktopListWindowsTool {
            enabled: local_enabled.clone(),
        },
    ));
    tools.register(Arc::new(
        lumard_core::tools::desktop::DesktopLookAtScreenTool {
            enabled: local_enabled.clone(),
            llm: llm.clone(),
            session_locked: lumard_core::server::logind_session_lock_probe(),
        },
    ));
    tools.register(Arc::new(
        lumard_core::tools::desktop::DesktopReadClipboardTool {
            enabled: local_enabled.clone(),
            session_locked: lumard_core::server::logind_session_lock_probe(),
        },
    ));
    tools.register(Arc::new(
        lumard_core::tools::desktop::DesktopFocusWindowTool {
            enabled: local_enabled.clone(),
        },
    ));
    tools.register(Arc::new(
        lumard_core::tools::desktop::DesktopSetWorkspaceTool {
            enabled: local_enabled.clone(),
        },
    ));
    tools.register(Arc::new(MediaControlTool {
        enabled: local_enabled.clone(),
    }));
    let pending_power = PendingPower::default();
    tools.register(Arc::new(PowerActionTool {
        enabled: local_enabled.clone(),
        pending: pending_power.clone(),
    }));
    tools.register(Arc::new(PowerCancelTool {
        enabled: local_enabled.clone(),
        pending: pending_power,
    }));
    let wol_devices = parse_devices(&cfg.wol_devices);
    if !wol_devices.is_empty() {
        tools.register(Arc::new(WakeDeviceTool {
            enabled: local_enabled.clone(),
            devices: wol_devices,
        }));
    }
    tools.register(Arc::new(MediaPlayPlaylistTool {
        spotify: spotify.clone(),
        enabled: local_enabled.clone(),
    }));
    tools.register(Arc::new(MediaPlayTrackTool {
        spotify,
        enabled: local_enabled.clone(),
    }));
    tools.register(Arc::new(
        lumard_core::tools::custom_protocol::ProtocolListTool {
            services: tool_services.clone(),
        },
    ));
    tools.register(Arc::new(
        lumard_core::tools::custom_protocol::ProtocolSaveTool {
            services: tool_services.clone(),
        },
    ));
    tools.register(Arc::new(
        lumard_core::tools::custom_protocol::ProtocolDeleteTool {
            services: tool_services.clone(),
        },
    ));
    tools.register(Arc::new(
        lumard_core::tools::recent_activity::RecentActivityTool {
            services: tool_services.clone(),
        },
    ));
    tools.register(Arc::new(
        lumard_core::tools::project_resume::ProjectResumeTool {
            services: tool_services.clone(),
        },
    ));
    let skills = lumard_core::skills::SkillIndex::from_config(&cfg);
    {
        let warming = skills.clone();
        tokio::task::spawn_blocking(move || warming.refresh());
    }
    tools.register(Arc::new(lumard_core::tools::skills::SkillSearchTool {
        index: skills.clone(),
    }));
    tools.register(Arc::new(lumard_core::tools::skills::SkillReadTool {
        index: skills.clone(),
    }));
    tools.register(Arc::new(
        lumard_core::tools::skills::SkillReadExternalTool {
            index: skills.clone(),
        },
    ));
    let infra = lumard_core::infra::InfraHub::from_config(&cfg);
    tools.register(Arc::new(lumard_core::tools::infra::InfraStatusTool {
        hub: infra.clone(),
    }));
    tools.register(Arc::new(
        lumard_core::tools::infra::InfraContainerActionTool { hub: infra.clone() },
    ));
    tools.register(Arc::new(lumard_core::tools::processes::SystemProcessesTool));
    tools.register(Arc::new(
        lumard_core::tools::processes::SystemProcessKillTool,
    ));
    tools.register(Arc::new(
        lumard_core::tools::infra::InfraContainerRemoveTool { hub: infra.clone() },
    ));
    tools.register(Arc::new(
        lumard_core::tools::infra::InfraContainerProcessesTool { hub: infra.clone() },
    ));
    tools.register(Arc::new(SystemSitrepTool {
        services: tool_services.clone(),
    }));
    tools.register(Arc::new(SystemProtocolTool {
        services: tool_services,
        enabled: local_enabled,
    }));
    tools.register(Arc::new(AlertUserTool::new(
        telegram.clone(),
        db.clone(),
        bus.clone(),
    )));
    tools.register(Arc::new(
        lumard_core::tools::voice_panel::VoiceShowPanelTool { bus: bus.clone() },
    ));

    let state: Arc<AppState> = Arc::new(AppState {
        token,
        db,
        bus,
        config: cfg,
        tools,
        llm,
        generation_flags: Arc::new(Mutex::new(HashMap::<String, Arc<AtomicBool>>::new())),
        terminals,
        obsidian,
        telegram,
        browser,
        infra,
        skills,
        session_locked: lumard_core::server::logind_session_lock_probe(),
    });

    match lumard_core::media_generation::MediaGenerationClient::new(&state.config)
        .recover_interrupted()
        .await
    {
        Ok(items) => {
            for item in items {
                server::publish_event(
                    &state,
                    lumard_core::events::bus::LumardEvent::new(
                        "media.generation.updated",
                        item.session_id.clone(),
                        item.public_view(),
                    ),
                );
            }
        }
        Err(error) => tracing::warn!(%error, "falha ao recuperar gerações interrompidas"),
    }

    if recovered > 0 {
        let notice_state = state.clone();
        tokio::spawn(async move {
            let message = trf!(
                "{recovered} agente(s) reanexado(s) depois do reinício",
                "{recovered} agent(s) reattached after the restart"
            );
            server::publish_event(
                &notice_state,
                lumard_core::events::bus::LumardEvent::new(
                    "terminal.recovered",
                    None,
                    serde_json::json!({ "count": recovered, "message": message }),
                ),
            );
            // The desktop is still reconnecting right after a restart; the toast
            // goes out once it has had time to.
            tokio::time::sleep(std::time::Duration::from_secs(20)).await;
            server::publish_event(
                &notice_state,
                lumard_core::events::bus::LumardEvent::new(
                    "system.notification",
                    None,
                    serde_json::json!({ "title": "Lumard", "message": message }),
                ),
            );
        });
    }
    lumard_core::telegram_bot::start(state.clone());
    lumard_core::routines_scheduler::start(state.clone());
    lumard_core::routines_scheduler::start_event_triggers(state.clone());
    lumard_core::project_watcher::start(state.clone());
    if github.configured {
        lumard_core::github_watch::start(state.clone(), github.clone());
    }
    lumard_core::pull_watch::start(state.clone(), github.clone());
    lumard_core::agent_sessions::prepare(&state.db);
    lumard_core::proactive::start(state.clone());
    lumard_core::agent_turns::start(state.db.clone());
    lumard_core::agent_conflicts::start(state.clone());
    lumard_core::agent_wait_watch::start(state.clone());
    lumard_core::digest::start(state.clone());
    lumard_core::reminders::start(state.clone());
    lumard_core::focus::start(state.clone());
    lumard_core::routine_alerts::start(state.clone());
    lumard_core::agent::warm_local_model(state.clone());
    server::routes_jobs::resume_pending_jobs(state.clone());
    start_remote_listeners(&state);
    let app = server::build_router(state);

    tracing::info!(%addr, "lumard-core (rust) listening");

    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .unwrap_or_else(|err| panic!("failed to bind {addr}: {err}"));

    axum::serve(listener, app).await.expect("server error");
}

/// Opt-in second door for the user's own devices (notebook, phone): one
/// listener per address in `LUMARD_REMOTE_ADDRS`, each refused unless the
/// address is loopback, LAN-private or Tailscale. They share the remote
/// token in `remote.token`, never the desktop's.
fn start_remote_listeners(state: &Arc<AppState>) {
    use lumard_core::server::remote::{is_allowed_bind, RemoteAccess};
    if state.config.remote_addrs.is_empty() {
        return;
    }
    let token = match state.config.ensure_remote_token() {
        Ok(token) => token,
        Err(error) => {
            tracing::error!(%error, "não consegui criar o token remoto; acesso remoto desligado");
            return;
        }
    };
    let access = RemoteAccess::new(token);
    for raw in &state.config.remote_addrs {
        let addr: std::net::SocketAddr = match raw.parse() {
            Ok(addr) if is_allowed_bind(addr) => addr,
            Ok(addr) => {
                tracing::error!(%addr, "endereço remoto recusado: use um IP do Tailscale, da rede local ou loopback");
                continue;
            }
            Err(error) => {
                tracing::error!(%raw, %error, "LUMARD_REMOTE_ADDRS inválido");
                continue;
            }
        };
        let app = server::build_remote_router(state.clone(), access.clone());
        tokio::spawn(async move {
            match tokio::net::TcpListener::bind(addr).await {
                Ok(listener) => {
                    tracing::info!(%addr, "acesso remoto escutando");
                    let service = app.into_make_service_with_connect_info::<std::net::SocketAddr>();
                    if let Err(error) = axum::serve(listener, service).await {
                        tracing::error!(%addr, %error, "listener remoto encerrou");
                    }
                }
                Err(error) => {
                    tracing::error!(%addr, %error, "não consegui escutar no endereço remoto")
                }
            }
        });
    }
}
