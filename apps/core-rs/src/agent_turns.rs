use lumard_language::tr;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Utc};
use rusqlite::Connection;
use serde::Serialize;
use serde_json::Value;

use crate::agent_history::{self, Ended};
use crate::agent_review::FileDiff;
use crate::agent_runs::{self, parse_numstat, GitEvidence, GitSnapshot};
use crate::agent_sessions::{self, is_internal_prompt};
use crate::security::redaction::redact_sensitive_text;
use crate::tools::run_git;

const TICK: Duration = Duration::from_millis(500);
/// Seen later than this, the agent may have edited files before the snapshot.
const BASELINE_MAX_AGE: Duration = Duration::from_secs(10);
const MAX_MESSAGE_CHARS: usize = 8_000;
const MAX_CHECKS: usize = 12;
const MAX_FILES: usize = 60;

#[derive(Debug, Clone, PartialEq)]
struct SeenCheck {
    command: String,
    /// `None` when the exit code says nothing about this command.
    passed: Option<bool>,
    at: SystemTime,
}

/// What a session did since the user's last request.
#[derive(Debug, Clone)]
struct Turn {
    start_ticks: u64,
    prompted_at: SystemTime,
    root: String,
    baseline: Option<GitSnapshot>,
    checks: Vec<SeenCheck>,
    /// The end already handed to the history.
    recorded: Option<SystemTime>,
}

static TURNS: Mutex<Option<HashMap<u32, Turn>>> = Mutex::new(None);

