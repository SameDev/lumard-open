use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use axum::{
    body::Body,
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        DefaultBodyLimit, Request, State,
    },
    http::{header, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Json, Response},
    routing::{delete, get, patch, post, put},
    Router,
};
use rusqlite::Connection;
use serde_json::{json, Value};
use subtle::ConstantTimeEq;
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::config::Config;
use crate::events::bus::{EventBus, LumardEvent};
use crate::llm::LlmRouter;
use crate::local::terminal::TerminalManager;
use crate::tool_sdk::ToolRegistry;

pub mod error;
pub mod remote;
pub mod routes_activity;
pub mod routes_adaptive_memories;
pub mod routes_agent_runs;
pub mod routes_agent_sessions;
pub mod routes_confirmations;
pub mod routes_focus;
pub mod routes_git;
pub mod routes_infra;
pub mod routes_integrations;
pub mod routes_intent_samples;
pub mod routes_jobs;
pub mod routes_llm;
pub mod routes_media;
pub mod routes_memories;
pub mod routes_message_feedback;
pub mod routes_notification_feedback;
pub mod routes_project_repos;
pub mod routes_projects;
pub mod routes_protocols;
pub mod routes_routine_alerts;
pub mod routes_routines;
pub mod routes_sessions;
pub mod routes_settings;
pub mod routes_skills;
pub mod routes_tasks;
pub mod routes_terminals;
pub mod routes_today;
pub mod routes_tools;
pub mod routes_undo;
pub mod routes_voice;
pub mod serde_util;

pub struct AppState {
    pub token: String,
    pub db: Arc<Mutex<Connection>>,
    pub bus: EventBus,
    pub config: Config,
    pub tools: ToolRegistry,
    pub llm: Arc<LlmRouter>,
    pub generation_flags: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    pub terminals: TerminalManager,
    pub obsidian: crate::obsidian::ObsidianClient,
    pub telegram: crate::telegram::TelegramClient,
    pub browser: crate::browser::BrowserClient,
    pub infra: crate::infra::InfraHub,
    pub skills: crate::skills::SkillIndex,
    /// Whether the desktop session is locked; injected so tests don't depend on the machine's screen state.
    pub session_locked: SessionLockProbe,
}

pub type SessionLockProbe = Arc<dyn Fn() -> bool + Send + Sync>;

pub fn logind_session_lock_probe() -> SessionLockProbe {
    Arc::new(|| {
        std::process::Command::new("loginctl")
            .args(["show-session", "auto", "-p", "LockedHint"])
            .output()
            .is_ok_and(|output| String::from_utf8_lossy(&output.stdout).trim() == "LockedHint=yes")
    })
}

pub type SharedState = Arc<AppState>;

/// Three-part fan-out in one call: broadcast to every open /v1/events socket (via EventBus — handled by
/// each socket's own subscriber loop) and persist a row into the `events`
/// table. Route handlers call this instead of touching the bus or the DB
/// directly.
pub fn publish_event(state: &SharedState, event: LumardEvent) {
    record_event(&state.db, &state.bus, event);
}

/// Same fan-out as `publish_event`, taking the DB handle and bus directly
/// instead of the full `SharedState` — for callers that only hold those two
/// (e.g. `tools::notify::AlertUserTool`, which isn't route-handler code
/// and has no `SharedState` to reach for).
pub fn record_event(
    db: &Arc<Mutex<Connection>>,
    bus: &crate::events::bus::EventBus,
    event: LumardEvent,
) {
    let payload_json = event.payload.to_string();
    let job_id = event
        .payload
        .get("jobId")
        .and_then(Value::as_str)
        .map(str::to_string);
    {
        let conn = db.lock().expect("db mutex poisoned");
        let _ = conn.execute(
            "INSERT INTO events (id, type, severity, session_id, job_id, payload_json, created_at) VALUES (?1, ?2, 'info', ?3, ?4, ?5, ?6)",
            rusqlite::params![event.event_id, event.kind, event.session_id, job_id, payload_json, event.timestamp],
        );
    }
    bus.publish(event);
}

