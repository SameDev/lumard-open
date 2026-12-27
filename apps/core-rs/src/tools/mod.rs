pub mod agent_run;
pub mod browser;
pub mod clickup;
pub mod code;
pub mod custom_protocol;
pub mod desktop;
pub mod documents;
pub mod focus;
pub mod git_diff;
pub mod git_status;
pub mod github;
pub mod infra;
pub mod knowledge;
pub mod local;
pub mod local_control;
pub mod math;
pub mod media_generation;
pub mod memory;
pub mod notify;
pub mod obsidian;
pub mod power;
pub mod processes;
pub mod project_context;
pub mod project_path;
pub mod project_resume;
pub mod protocol;
pub mod recent_activity;
pub mod routine_alert;
pub mod sitrep;
pub mod skills;
pub mod system_status;
pub mod tasks;
pub mod telegram;
pub mod undo;
pub mod voice_panel;
pub mod web_search;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection, OptionalExtension};
use tokio::io::AsyncReadExt;

use crate::security::redaction::redact_sensitive_text;

/// The narrow slice of AppState tools actually need (DB + data dir) — kept
/// separate from AppState itself because AppState holds the ToolRegistry,
/// and a tool holding the full AppState would be circular.
pub struct ToolServices {
    pub db: Arc<Mutex<Connection>>,
    pub data_dir: PathBuf,
}

pub(crate) struct ProjectRow {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub path: String,
    pub default_branch: Option<String>,
    pub repository_url: Option<String>,
}

pub(crate) fn get_project(services: &ToolServices, project_id: &str) -> Option<ProjectRow> {
    let conn = services.db.lock().expect("db mutex poisoned");
    conn.query_row(
        "SELECT id, slug, name, path, default_branch, repository_url FROM projects WHERE id = ?1",
        params![project_id],
        |row| {
            Ok(ProjectRow {
                id: row.get(0)?,
                slug: row.get(1)?,
                name: row.get(2)?,
                path: row.get(3)?,
                default_branch: row.get(4)?,
                repository_url: row.get(5)?,
            })
        },
    )
    .optional()
    .ok()
    .flatten()
}

/// A candidate must canonicalize to somewhere under root, not equal to or
/// escape it.
pub(crate) fn is_path_inside(root: &Path, candidate: &Path) -> bool {
    candidate != root && candidate.starts_with(root)
}

/// Mirrors readBudgetedExcerpt: reads up to min(file size, budget*4) bytes,
/// redacts, then truncates to the remaining char budget — same "read a bit
/// more than the budget in case redaction shrinks it, then clip" strategy.
pub(crate) async fn read_budgeted_excerpt(path: &Path, budget: &mut usize) -> (String, bool) {
    let Ok(metadata) = tokio::fs::metadata(path).await else {
        return (String::new(), false);
    };
    if !metadata.is_file() || metadata.len() == 0 || *budget == 0 {
        return (String::new(), false);
    }
    let max_bytes = std::cmp::min(metadata.len(), (*budget as u64) * 4) as usize;
    let Ok(mut file) = tokio::fs::File::open(path).await else {
        return (String::new(), false);
    };
    let mut buffer = vec![0u8; max_bytes];
    let bytes_read = file.read(&mut buffer).await.unwrap_or(0);
    buffer.truncate(bytes_read);

    let redacted = redact_sensitive_text(&String::from_utf8_lossy(&buffer));
    let redacted_len = redacted.chars().count();
    let content: String = redacted.chars().take(*budget).collect();
    let content_len = content.chars().count();
    *budget -= content_len;

    let truncated = (bytes_read as u64) < metadata.len() || content_len < redacted_len;
    (content, truncated)
}

/// Runs `git -C <path> <args>` with a 10s timeout and returns stdout.
pub(crate) async fn run_git(project_path: &str, args: &[&str]) -> Result<String, String> {
    let mut command = tokio::process::Command::new("git");
    command.arg("-C").arg(project_path).args(args);

    let output = tokio::time::timeout(std::time::Duration::from_secs(10), command.output())
        .await
        .map_err(|_| "GIT_TIMEOUT".to_string())?
        .map_err(|err| err.to_string())?;

    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