fn with_turns<T>(work: impl FnOnce(&mut HashMap<u32, Turn>) -> T) -> T {
    let mut guard = TURNS.lock().unwrap_or_else(|error| error.into_inner());
    work(guard.get_or_insert_default())
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnFile {
    pub path: String,
    pub added: Option<u64>,
    pub deleted: Option<u64>,
    /// Had uncommitted changes before this turn, so the diff shows those too.
    pub was_dirty: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnCheck {
    pub command: String,
    pub passed: Option<bool>,
    /// A changed file is newer than this check.
    pub outdated: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnReport {
    pub message: Option<String>,
    pub since: Option<String>,
    /// False when the folder is not a repository or the turn began unseen.
    pub compared: bool,
    pub branch: String,
    pub branch_changed: bool,
    pub commits: Vec<String>,
    pub files: Vec<TurnFile>,
    pub hidden_files: usize,
    /// Uncommitted changes that are gone without a commit.
    pub reverted: Vec<String>,
    pub checks: Vec<TurnCheck>,
}

/// Splits on shell operators outside quotes. The flag is true when only `&&`
/// joins the parts, the one case where success means that all of them passed.
fn split_command(command: &str) -> (Vec<String>, bool) {
    let mut parts = vec![String::new()];
    let mut only_and = !(command.contains('`') || command.contains("$(") || command.contains("<<"));
    let mut quote = None;
    let mut characters = command.trim().chars().peekable();
    while let Some(character) = characters.next() {
        match (quote, character) {
            (Some('"') | None, '\\') => {
                characters.next();
                continue;
            }
            (Some(open), _) if character == open => quote = None,
            (Some(_), _) => {}
            (None, '\'' | '"') => quote = Some(character),
            (None, '&') if characters.peek() == Some(&'&') => {
                characters.next();
                parts.push(String::new());
                continue;
            }
            (None, '>') if characters.peek() == Some(&'&') => {
                characters.next();
                if let Some(part) = parts.last_mut() {
                    part.push_str(">&");
                }
                continue;
            }
            (None, '&' | '|' | ';' | '\n') => {
                only_and = false;
                parts.push(String::new());
                continue;
            }
            _ => {}
        }
        if let Some(part) = parts.last_mut() {
            part.push(character);
        }
    }
    let parts = parts
        .into_iter()
        .map(|part| part.trim().to_string())
        .filter(|part| !part.is_empty())
        .collect();
    (parts, only_and && quote.is_none())
}

fn is_check_script(name: &str) -> bool {
    [
        "test",
        "lint",
        "typecheck",
        "type-check",
        "check",
        "build",
        "e2e",
    ]
    .iter()
    .any(|kind| {
        name == *kind
            || name
                .strip_prefix(kind)
                .is_some_and(|rest| rest.starts_with(':'))
    })
}

fn is_check(part: &str) -> bool {
    let mut words = part.split_whitespace().skip_while(|word| {
        word.split_once('=').is_some_and(|(name, _)| {
            !name.is_empty()
                && name
                    .chars()
                    .all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
        })
    });
    let Some(program) = words.next() else {
        return false;
    };
    let program = program.rsplit('/').next().unwrap_or(program);
    let arguments: Vec<&str> = words.collect();
    let first = arguments.iter().find(|word| !word.starts_with('-'));
    let tool = |name: &str| {
        [
            "vitest",
            "jest",
            "tsc",
            "vue-tsc",
            "eslint",
            "playwright",
            "pytest",
            "ruff",
            "mypy",
            "phpunit",
            "rspec",
        ]
        .contains(&name)
    };
    match program {
        "npm" | "pnpm" | "yarn" | "bun" | "npx" | "bunx" => arguments
            .iter()
            .filter(|word| !word.starts_with('-') && !["run", "exec", "dlx"].contains(word))
            .take(2)
            .any(|word| is_check_script(word) || tool(word)),
        "cargo" => {
            first.is_some_and(|word| ["test", "clippy", "check", "build", "nextest"].contains(word))
        }
        "go" => first.is_some_and(|word| ["test", "vet", "build"].contains(word)),
        "make" | "just" | "gradle" | "gradlew" | "mvn" | "mvnw" | "dotnet" => {
            first.is_some_and(|word| is_check_script(word))
        }
        name => tool(name),
    }
}

/// The checks inside one command the agent ran, with what its end proves.
fn seen_checks(payload: &Value, failed: bool, at: SystemTime) -> Vec<SeenCheck> {
    let input = payload.get("tool_input");
    let field = |name: &str| input.and_then(|input| input.get(name));
    let Some(command) = field("command").and_then(Value::as_str) else {
        return Vec::new();
    };
    if field("run_in_background").and_then(Value::as_bool) == Some(true) {
        return Vec::new();
    }
    let (parts, only_and) = split_command(command);
    let exited = payload
        .get("error")
        .and_then(Value::as_str)
        .is_some_and(|error| error.starts_with("Exit code"));
    let steps = parts.iter().filter(|part| !part.starts_with("cd ")).count();
    let passed = match (only_and, failed) {
        (true, false) => Some(true),
        (true, true) if steps == 1 && exited => Some(false),
        _ => None,
    };
    parts
        .into_iter()
        .filter(|part| is_check(part))
        .map(|part| SeenCheck {
            command: redact_sensitive_text(part.trim_end_matches("2>&1").trim_end())
                .chars()
                .take(120)
                .collect(),
            passed,
            at,
        })
        .collect()
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

/// The first value only: the hook cuts the tool's output off and closes the
/// object itself.
fn read_payload(path: &Path) -> Option<Value> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::Deserializer::from_slice(&bytes)
        .into_iter::<Value>()
        .next()?
        .ok()
}

struct Prompt {
    pid: u32,
    at: SystemTime,
    start_ticks: u64,
}

fn new_prompts(dir: &Path) -> Vec<Prompt> {
    let mut prompts = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some((pid, event)) = name.to_str().and_then(|name| name.split_once('.')) else {
            continue;
        };
        let Ok(pid) = pid.parse::<u32>() else {
            continue;
        };
        if event == "prompt" {
            let Some(at) = modified(&entry.path()) else {
                continue;
            };
            let Some(start_ticks) = agent_sessions::process_start(pid) else {
                continue;
            };
            let known = with_turns(|turns| {
                turns
                    .get(&pid)
                    .is_some_and(|turn| turn.start_ticks == start_ticks && turn.prompted_at >= at)
            });
            if known {
                continue;
            }
            let internal = read_payload(&entry.path()).is_some_and(|payload| {
                payload
                    .get("prompt")
                    .and_then(Value::as_str)
                    .is_some_and(is_internal_prompt)
            });
            if !internal {
                prompts.push(Prompt {
                    pid,
                    at,
                    start_ticks,
                });
            }
        }
    }
    prompts
}

fn take_checks(dir: &Path) {
    let mut seen: Vec<(u32, SeenCheck)> = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some((pid, result)) = name.to_str().and_then(|name| name.split_once(".ran-")) else {
            continue;
        };
        let (Ok(pid), false) = (pid.parse::<u32>(), result.ends_with(".new")) else {
            continue;
        };
        if let (Some(at), Some(payload)) = (modified(&entry.path()), read_payload(&entry.path())) {
            let failed = result.starts_with("fail");
            seen.extend(
                seen_checks(&payload, failed, at)
                    .into_iter()
                    .map(|check| (pid, check)),
            );
        }
        let _ = std::fs::remove_file(entry.path());
    }
    seen.sort_by_key(|(_, check)| check.at);
    with_turns(|turns| {
        for (pid, check) in seen {
            let Some(turn) = turns.get_mut(&pid) else {
                continue;
            };
            if check.at < turn.prompted_at {
                continue;
            }
            // Only the last run of each check matters.
            turn.checks.retain(|known| known.command != check.command);
            turn.checks.push(check);
            let excess = turn.checks.len().saturating_sub(MAX_CHECKS);
            turn.checks.drain(..excess);
        }
    });
}

/// The snapshot only tells the start of a turn when it was taken at the start.
fn seen_at_start(prompted_at: SystemTime, watching_since: SystemTime) -> bool {
    prompted_at >= watching_since
        && prompted_at
            .elapsed()
            .is_ok_and(|elapsed| elapsed <= BASELINE_MAX_AGE)
}

async fn begin(prompt: Prompt, watching_since: SystemTime) {
    let Ok(cwd) = std::fs::read_link(format!("/proc/{}/cwd", prompt.pid)) else {
        return;
    };
    let cwd = cwd.to_string_lossy().into_owned();
    let fresh = seen_at_start(prompt.at, watching_since);
    let root = run_git(&cwd, &["rev-parse", "--show-toplevel"])
        .await
        .map(|out| out.trim().to_string())
        .ok()
        .filter(|root| !root.is_empty());
    let baseline = match (&root, fresh) {
        (Some(root), true) => {
            let mut baseline = agent_runs::snapshot(root).await;
            // Written after the request, so already part of this turn.
            baseline.dirty.retain(|path, _| {
                modified(&Path::new(root).join(path)).is_none_or(|changed| changed < prompt.at)
            });
            Some(baseline)
        }
        _ => None,
    };
    with_turns(|turns| {
        turns.insert(
            prompt.pid,
            Turn {
                start_ticks: prompt.start_ticks,
                prompted_at: prompt.at,
                root: root.unwrap_or(cwd),
                baseline,
                checks: Vec::new(),
                recorded: None,
            },
        );
    });
}

fn new_ends(dir: &Path) -> Vec<Ended> {
    with_turns(|turns| {
        turns
            .iter_mut()
            .filter_map(|(pid, turn)| {
                let done_at = modified(&dir.join(format!("{pid}.done")))?;
                if done_at < turn.prompted_at || turn.recorded.is_some_and(|last| last >= done_at) {
                    return None;
                }
                turn.recorded = Some(done_at);
                Some(Ended {
                    pid: *pid,
                    start_ticks: turn.start_ticks,
                    prompted_at: turn.prompted_at,
                    done_at,
                })
            })
            .collect()
    })
}

/// When the user's last request began. Unlike the `prompt` signal, it does not
/// move when the agent wakes itself up.
pub(crate) fn prompted_at(pid: u32) -> Option<SystemTime> {
    with_turns(|turns| turns.get(&pid).map(|turn| turn.prompted_at))
}

/// Keeps, for each open session, what its repository looked like at the user's
/// last request. Only in memory: a restart forgets the turns under way.
pub fn start(db: Arc<Mutex<Connection>>) {
    let Some(dir) = agent_sessions::signal_dir() else {
        return;
    };
    let watching_since = SystemTime::now();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(TICK).await;
            let folder = dir.clone();
            let prompts = tokio::task::spawn_blocking(move || {
                with_turns(|turns| {
                    turns.retain(|pid, turn| {
                        agent_sessions::process_start(*pid) == Some(turn.start_ticks)
                    });
                });
                new_prompts(&folder)
            })
            .await
            .unwrap_or_default();
            for prompt in prompts {
                begin(prompt, watching_since).await;
            }
            let folder = dir.clone();
            let ends = tokio::task::spawn_blocking(move || {
                take_checks(&folder);
                new_ends(&folder)
            })
            .await
            .unwrap_or_default();
            for ended in ends {
                tokio::spawn(agent_history::record(db.clone(), dir.clone(), ended));
            }
        }
    });
}