fn authenticated_routes() -> Router<SharedState> {
    Router::new()
        .route("/v1/events", get(events_ws))
        .route(
            "/v1/settings",
            get(routes_settings::get_settings).patch(routes_settings::update_settings),
        )
        .route("/v1/state", get(state_info))
        .route("/v1/activity", get(routes_activity::activity))
        .route("/v1/activity/stats", get(routes_activity::activity_stats))
        .route(
            "/v1/notifications/:id/feedback",
            put(routes_notification_feedback::save),
        )
        .route(
            "/v1/tasks",
            get(routes_tasks::list_tasks).post(routes_tasks::create_task),
        )
        .route(
            "/v1/tasks/:id",
            patch(routes_tasks::update_task).delete(routes_tasks::delete_task),
        )
        .route(
            "/v1/focus",
            get(routes_focus::list).post(routes_focus::start),
        )
        .route("/v1/focus/current", get(routes_focus::current))
        .route(
            "/v1/focus/preferences",
            get(routes_focus::get_preferences).put(routes_focus::update_preferences),
        )
        .route("/v1/undo", get(routes_undo::list))
        .route("/v1/undo/:id", post(routes_undo::apply))
        .route(
            "/v1/routine-alerts",
            get(routes_routine_alerts::list).post(routes_routine_alerts::create),
        )
        .route(
            "/v1/routine-alerts/:id",
            patch(routes_routine_alerts::update).delete(routes_routine_alerts::remove),
        )
        .route(
            "/v1/routine-alerts/:id/skip",
            post(routes_routine_alerts::skip_today),
        )
        .route("/v1/focus/:id/pause", post(routes_focus::pause))
        .route("/v1/focus/:id/resume", post(routes_focus::resume))
        .route("/v1/focus/:id/finish", post(routes_focus::finish))
        .route("/v1/focus/:id/cancel", post(routes_focus::cancel))
        .route(
            "/v1/adaptive-memories",
            get(routes_adaptive_memories::list_adaptive_memories),
        )
        .route(
            "/v1/adaptive-memories/export",
            get(routes_adaptive_memories::export_adaptive_memories),
        )
        .route(
            "/v1/adaptive-memories/:id",
            delete(routes_adaptive_memories::dismiss_adaptive_memory),
        )
        .route(
            "/v1/intent-samples",
            get(routes_intent_samples::list_pending),
        )
        .route(
            "/v1/intent-samples/export",
            get(routes_intent_samples::export_approved),
        )
        .route(
            "/v1/intent-samples/:id/review",
            post(routes_intent_samples::review_sample),
        )
        .route(
            "/v1/memories",
            get(routes_memories::list_memories).post(routes_memories::create_memory),
        )
        .route(
            "/v1/memories/:id",
            patch(routes_memories::update_memory).delete(routes_memories::delete_memory),
        )
        .route(
            "/v1/routines",
            get(routes_routines::list_routines).post(routes_routines::create_routine),
        )
        .route(
            "/v1/routines/:id",
            patch(routes_routines::update_routine).delete(routes_routines::delete_routine),
        )
        .route(
            "/v1/projects",
            get(routes_projects::list_projects).post(routes_projects::create_project),
        )
        .route(
            "/v1/projects/:id",
            get(routes_projects::get_project)
                .patch(routes_projects::update_project)
                .delete(routes_projects::delete_project),
        )
        .route(
            "/v1/projects/:id/resume",
            get(routes_projects::resume_project),
        )
        .route(
            "/v1/projects/:id/context-files",
            get(routes_projects::list_context_files).post(routes_projects::upload_context_file),
        )
        .route(
            "/v1/projects/:id/repos",
            get(routes_project_repos::list_repos).post(routes_project_repos::create_repo),
        )
        .route("/v1/projects/:id/git/status", get(routes_git::status))
        .route("/v1/projects/:id/git/tree", get(routes_git::tree))
        .route("/v1/projects/:id/git/preview", get(routes_git::preview))
        .route("/v1/projects/:id/git/diff", get(routes_git::diff))
        .route(
            "/v1/projects/:id/git/conflicts",
            get(routes_git::conflict_hunks),
        )
        .route(
            "/v1/projects/:id/git/conflicts/resolve-hunk",
            post(routes_git::resolve_conflict_hunk),
        )
        .route("/v1/projects/:id/git/stage", post(routes_git::stage))
        .route("/v1/projects/:id/git/unstage", post(routes_git::unstage))
        .route("/v1/projects/:id/git/commit", post(routes_git::commit))
        .route("/v1/projects/:id/git/log", get(routes_git::log))
        .route(
            "/v1/projects/:id/git/commit-detail",
            get(routes_git::commit_detail),
        )
        .route("/v1/projects/:id/git/branches", get(routes_git::branches))
        .route(
            "/v1/projects/:id/git/switch",
            post(routes_git::switch_branch),
        )
        .route(
            "/v1/projects/:id/git/branch",
            post(routes_git::create_branch),
        )
        .route("/v1/projects/:id/git/fetch", post(routes_git::fetch))
        .route("/v1/projects/:id/git/pull", post(routes_git::pull))
        .route("/v1/projects/:id/git/push", post(routes_git::push))
        .route(
            "/v1/projects/:id/git/continue",
            post(routes_git::operation_action),
        )
        .route(
            "/v1/projects/:id/git/abort",
            post(routes_git::operation_abort),
        )
        .route("/v1/projects/:id/git/stash", post(routes_git::stash))
        .route("/v1/projects/:id/git/discard", post(routes_git::discard))
        .route(
            "/v1/projects/:id/git/resolve-agent",
            post(routes_git::resolve_with_agent),
        )
        .route(
            "/v1/projects/:id/repos/discover",
            get(routes_project_repos::discover_repos),
        )
        .route(
            "/v1/projects/:id/repos/:repo_id",
            patch(routes_project_repos::update_repo).delete(routes_project_repos::delete_repo),
        )
        .route("/v1/jobs", get(routes_jobs::list).post(routes_jobs::create))
        .route("/v1/jobs/:id", get(routes_jobs::get))
        .route("/v1/jobs/:id/cancel", post(routes_jobs::cancel))
        .route(
            "/v1/integrations/status",
            get(routes_integrations::integrations_status),
        )
        .route(
            "/v1/obsidian/status",
            get(routes_integrations::obsidian_status),
        )
        .route(
            "/v1/obsidian/notes",
            get(routes_integrations::obsidian_notes),
        )
        .route(
            "/v1/obsidian/notes/*path",
            get(routes_integrations::obsidian_note),
        )
        .route(
            "/v1/telegram/status",
            get(routes_integrations::telegram_status),
        )
        .route(
            "/v1/telegram/updates",
            get(routes_integrations::telegram_updates),
        )
        .route("/v1/browser/open", post(routes_integrations::browser_open))
        .route(
            "/v1/voice/transcribe",
            post(routes_voice::transcribe).layer(DefaultBodyLimit::max(5_000_000)),
        )
        .route("/v1/voice/speak", post(routes_voice::speak))
        .route("/v1/voice/turn", post(routes_voice::turn))
        .route("/v1/voice/turn/stream", post(routes_voice::turn_stream))
        .route("/v1/voice/cancel", post(routes_voice::cancel))
        .route("/v1/voice/command", post(routes_voice::command))
        .route("/v1/today", get(routes_today::today))
        .route("/v1/system/sitrep", get(routes_today::sitrep))
        .route("/v1/infra", get(routes_infra::snapshot))
        .route("/v1/infra/processes", get(routes_infra::processes))
        .route(
            "/v1/infra/container-processes",
            get(routes_infra::container_processes),
        )
        .route("/v1/skills", get(routes_skills::list))
        .route(
            "/v1/agent-runs",
            get(routes_agent_runs::list).post(routes_agent_runs::start),
        )
        .route(
            "/v1/agent-runs/context-options",
            get(routes_agent_runs::context_options),
        )
        .route("/v1/agent-runs/orphans", get(routes_agent_runs::orphans))
        .route(
            "/v1/agent-runs/orphans/clean",
            post(routes_agent_runs::clean_orphan),
        )
        .route("/v1/agent-runs/:id/report", get(routes_agent_runs::report))
        .route("/v1/agent-runs/:id/diff", get(routes_agent_runs::diff))
        .route(
            "/v1/agent-runs/:id/feedback",
            post(routes_agent_runs::feedback),
        )
        .route("/v1/agent-runs/:id/review", post(routes_agent_runs::review))
        .route("/v1/agent-runs/:id/answer", post(routes_agent_runs::answer))
        .route(
            "/v1/agent-runs/:id/handoff",
            post(routes_agent_runs::handoff),
        )
        .route(
            "/v1/agent-runs/:id/release",
            post(routes_agent_runs::release),
        )
        .route(
            "/v1/agent-runs/:id/apply-conflicts",
            post(routes_agent_runs::apply_conflict_resolution),
        )
        .route(
            "/v1/agent-runs/:id/checks",
            get(routes_agent_runs::checks).post(routes_agent_runs::run_check),
        )
        .route("/v1/agent-sessions", get(routes_agent_sessions::list))
        .route(
            "/v1/agent-answers",
            get(routes_agent_sessions::answers_status).put(routes_agent_sessions::set_answers),
        )
        .route(
            "/v1/agent-sessions/:pid/permission",
            post(routes_agent_sessions::answer_permission),
        )
        .route(
            "/v1/agent-sessions/:pid/report",
            get(routes_agent_sessions::turn_report),
        )
        .route(
            "/v1/agent-sessions/:pid/diff",
            get(routes_agent_sessions::turn_diff),
        )
        .route(
            "/v1/pull-requests",
            get(routes_agent_sessions::pulls).put(routes_agent_sessions::set_pulls),
        )
        .route(
            "/v1/pull-requests/open",
            post(routes_agent_sessions::open_pull),
        )
        .route(
            "/v1/agent-history",
            get(routes_agent_sessions::history)
                .put(routes_agent_sessions::set_history)
                .delete(routes_agent_sessions::clear_history),
        )
        .route("/v1/agent-usage", get(routes_agent_sessions::usage))
        .route("/v1/agent-hooks", get(routes_agent_sessions::hooks_status))
        .route(
            "/v1/agent-hooks/:agent",
            post(routes_agent_sessions::install_hooks).delete(routes_agent_sessions::remove_hooks),
        )
        .route(
            "/v1/agent-sessions/:pid/focus",
            post(routes_agent_sessions::focus),
        )
        .route("/v1/protocols", get(routes_protocols::list))
        .route(
            "/v1/protocols/custom/:id/run",
            post(routes_protocols::run_custom),
        )
        .route("/v1/reminders/:id", delete(routes_today::cancel_reminder))
        .route("/v1/media/duck", post(routes_today::duck))
        .route("/v1/media/:action", post(routes_today::media))
        .route("/v1/voice/state", post(routes_voice::set_state))
        .route("/v1/voice/level", post(routes_voice::set_level))
        .route(
            "/v1/terminals",
            get(routes_terminals::list).post(routes_terminals::create),
        )
        .route("/v1/terminals/:id", delete(routes_terminals::close))
        .route("/v1/terminals/:id/stream", get(routes_terminals::stream))
        .route("/v1/media", get(routes_media::list))
        .route("/v1/media/:id/content", get(routes_media::content))
        .route("/v1/llm/providers", get(routes_llm::list_providers))
        .route("/v1/llm/preferences", patch(routes_llm::update_preference))
        .route("/v1/llm/ollama/models", post(routes_llm::pull_ollama_model))
        .route(
            "/v1/llm/ollama/models/:name",
            delete(routes_llm::delete_ollama_model),
        )
        .route(
            "/v1/sessions",
            get(routes_sessions::list_sessions).post(routes_sessions::create_session),
        )
        .route(
            "/v1/sessions/:id/messages",
            get(routes_sessions::list_messages),
        )
        .route(
            "/v1/sessions/:id/actions",
            get(routes_sessions::list_actions),
        )
        .route("/v1/sessions/:id", delete(routes_sessions::delete_session))
        .route("/v1/messages/:id", delete(routes_sessions::delete_message))
        .route(
            "/v1/messages/:id/feedback",
            put(routes_message_feedback::save),
        )
        .route(
            "/v1/conversations/:session_id/messages",
            post(routes_sessions::send_message),
        )
        .route(
            "/v1/conversations/:session_id/cancel",
            post(routes_sessions::cancel_generation),
        )
        .route("/v1/tools", get(routes_tools::list_tools))
        .route("/v1/tools/:name/execute", post(routes_tools::execute_tool))
        .route(
            "/v1/tools/:name/request-confirmation",
            post(routes_confirmations::request_confirmation),
        )
        .route(
            "/v1/confirmations",
            get(routes_confirmations::list_confirmations),
        )
        .route(
            "/v1/confirmations/:id/confirm",
            post(routes_confirmations::confirm_confirmation),
        )
        .route(
            "/v1/confirmations/:id/reject",
            post(routes_confirmations::reject_confirmation),
        )
}

