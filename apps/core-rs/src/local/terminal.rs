mod ansi;
mod env;
mod input;
mod query;
mod recovery;
mod replay;
mod signal;
#[cfg(test)]
mod signal_tests;
mod spawn;
mod tmux;
#[cfg(test)]
mod tmux_tests;

pub use self::ansi::strip_ansi;
pub use self::env::{
    agent_env, agent_installed, approve_agent_commit, clear_agent_commit_approval,
    clear_agent_commit_once, clear_agent_commit_session,
};
use self::env::{apply_agent_env, find_executable};
use self::replay::{read_output, trim_replay};
pub use self::signal::{parse_signal, AgentSignal, CLAUDE_HOOKS};
use self::tmux::{
    exit_dir, signal_file, stored_sessions, tmux_command, TmuxSession, SESSION_PREFIX,
};

use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use tokio::sync::broadcast;
use uuid::Uuid;

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalDescriptor {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub project_id: Option<String>,
    pub cwd: String,
    pub running: bool,
    /// Set once the process ended on its own: the evidence that a run
    /// finished (0) or failed (anything else). `None` while it runs.
    pub exit_code: Option<i32>,
}

struct Session {
    tmux: Option<TmuxSession>,
    descriptor: TerminalDescriptor,
    master: Box<dyn MasterPty + Send>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    child: Arc<Mutex<Box<dyn portable_pty::Child + Send + Sync>>>,
    output: Arc<Mutex<String>>,
    total_bytes: Arc<AtomicU64>,
    seq: u64,
    events: broadcast::Sender<String>,
}

#[derive(Clone, Default)]
pub struct TerminalManager {
    sessions: Arc<Mutex<HashMap<String, Arc<Mutex<Session>>>>>,
    next_seq: Arc<AtomicU64>,
    /// tmux socket name when agent terminals should survive a Core restart;
    /// `None` keeps the plain in-process PTY (tests, shells).
    tmux_socket: Option<Arc<str>>,
    /// Agent runs that ended while the Core was down: no process or PTY is
    /// left, only the evidence of how they ended.
    finished: Arc<Mutex<HashMap<String, TerminalDescriptor>>>,
}

impl TerminalManager {
    /// Agent terminals run in tmux sessions on the `lumard` socket
    /// (`LUMARD_TMUX_SOCKET` picks another, for a second Core on one machine).
    pub fn persistent() -> Self {
        let socket = std::env::var("LUMARD_TMUX_SOCKET")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| {
                !value.is_empty()
                    && value
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            })
            .unwrap_or_else(|| "lumard".to_string());
        Self::with_tmux_socket(&socket)
    }

    pub fn with_tmux_socket(socket: &str) -> Self {
        TerminalManager {
            tmux_socket: Some(Arc::from(socket)),
            ..TerminalManager::default()
        }
    }
}