fn final_message(dir: &Path, pid: u32, since: Option<SystemTime>) -> Option<String> {
    let path = dir.join(format!("{pid}.done"));
    if since.is_some_and(|since| modified(&path).is_none_or(|at| at < since)) {
        return None;
    }
    let payload = read_payload(&path)?;
    let text = payload.get("last_assistant_message")?.as_str()?.trim();
    let safe = redact_sensitive_text(text);
    if safe.is_empty() {
        return None;
    }
    if safe.chars().count() <= MAX_MESSAGE_CHARS {
        return Some(safe);
    }
    Some(safe.chars().take(MAX_MESSAGE_CHARS).collect::<String>() + "…")
}

async fn turn_files(root: &str, baseline: &GitSnapshot, evidence: &GitEvidence) -> Vec<TurnFile> {
    let paths = agent_runs::changed_paths(evidence);
    let mut args = vec!["diff", "--numstat", baseline.head.as_str(), "--"];
    args.extend(paths.iter().map(String::as_str));
    let stats = if paths.is_empty() || baseline.head.is_empty() {
        Vec::new()
    } else {
        run_git(root, &args)
            .await
            .map(|out| parse_numstat(&out))
            .unwrap_or_default()
    };
    paths
        .into_iter()
        .map(|path| {
            let stat = stats.iter().find(|stat| stat.path == path);
            TurnFile {
                added: stat.and_then(|stat| stat.added),
                deleted: stat.and_then(|stat| stat.deleted),
                was_dirty: baseline.dirty.contains_key(&path),
                path,
            }
        })
        .collect()
}