pub fn build_router(state: SharedState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list([
            HeaderValue::from_static("http://localhost:5173"),
            HeaderValue::from_static("http://127.0.0.1:5173"),
            HeaderValue::from_static("tauri://localhost"),
            HeaderValue::from_static("http://tauri.localhost"),
        ]))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION]);

    let authenticated = authenticated_routes().route_layer(middleware::from_fn_with_state(
        state.clone(),
        auth_middleware,
    ));

    Router::new()
        .route("/health", get(health))
        .route("/review/intents", get(routes_intent_samples::page))
        .merge(authenticated)
        .layer(cors)
        .with_state(state)
}

/// The same API behind the remote listener: same routes, but its own token,
/// address checks and lockout instead of the desktop's loopback bearer. No
/// CORS: the clients are the CLI and native apps, never a page in a browser.
pub fn build_remote_router(state: SharedState, remote: remote::RemoteAccess) -> Router {
    let authenticated = authenticated_routes().route_layer(middleware::from_fn_with_state(
        remote,
        remote::remote_auth_middleware,
    ));
    Router::new()
        .route("/health", get(health))
        .merge(authenticated)
        .with_state(state)
}

async fn health(State(state): State<SharedState>) -> impl IntoResponse {
    let db_ok = state
        .db
        .lock()
        .map(|conn| conn.execute_batch("SELECT 1").is_ok())
        .unwrap_or(false);

    Json(json!({
        "status": "ok",
        "service": "lumard-core",
        "version": "0.1.0",
        "database": if db_ok { "ok" } else { "error" },
    }))
}

