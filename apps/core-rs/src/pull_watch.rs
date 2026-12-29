use lumard_language::{tr, trf};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::Value;
use tokio::sync::Notify;

use crate::github::{parse_repo, GithubClient};
use crate::proactive::alert;
use crate::server::SharedState;
use crate::tools::run_git;
use crate::util::now;

const SETTING: &str = "github.pull_requests";
const POLL: Duration = Duration::from_secs(60);
/// While a CI is running, its end is what the user is waiting for.
const POLL_RUNNING: Duration = Duration::from_secs(20);
const MAX_TITLE_CHARS: usize = 160;
const MAX_FAILED_CHECKS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CiState {
    None,
    Running,
    Passed,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Review {
    None,
    Required,
    Approved,
    ChangesRequested,
}

/// An open pull request of the user, in any repository.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    pub repository: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub branch: String,
    pub draft: bool,
    pub ci: CiState,
    pub failed_checks: Vec<String>,
    pub review: Review,
    pub conflicting: bool,
    pub updated_at: String,
    #[serde(skip)]
    head_repository: String,
    #[serde(skip)]
    head: String,
}

/// The pull request of the branch a session is on.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionPull {
    pub number: u64,
    pub ci: CiState,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullStatus {
    pub enabled: bool,
    pub checked_at: Option<String>,
    pub failed: bool,
    pub pulls: Vec<PullRequest>,
}

static STATUS: Mutex<Option<PullStatus>> = Mutex::new(None);
static WAKE: Notify = Notify::const_new();

fn with_status<T>(work: impl FnOnce(&mut PullStatus) -> T) -> T {
    let mut guard = STATUS.lock().unwrap_or_else(|error| error.into_inner());
    work(guard.get_or_insert_default())
}