fn reverted(evidence: &GitEvidence) -> Vec<String> {
    let committed: BTreeSet<&String> = evidence.committed_files.iter().collect();
    evidence
        .diff
        .no_longer_dirty
        .iter()
        .filter(|path| !committed.contains(path))
        .cloned()
        .collect()
}

fn iso(at: SystemTime) -> String {
    DateTime::<Utc>::from(at).to_rfc3339()
}

pub async fn report(dir: PathBuf, pid: u32) -> TurnReport {
    let turn = with_turns(|turns| turns.get(&pid).cloned());
    let mut report = TurnReport {
        message: final_message(&dir, pid, turn.as_ref().map(|turn| turn.prompted_at)),
        since: turn.as_ref().map(|turn| iso(turn.prompted_at)),
        ..TurnReport::default()
    };
    let Some(turn) = turn else {
        return report;
    };
    let mut newest_change = None;
    if let Some(baseline) = turn.baseline.as_ref().filter(|baseline| baseline.is_git) {
        let evidence = agent_runs::evidence_since(&turn.root, baseline).await;
        report.compared = evidence.diff.is_git;
        report.files = turn_files(&turn.root, baseline, &evidence).await;
        newest_change = report
            .files
            .iter()
            .filter_map(|file| modified(&Path::new(&turn.root).join(&file.path)))
            .max();
        report.hidden_files = report.files.len().saturating_sub(MAX_FILES);
        report.files.truncate(MAX_FILES);
        report.reverted = reverted(&evidence);
        report.branch_changed = evidence.diff.branch_changed;
        report.branch = evidence.branch;
        report.commits = evidence.commits;
    }
    report.checks = turn
        .checks
        .iter()
        .map(|check| TurnCheck {
            command: check.command.clone(),
            passed: check.passed,
            outdated: newest_change.is_some_and(|changed| changed > check.at),
        })
        .collect();
    report
}