async fn state_info(State(state): State<SharedState>) -> Json<Value> {
    let active_sessions = state
        .generation_flags
        .lock()
        .map(|flags| flags.len())
        .unwrap_or(0);
    Json(json!({ "service": "lumard-core", "llm": "ready", "activeSessions": active_sessions }))
}

/// Accepts either `Authorization: Bearer <token>` or, for the WebSocket handshake, a
/// `Sec-WebSocket-Protocol: lumard-token.<token>` entry (browsers can't set
/// arbitrary headers on a WS connection, so the token rides the subprotocol
/// list instead). Applied to everything except /health.
async fn auth_middleware(
    State(state): State<SharedState>,
    request: Request<Body>,
    next: Next,
) -> Response {
    let authorized =
        bearer_matches(&request, &state.token) || ws_protocol_matches(&request, &state.token);

    if !authorized {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "code": "UNAUTHORIZED", "message": "Missing or invalid credentials" })),
        )
            .into_response();
    }

    next.run(request).await
}

/// Byte-for-byte equal in time independent of where the first mismatch
/// falls, so a network observer timing repeated requests can't narrow down
/// the auth token one byte at a time. The token lives on loopback only, but
/// this is a one-line swap for a real guarantee instead of a "probably fine".
fn constant_time_eq(candidate: &str, expected: &str) -> bool {
    candidate.as_bytes().ct_eq(expected.as_bytes()).into()
}