fn is_enabled(db: &Arc<Mutex<Connection>>) -> bool {
    db.lock().is_ok_and(|conn| {
        conn.query_row(
            "SELECT value_json FROM settings WHERE key=?1",
            params![SETTING],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .is_ok_and(|value| value.as_deref() == Some("true"))
    })
}

pub fn set_enabled(db: &Arc<Mutex<Connection>>, enabled: bool) -> rusqlite::Result<()> {
    db.lock().expect("db mutex poisoned").execute(
        "INSERT INTO settings (key, value_json, sensitivity, updated_at) VALUES (?1, ?2, 'normal', ?3) ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json, updated_at=excluded.updated_at",
        params![SETTING, enabled.to_string(), now()],
    )?;
    with_status(|status| *status = PullStatus::default());
    WAKE.notify_one();
    Ok(())
}

pub fn status(db: &Arc<Mutex<Connection>>) -> PullStatus {
    PullStatus {
        enabled: is_enabled(db),
        ..with_status(|status| status.clone())
    }
}

/// The address of a pull request already listed; nothing else can be opened.
pub fn listed_url(repository: &str, number: u64) -> Option<String> {
    with_status(|status| {
        status
            .pulls
            .iter()
            .find(|pull| pull.repository == repository && pull.number == number)
            .map(|pull| pull.url.clone())
    })
}

pub async fn session_pull(cwd: &str, branch: Option<&str>) -> Option<SessionPull> {
    let branch = branch?;
    let candidates: Vec<PullRequest> = with_status(|status| {
        status
            .pulls
            .iter()
            .filter(|pull| pull.branch == branch)
            .cloned()
            .collect()
    });
    if candidates.is_empty() || !Path::new(cwd).is_dir() {
        return None;
    }
    let remote = run_git(cwd, &["config", "--get", "remote.origin.url"])
        .await
        .ok()?;
    let (owner, repo) = parse_repo(&remote)?;
    let origin = format!("{owner}/{repo}");
    candidates
        .into_iter()
        .find(|pull| pull.head_repository.eq_ignore_ascii_case(&origin))
        .map(|pull| SessionPull {
            number: pull.number,
            ci: pull.ci,
        })
}

fn failed_check(check: &Value) -> Option<String> {
    let text = |key: &str| check.get(key).and_then(Value::as_str);
    let failed = matches!(
        text("conclusion"),
        Some("FAILURE" | "TIMED_OUT" | "STARTUP_FAILURE" | "ACTION_REQUIRED" | "CANCELLED")
    ) || matches!(text("state"), Some("FAILURE" | "ERROR"));
    failed.then(|| {
        text("name")
            .or(text("context"))
            .unwrap_or(tr("verificação", "check"))
            .chars()
            .take(60)
            .collect()
    })
}

fn parse_pull(node: &Value) -> Option<PullRequest> {
    let text = |pointer: &str| node.pointer(pointer).and_then(Value::as_str);
    let rollup = node.pointer("/commits/nodes/0/commit/statusCheckRollup");
    let ci = match rollup.and_then(|rollup| rollup.get("state")?.as_str()) {
        Some("SUCCESS") => CiState::Passed,
        Some("FAILURE" | "ERROR") => CiState::Failed,
        Some(_) => CiState::Running,
        None => CiState::None,
    };
    let failed_checks = rollup
        .and_then(|rollup| rollup.pointer("/contexts/nodes")?.as_array())
        .map(|checks| {
            checks
                .iter()
                .filter_map(failed_check)
                .take(MAX_FAILED_CHECKS)
                .collect()
        })
        .unwrap_or_default();
    let repository = text("/repository/nameWithOwner")?;
    Some(PullRequest {
        repository: repository.to_string(),
        number: node.get("number")?.as_u64()?,
        title: text("/title")
            .unwrap_or_default()
            .chars()
            .filter(|letter| !letter.is_control())
            .take(MAX_TITLE_CHARS)
            .collect(),
        url: text("/url")
            .filter(|url| crate::github::parse_pull_url(url).is_some())?
            .to_string(),
        branch: text("/headRefName")?.to_string(),
        draft: node.get("isDraft").and_then(Value::as_bool) == Some(true),
        ci,
        failed_checks,
        review: match text("/reviewDecision") {
            Some("APPROVED") => Review::Approved,
            Some("CHANGES_REQUESTED") => Review::ChangesRequested,
            Some("REVIEW_REQUIRED") => Review::Required,
            _ => Review::None,
        },
        conflicting: text("/mergeable") == Some("CONFLICTING"),
        updated_at: text("/updatedAt")?.to_string(),
        head_repository: text("/headRepository/nameWithOwner")
            .unwrap_or(repository)
            .to_string(),
        head: text("/headRefOid")?.to_string(),
    })
}

/// Pull requests already known whose CI ended since the last look.
fn finished<'a>(before: &[PullRequest], after: &'a [PullRequest]) -> Vec<&'a PullRequest> {
    after
        .iter()
        .filter(|pull| matches!(pull.ci, CiState::Passed | CiState::Failed))
        .filter(|pull| {
            before.iter().any(|known| {
                known.repository == pull.repository
                    && known.number == pull.number
                    && (known.ci == CiState::Running || known.head != pull.head)
            })
        })
        .collect()
}

/// Goes to Telegram too, so it leaves the title and the branch out.
fn compose(pull: &PullRequest) -> (String, String) {
    let name = pull
        .repository
        .rsplit('/')
        .next()
        .unwrap_or(&pull.repository);
    let result = if pull.ci == CiState::Passed {
        tr("passou", "passed")
    } else {
        tr("falhou", "failed")
    };
    (
        trf!("CI {result} em {name}", "CI {result} in {name}"),
        trf!(
            "O CI do PR {} {result}.",
            "The CI of PR {} {result}.",
            pull.number
        ),
    )
}

