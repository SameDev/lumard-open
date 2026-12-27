mod claims;
mod git;
mod screen;
mod state;
mod store;
mod task;
#[cfg(test)]
mod tests;

pub use self::claims::*;
pub use self::git::*;
pub use self::screen::*;
pub use self::state::*;
pub use self::store::*;
pub use self::task::*;

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::local::terminal::AgentSignal;

const REPORT_BEGIN: &str = "<<LUMARD-RELATORIO>>";
const REPORT_END: &str = "<<FIM-LUMARD-RELATORIO>>";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Created,
    Starting,
    Running,
    WaitingForInput,
    Completed,
    Failed,
    Interrupted,
    Unknown,
}

impl RunState {
    /// A run still using the one agent slot of this first version.
    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Created | Self::Starting | Self::Running | Self::WaitingForInput
        )
    }
}

/// What a project's working tree looked like at one moment. Dirty files keep
/// a fingerprint of their content, so a file that was already modified before
/// the run can still be told apart from one the agent touched.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitSnapshot {
    pub is_git: bool,
    pub branch: String,
    pub head: String,
    pub dirty: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunRecord {
    pub id: String,
    pub agent: String,
    pub project_id: String,
    pub project_name: String,
    pub project_path: String,
    pub terminal_id: String,
    pub task: String,
    /// Original sanitized assignment, retained so a manual handoff can resume
    /// the task without reconstructing acceptance criteria from a summary.
    #[serde(default)]
    pub task_spec: TaskSpec,
    pub started_at: String,
    pub baseline: GitSnapshot,
    pub last_bytes: u64,
    pub last_change_at: String,
    pub stopped_by_user: bool,
    /// The repository the run was delegated on when it works in its own Git
    /// worktree (`project_path` is then the worktree).
    #[serde(default)]
    pub source_path: Option<String>,
    /// Branch of the run's own worktree; `Some` means the run is isolated.
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub review: Option<RunReview>,
    #[serde(default)]
    pub merged_at: Option<String>,
    /// Run the project's own checks when the agent exits cleanly.
    #[serde(default)]
    pub auto_checks: bool,
    #[serde(default)]
    pub checks: Vec<CheckSummary>,
    /// How many times Lumard may answer "go on" when the agent stops with
    /// next steps to propose; 0 turns the loop off (also for permission prompts).
    #[serde(default)]
    pub auto_continue: u8,
    #[serde(default)]
    pub continues_used: u8,
    /// Agent CLI permissions were started in the opt-in autonomous mode.
    #[serde(default)]
    pub autonomy: Option<String>,
    /// The user explicitly allowed this run to approve ordinary `git commit`
    /// prompts for the lifetime of this agent session.
    #[serde(default)]
    pub commit_approval_session: bool,
    /// Original merge/rebase tree for an isolated conflict-resolution run.
    #[serde(default)]
    pub conflict_source_path: Option<String>,
    #[serde(default)]
    pub conflict_paths: Vec<String>,
    #[serde(default)]
    pub conflicts_applied: bool,
    /// A CLI-specific usage-limit screen was detected for this run.
    #[serde(default)]
    pub limit_reached: bool,
    #[serde(default)]
    pub handoff_from: Option<String>,
    #[serde(default)]
    pub handoff_to: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckSummary {
    pub label: String,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
}

impl CheckSummary {
    pub fn passed(&self) -> bool {
        !self.timed_out && self.exit_code == Some(0)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunReview {
    pub decision: String,
    pub at: String,
}

impl RunRecord {
    pub fn is_isolated(&self) -> bool {
        self.branch.is_some()
    }

    /// The repository this run competes for: two runs may not edit the same
    /// working tree at once, but isolated ones never do.
    pub fn source(&self) -> &str {
        self.source_path.as_deref().unwrap_or(&self.project_path)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TerminalView {
    pub running: bool,
    pub exit_code: Option<i32>,
    pub total_bytes: u64,
    /// The screen currently shows an approval or choice prompt.
    pub prompt: bool,
    /// What the agent's own hooks last reported, and when.
    pub signal: Option<(AgentSignal, DateTime<Utc>)>,
}

/// Why a quiet run is probably waiting for the user, read from what the
/// terminal shows — still a hint, never proof.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InputHint {
    Permission,
    /// The agent finished its turn and waits for the next instruction.
    TurnDone,
    Stalled,
}