pub(crate) fn bearer_matches(request: &Request<Body>, token: &str) -> bool {
    request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .is_some_and(|candidate| constant_time_eq(candidate, token))
}

pub(crate) fn ws_protocol_matches(request: &Request<Body>, token: &str) -> bool {
    let expected = format!("lumard-token.{token}");
    request
        .headers()
        .get("sec-websocket-protocol")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .split(',')
                .map(str::trim)
                .any(|candidate| constant_time_eq(candidate, &expected))
        })
}

async fn events_ws(
    ws: WebSocketUpgrade,
    headers: axum::http::HeaderMap,
    State(state): State<SharedState>,
) -> Response {
    // The auth layer already accepted whichever token this listener uses;
    // echo back the one subprotocol the client offered, if it offered any.
    let offered = headers
        .get("sec-websocket-protocol")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            value
                .split(',')
                .map(str::trim)
                .find(|candidate| candidate.starts_with("lumard-token."))
        })
        .map(str::to_string);
    ws.protocols(offered)
        .on_upgrade(move |socket| handle_events_socket(socket, state))
}

async fn handle_events_socket(mut socket: WebSocket, state: SharedState) {
    let mut receiver = state.bus.subscribe();
    while let Ok(event) = receiver.recv().await {
        let payload: Value = serde_json::to_value(&event).unwrap_or(Value::Null);
        if socket
            .send(Message::Text(payload.to_string()))
            .await
            .is_err()
        {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_time_eq_accepts_equal_strings() {
        assert!(constant_time_eq("same-token", "same-token"));
    }

    #[test]
    fn constant_time_eq_rejects_same_length_mismatch() {
        assert!(!constant_time_eq("same-token", "diff-token"));
    }

    #[test]
    fn constant_time_eq_rejects_different_length_strings() {
        assert!(!constant_time_eq("short", "a-much-longer-candidate"));
        assert!(!constant_time_eq("a-much-longer-candidate", "short"));
    }

    #[test]
    fn constant_time_eq_rejects_empty_against_nonempty() {
        assert!(!constant_time_eq("", "secret"));
        assert!(constant_time_eq("", ""));
    }
}