async fn look(state: &SharedState, github: &GithubClient) {
    let answer = github.viewer_pull_requests().await;
    if !is_enabled(&state.db) {
        return;
    }
    let nodes = match answer {
        Ok(nodes) => nodes,
        Err(error) => {
            tracing::debug!(%error, "não consegui ler os PRs do GitHub");
            with_status(|status| {
                status.failed = true;
                status.checked_at = Some(now());
            });
            return;
        }
    };
    let pulls: Vec<PullRequest> = nodes.iter().filter_map(parse_pull).collect();
    let before = with_status(|status| {
        status.failed = false;
        status.checked_at = Some(now());
        std::mem::replace(&mut status.pulls, pulls.clone())
    });
    if !state.config.proactive_enabled {
        return;
    }
    for pull in finished(&before, &pulls) {
        let (title, message) = compose(pull);
        alert(state, &title, &message, "now").await;
    }
}

/// Follows the user's own open pull requests, only while the switch on the
/// agents page is on.
pub fn start(state: SharedState, github: Arc<GithubClient>) {
    tokio::spawn(async move {
        loop {
            if is_enabled(&state.db) {
                look(&state, &github).await;
            }
            let running =
                with_status(|status| status.pulls.iter().any(|pull| pull.ci == CiState::Running));
            let pause = if running { POLL_RUNNING } else { POLL };
            let _ = tokio::time::timeout(pause, WAKE.notified()).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn node(number: u64, state: Option<&str>, head: &str) -> Value {
        json!({
            "number": number, "title": "Troca\u{7} o total", "url": format!("https://github.com/ana/horta/pull/{number}"),
            "isDraft": false, "headRefName": "total", "headRefOid": head, "mergeable": "CONFLICTING",
            "reviewDecision": "CHANGES_REQUESTED", "updatedAt": "2026-12-28T12:00:00Z",
            "repository": { "nameWithOwner": "ana/horta" }, "headRepository": null,
            "commits": { "nodes": [{ "commit": { "statusCheckRollup": state.map(|state| json!({
                "state": state,
                "contexts": { "nodes": [
                    { "name": "web", "status": "COMPLETED", "conclusion": "FAILURE" },
                    { "name": "lint", "status": "COMPLETED", "conclusion": "SUCCESS" },
                    { "context": "deploy", "state": "ERROR" }
                ] }
            })) } }] }
        })
    }

    #[test]
    fn reads_what_github_says_about_a_pull_request() {
        let pull = parse_pull(&node(5, Some("FAILURE"), "a")).unwrap();
        assert_eq!(pull.title, "Troca o total");
        assert_eq!(pull.ci, CiState::Failed);
        assert_eq!(pull.failed_checks, ["web", "deploy"]);
        assert_eq!(pull.review, Review::ChangesRequested);
        assert!(pull.conflicting);
        assert_eq!(pull.head_repository, "ana/horta");
        assert_eq!(parse_pull(&node(5, None, "a")).unwrap().ci, CiState::None);
        assert_eq!(
            parse_pull(&node(5, Some("EXPECTED"), "a")).unwrap().ci,
            CiState::Running
        );
    }

    #[test]
    fn an_address_outside_github_is_left_out() {
        let mut strange = node(5, None, "a");
        strange["url"] = json!("https://github.com.evil.test/ana/horta/pull/5");
        assert_eq!(parse_pull(&strange), None);
    }

    #[test]
    fn only_a_ci_seen_running_or_a_new_push_is_news() {
        let pull =
            |number, state, head: &str| parse_pull(&node(number, Some(state), head)).unwrap();
        let before = [
            pull(1, "PENDING", "a"),
            pull(2, "SUCCESS", "a"),
            pull(3, "SUCCESS", "a"),
        ];
        let after = [
            pull(1, "SUCCESS", "a"),
            pull(2, "SUCCESS", "a"),
            pull(3, "FAILURE", "b"),
            pull(4, "FAILURE", "a"),
        ];
        let news: Vec<u64> = finished(&before, &after)
            .iter()
            .map(|pull| pull.number)
            .collect();
        assert_eq!(news, [1, 3]);
        assert_eq!(
            compose(&after[2]),
            (
                "CI falhou em horta".to_string(),
                "O CI do PR 3 falhou.".to_string()
            )
        );
    }
}