pub async fn file_diff(pid: u32, path: &str) -> Result<FileDiff, String> {
    let turn = with_turns(|turns| turns.get(&pid).cloned());
    let (root, baseline) = turn
        .and_then(|turn| Some((turn.root, turn.baseline?)))
        .ok_or(tr(
            "Não tenho o ponto de partida desta sessão.",
            "I do not have the starting point of this session.",
        ))?;
    crate::agent_review::diff_since(&root, &baseline, path).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn results(command: &str, error: Option<&str>) -> Vec<(String, Option<bool>)> {
        let payload = json!({ "tool_input": { "command": command }, "error": error });
        seen_checks(&payload, error.is_some(), SystemTime::now())
            .into_iter()
            .map(|check| (check.command, check.passed))
            .collect()
    }

    #[test]
    fn a_check_passes_only_when_its_exit_code_proves_it() {
        let one = |command: &str, passed| vec![(command.to_string(), passed)];
        assert_eq!(results("npm test", None), one("npm test", Some(true)));
        assert_eq!(
            results("cd web && CI=1 pnpm --filter ui run lint:fix 2>&1", None),
            one("CI=1 pnpm --filter ui run lint:fix", Some(true))
        );
        assert_eq!(
            results("cargo test", Some("Exit code 101\nx")),
            one("cargo test", Some(false))
        );
        assert_eq!(
            results("cargo test", Some("Command timed out")),
            one("cargo test", None)
        );
        for masked in [
            "npm test | tail -5",
            "npm test; echo fim",
            "npm test || true",
            "npm test &",
            "npm test\necho fim",
        ] {
            assert_eq!(results(masked, None), one("npm test", None), "{masked}");
        }
        assert_eq!(
            results("npm run lint && npm test", Some("Exit code 1")),
            [
                ("npm run lint".to_string(), None),
                ("npm test".to_string(), None)
            ]
        );
    }

    #[test]
    fn text_that_only_mentions_a_check_is_not_one() {
        for command in [
            "echo \"ok && npm test\"",
            "echo \"a \\\" && npm test\"",
            "git commit -m 'roda npm test; cargo test'",
            "ls",
            "npm install",
            "rg test",
            "cat cargo test",
        ] {
            assert_eq!(results(command, None), [], "{command}");
        }
        let background =
            json!({ "tool_input": { "command": "npm test", "run_in_background": true } });
        assert!(seen_checks(&background, false, SystemTime::now()).is_empty());
    }

    #[test]
    fn a_request_from_before_the_core_started_has_no_starting_point() {
        let now = SystemTime::now();
        let ago = |seconds| now - Duration::from_secs(seconds);
        assert!(seen_at_start(ago(1), ago(60)));
        assert!(!seen_at_start(ago(3), ago(2)));
        assert!(!seen_at_start(ago(30), ago(60)));
    }

    #[test]
    fn reads_the_payload_the_hook_cut_short() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("7.ran-ok-1");
        std::fs::write(&path, r#"{"tool_input":{"command":"npm test"}}}"#).unwrap();
        assert_eq!(
            read_payload(&path).unwrap()["tool_input"]["command"],
            "npm test"
        );
    }

    #[test]
    fn a_message_older_than_the_request_belongs_to_another_turn() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("7.done"),
            r#"{"last_assistant_message":" Pronto. "}"#,
        )
        .unwrap();
        assert_eq!(
            final_message(dir.path(), 7, None).as_deref(),
            Some("Pronto.")
        );
        let later = SystemTime::now() + Duration::from_secs(60);
        assert_eq!(final_message(dir.path(), 7, Some(later)), None);
    }
}
