use lumard_language::trf;
use std::collections::HashMap;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Utc};
use futures_util::future::join_all;
use regex::Regex;
use rusqlite::Connection;
use serde::Serialize;
use serde_json::Value;

use crate::agent_conflicts::{self, ActiveSession, Conflict};
use crate::agent_permissions::{self, PermissionRequest};
use crate::agent_turns;
use crate::local::kwin::WindowInfo;
use crate::local::project_path::git_targets;
use crate::pull_watch::{self, SessionPull};
use crate::security::redaction::redact_sensitive_text;
use crate::tools::run_git;

const AGENTS: [&str; 4] = ["claude", "codex", "opencode", "agy"];
const MAX_TEXT_CHARS: usize = 160;
const MAX_ANCESTORS: usize = 32;
/// Hooks and status lines also start children, but those end right away.
const COMMAND_MIN_AGE: Duration = Duration::from_secs(5);
const PARALLEL_TOOL_MARGIN: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    NeedsYou,
    Working,
    Done,
    Open,
    /// The process is there but nothing reports what it is doing.
    Unknown,
}

/// An agent CLI the user opened in a terminal of their own.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSession {
    pub pid: u32,
    pub agent: &'static str,
    pub project: String,
    pub cwd: String,
    pub branch: Option<String>,
    pub changed_files: Option<usize>,
    pub state: SessionState,
    /// When the session entered `state`; `None` when nothing reports it.
    pub since: Option<String>,
    pub started_at: String,
    pub task: Option<String>,
    pub question: Option<String>,
    /// The oldest tool call waiting for a yes or a no that Lumard can send.
    pub permission: Option<PermissionRequest>,
    pub conflict: Option<Conflict>,
    pub pull: Option<SessionPull>,
}

#[derive(Debug, Clone, PartialEq)]
struct Process {
    pid: u32,
    parent: u32,
    tty: i64,
    start_ticks: u64,
    name: String,
}

/// Where the hooks of `infra/hooks/claude-code.json` leave one small file per
/// process and event. Without a runtime dir (the demo) there is no detection.
pub(crate) fn signal_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|dir| !dir.is_empty())
        .map(|dir| PathBuf::from(dir).join("lumard-agents"))
}

/// The hooks write only when this directory exists.
pub fn prepare(db: &Arc<Mutex<Connection>>) {
    let Some(dir) = signal_dir() else { return };
    if let Err(error) = std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
    {
        tracing::warn!(%error, "não consegui preparar os sinais dos agentes");
        return;
    }
    if let Err(error) = agent_permissions::switch(&dir, agent_permissions::is_enabled(db)) {
        tracing::warn!(%error, "não consegui preparar as respostas aos agentes");
    }
}

/// The name in `/proc/<pid>/stat` may hold spaces and parentheses, so the
/// fixed fields are counted from the last `)`.
fn parse_stat(raw: &str) -> Option<Process> {
    let (head, tail) = raw.rsplit_once(')')?;
    let (pid, name) = head.split_once('(')?;
    let fields: Vec<&str> = tail.split_whitespace().collect();
    Some(Process {
        pid: pid.trim().parse().ok()?,
        name: name.to_string(),
        parent: fields.get(1)?.parse().ok()?,
        tty: fields.get(4)?.parse().ok()?,
        start_ticks: fields.get(19)?.parse().ok()?,
    })
}

/// Tells a process from a later one with the same pid.
pub(crate) fn process_start(pid: u32) -> Option<u64> {
    parse_stat(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
        .map(|process| process.start_ticks)
}

fn own_processes() -> HashMap<u32, Process> {
    let uid = unsafe { libc::getuid() };
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return HashMap::new();
    };
    entries
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .bytes()
                .all(|byte| byte.is_ascii_digit())
                && entry.metadata().is_ok_and(|meta| meta.uid() == uid)
        })
        .filter_map(|entry| parse_stat(&std::fs::read_to_string(entry.path().join("stat")).ok()?))
        .map(|process| (process.pid, process))
        .collect()
}

fn ancestors(processes: &HashMap<u32, Process>, pid: u32) -> Vec<&Process> {
    let mut chain = Vec::new();
    let mut current = processes.get(&pid);
    while let Some(parent) = current.and_then(|process| processes.get(&process.parent)) {
        if chain.len() == MAX_ANCESTORS {
            break;
        }
        chain.push(parent);
        current = Some(parent);
    }
    chain
}

fn agent_name(process: &Process) -> Option<&'static str> {
    AGENTS.into_iter().find(|agent| *agent == process.name)
}

/// Agents with a terminal, leaving out the ones another agent started and the
/// ones under this Core (its own terminals already have a richer view).
fn outside_agents(processes: &HashMap<u32, Process>, core: u32) -> Vec<(&'static str, &Process)> {
    let mut found: Vec<(&'static str, &Process)> = processes
        .values()
        .filter(|process| process.tty != 0)
        .filter_map(|process| Some((agent_name(process)?, process)))
        .filter(|(_, process)| {
            !ancestors(processes, process.pid)
                .iter()
                .any(|parent| parent.pid == core || agent_name(parent).is_some())
        })
        .collect();
    found.sort_by_key(|(_, process)| process.start_ticks);
    found
}

/// True for an agent inside the tmux server where the Core keeps its own
/// terminals; that server outlives the Core, so ancestry alone misses it.
fn in_lumard_tmux(environ: &[u8], socket: &str) -> bool {
    environ
        .split(|byte| *byte == 0)
        .filter_map(|entry| std::str::from_utf8(entry).ok())
        .filter_map(|entry| entry.strip_prefix("TMUX="))
        .filter_map(|value| value.split(',').next())
        .any(|path| {
            Path::new(path)
                .file_name()
                .is_some_and(|name| name == socket)
        })
}

fn boot_time() -> Option<u64> {
    std::fs::read_to_string("/proc/stat")
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("btime "))
        .and_then(|value| value.trim().parse().ok())
}

fn started_at(process: &Process, boot: u64) -> SystemTime {
    let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as u64;
    UNIX_EPOCH
        + Duration::from_secs(boot)
        + Duration::from_millis(process.start_ticks * 1000 / ticks)
}

/// Messages Claude Code sends itself (a background command ended, a reminder)
/// also arrive as prompts, but say nothing about what the user asked for.
pub(crate) fn is_internal_prompt(text: &str) -> bool {
    [
        "<task-notification",
        "<system-reminder",
        "<command-",
        "<local-command",
    ]
    .iter()
    .any(|tag| text.trim_start().starts_with(tag))
}

/// The last request seen per process (keyed with its start), shown while an
/// internal message is the newest prompt on disk.
type Tasks = HashMap<u32, (u64, String)>;
static LAST_TASKS: Mutex<Option<Tasks>> = Mutex::new(None);

fn keep_task(tasks: &mut Tasks, pid: u32, start: u64, signals: &mut Signals) {
    match &signals.task {
        Some(task) => {
            tasks.insert(pid, (start, task.clone()));
        }
        None if matches!(signals.state, SessionState::Open | SessionState::Unknown) => {
            tasks.remove(&pid);
        }
        None => {
            signals.task = tasks
                .get(&pid)
                .filter(|(seen, _)| *seen == start)
                .map(|(_, task)| task.clone());
        }
    }
}

/// Marks Claude Code puts around what was pasted or attached.
static PASTE_MARKS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"</?pasted_content[^>]*>|\[(?:Image|Pasted text) #\d+[^\]]*\]").unwrap()
});

fn clean_text(text: &str) -> Option<String> {
    let text = PASTE_MARKS.replace_all(text, " ");
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let safe = redact_sensitive_text(&flat);
    if safe.is_empty() {
        return None;
    }
    if safe.chars().count() <= MAX_TEXT_CHARS {
        return Some(safe);
    }
    Some(safe.chars().take(MAX_TEXT_CHARS - 1).collect::<String>() + "…")
}

#[derive(Debug, PartialEq)]
struct Signals {
    state: SessionState,
    since: Option<SystemTime>,
    /// When the newest signal arrived.
    latest: Option<SystemTime>,
    task: Option<String>,
    question: Option<String>,
}

/// What the user asked for, in the field each agent puts it.
fn request_text(payload: &Value) -> Option<String> {
    ["session_title", "prompt", "lastUserInput"]
        .iter()
        .filter_map(|key| payload.get(key)?.as_str())
        .filter(|text| !is_internal_prompt(text))
        .find_map(clean_text)
}

/// Claude Code sends a sentence, Codex and OpenCode the tool that needs a
/// permission, and Antigravity the arguments of its question tool.
fn question_text(payload: &Value) -> Option<String> {
    let text = |pointer: &str| clean_text(payload.pointer(pointer)?.as_str()?);
    text("/message")
        .or_else(|| text("/toolCall/args/questions/0/question"))
        .or_else(|| {
            text("/tool_name").map(|tool| {
                trf!(
                    "quer permissão para usar {tool}",
                    "wants permission to use {tool}"
                )
            })
        })
}

/// The newest file says what the session is doing. Files older than the
/// process belong to a previous owner of the same pid.
fn read_signals(dir: &Path, pid: u32, started: SystemTime) -> Signals {
    let read = |event: &str| {
        let path = dir.join(format!("{pid}.{event}"));
        let at = std::fs::metadata(&path).ok()?.modified().ok()?;
        (at + Duration::from_secs(2) >= started).then_some((at, path))
    };
    let payload = |event: &str| -> Option<Value> {
        serde_json::from_slice(&std::fs::read(read(event)?.1).ok()?).ok()
    };
    let latest = [
        ("start", SessionState::Open),
        ("prompt", SessionState::Working),
        ("tool", SessionState::Working),
        ("done", SessionState::Done),
        ("ask", SessionState::NeedsYou),
    ]
    .into_iter()
    .filter_map(|(event, state)| Some((read(event)?.0, state)))
    .max_by_key(|(at, _)| *at);
    let Some((at, state)) = latest else {
        return Signals {
            state: SessionState::Unknown,
            since: None,
            latest: None,
            task: None,
            question: None,
        };
    };
    let since = match state {
        SessionState::Working => read("prompt").map_or(at, |(prompted, _)| prompted),
        _ => at,
    };
    Signals {
        state,
        since: Some(since),
        latest: Some(at),
        task: (state != SessionState::Open)
            .then(|| request_text(&payload("prompt")?))
            .flatten(),
        question: (state == SessionState::NeedsYou)
            .then(|| question_text(&payload("ask")?))
            .flatten(),
    }
}

fn forget_dead(dir: &Path, processes: &HashMap<u32, Process>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let pid = name
            .to_string_lossy()
            .split_once('.')
            .and_then(|(pid, _)| pid.parse::<u32>().ok());
        if pid.is_some_and(|pid| !processes.contains_key(&pid)) {
            if let Some((agent, hook)) = agent_permissions::owner(&name.to_string_lossy()) {
                agent_permissions::release(dir, agent, hook);
            }
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The registered project or repo that holds `cwd`, else the folder's name.
fn project_label(known: &[(String, String)], cwd: &str) -> String {
    known
        .iter()
        .filter(|(_, path)| Path::new(cwd).starts_with(path))
        .max_by_key(|(_, path)| path.len())
        .map(|(label, _)| label.clone())
        .unwrap_or_else(|| folder_name(cwd))
}

fn folder_name(cwd: &str) -> String {
    Path::new(cwd)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| cwd.to_string())
}

fn known_projects(db: &Arc<Mutex<Connection>>) -> Vec<(String, String)> {
    let Ok(conn) = db.lock() else {
        return Vec::new();
    };
    let rows: Vec<(String, String, String)> = conn
        .prepare("SELECT id, name, path FROM projects")
        .and_then(|mut stmt| {
            let rows = stmt
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                .collect();
            rows
        })
        .unwrap_or_default();
    rows.into_iter()
        .flat_map(|(id, name, path)| {
            let mut found = vec![(name.clone(), path.clone())];
            found.extend(
                git_targets(&conn, &id, &name, &path)
                    .into_iter()
                    .map(|target| (target.label, target.path)),
            );
            found
        })
        .collect()
}

/// An approved command keeps `ask` as the newest signal until it ends. It shows
/// up as a child of the agent that started after the question.
fn runs_since(
    processes: &HashMap<u32, Process>,
    pid: u32,
    since: SystemTime,
    boot: u64,
    now: SystemTime,
    hooks: &[u32],
) -> bool {
    processes
        .values()
        .filter(|process| process.parent == pid && !hooks.contains(&process.pid))
        .map(|process| started_at(process, boot))
        .any(|started| {
            started > since
                && now
                    .duration_since(started)
                    .is_ok_and(|age| age >= COMMAND_MIN_AGE)
        })
}

/// The question was settled in the terminal: the turn moved on after it. A tool
/// that ended right after the question was already running beside it.
fn answered_elsewhere(signals: &Signals, asked: SystemTime) -> bool {
    let margin = match signals.state {
        SessionState::Working => PARALLEL_TOOL_MARGIN,
        SessionState::Done | SessionState::Open => Duration::ZERO,
        SessionState::NeedsYou | SessionState::Unknown => return false,
    };
    signals.latest.is_some_and(|at| at > asked + margin)
}

/// A pending request of a listed session and the folder where it is answered.
pub fn permission_of(pid: u32, id: &str) -> Option<(PathBuf, &'static str, PermissionRequest)> {
    let dir = signal_dir()?;
    let found = scan(&dir).into_iter().find(|found| found.pid == pid)?;
    let request = found.permission.filter(|request| request.id == id)?;
    Some((dir, found.agent, request))
}

struct Found {
    running: bool,
    permission: Option<PermissionRequest>,
    agent: &'static str,
    pid: u32,
    cwd: String,
    started: SystemTime,
    signals: Signals,
}

fn scan(dir: &Path) -> Vec<Found> {
    let processes = own_processes();
    forget_dead(dir, &processes);
    let Some(boot) = boot_time() else {
        return Vec::new();
    };
    let socket = std::env::var("LUMARD_TMUX_SOCKET").unwrap_or_else(|_| "lumard".to_string());
    let mut guard = LAST_TASKS.lock().unwrap_or_else(|error| error.into_inner());
    let tasks = guard.get_or_insert_default();
    tasks.retain(|pid, _| processes.contains_key(pid));
    outside_agents(&processes, std::process::id())
        .into_iter()
        .filter(|(_, process)| {
            !std::fs::read(format!("/proc/{}/environ", process.pid))
                .is_ok_and(|environ| in_lumard_tmux(&environ, &socket))
        })
        .filter_map(|(agent, process)| {
            let started = started_at(process, boot);
            let mut signals = read_signals(dir, process.pid, started);
            keep_task(tasks, process.pid, process.start_ticks, &mut signals);
            let now = SystemTime::now();
            let mut requests = agent_permissions::pending(dir, process.pid, |hook| {
                processes
                    .get(&hook)
                    .filter(|child| child.parent == process.pid)
                    .map(|child| child.start_ticks)
            });
            let hooks: Vec<u32> = requests.iter().map(|request| request.hook).collect();
            let runs = |since| runs_since(&processes, process.pid, since, boot, now, &hooks);
            requests.retain(|request| {
                let answered = answered_elsewhere(&signals, request.since) || runs(request.since);
                if answered {
                    agent_permissions::release(dir, process.pid, request.hook);
                }
                !answered
            });
            let permission = requests.into_iter().next();
            if let Some(request) = &permission {
                signals.state = SessionState::NeedsYou;
                signals.since = Some(request.since);
                signals.question = Some(trf!(
                    "quer permissão para usar {}",
                    "wants permission to use {}",
                    request.tool
                ));
            }
            let running = permission.is_none() && signals.since.is_some_and(runs);
            Some(Found {
                running,
                permission,
                agent,
                pid: process.pid,
                cwd: std::fs::read_link(format!("/proc/{}/cwd", process.pid))
                    .ok()?
                    .to_string_lossy()
                    .into_owned(),
                started,
                signals,
            })
        })
        .collect()
}

fn iso(at: SystemTime) -> String {
    DateTime::<Utc>::from(at).to_rfc3339()
}

fn active_of(dir: &Path, found: &[Found], known: &[(String, String)]) -> Vec<ActiveSession> {
    found
        .iter()
        .filter(|found| {
            matches!(
                found.signals.state,
                SessionState::Working | SessionState::NeedsYou
            )
        })
        .map(|found| {
            let since = agent_turns::prompted_at(found.pid)
                .or_else(|| {
                    std::fs::metadata(dir.join(format!("{}.prompt", found.pid)))
                        .ok()?
                        .modified()
                        .ok()
                })
                .unwrap_or(found.started);
            ActiveSession {
                pid: found.pid,
                agent: found.agent,
                project: project_label(known, &found.cwd),
                root: agent_conflicts::checkout_root(&found.cwd),
                edited: agent_conflicts::edited_since(dir, found.pid, &found.cwd, since),
            }
        })
        .collect()
}

/// The sessions in the middle of a turn, with what each one edited in it.
pub async fn active(db: &Arc<Mutex<Connection>>) -> Vec<ActiveSession> {
    let Some(dir) = signal_dir() else {
        return Vec::new();
    };
    let known = known_projects(db);
    tokio::task::spawn_blocking(move || active_of(&dir, &scan(&dir), &known))
        .await
        .unwrap_or_default()
}

/// Every agent CLI open in the user's own terminals. Any agent is found by its
/// process; what it is doing comes only from hooks, never guessed.
pub async fn list(db: &Arc<Mutex<Connection>>) -> Vec<AgentSession> {
    let Some(dir) = signal_dir() else {
        return Vec::new();
    };
    let known = known_projects(db);
    let labels = known.clone();
    let (found, active) = tokio::task::spawn_blocking(move || {
        let found = scan(&dir);
        let active = active_of(&dir, &found, &labels);
        (found, active)
    })
    .await
    .unwrap_or_default();
    join_all(found.into_iter().map(|found| {
        let project = project_label(&known, &found.cwd);
        let conflict = agent_conflicts::conflict_of(&active, found.pid);
        async move {
            // Without optional locks, so this never gets in the way of the
            // agent's own git commands.
            let status = run_git(
                &found.cwd,
                &["--no-optional-locks", "status", "--porcelain", "--branch"],
            )
            .await
            .ok();
            let branch = status.as_deref().and_then(parse_branch);
            AgentSession {
                pull: pull_watch::session_pull(&found.cwd, branch.as_deref()).await,
                pid: found.pid,
                agent: found.agent,
                project,
                branch,
                changed_files: status
                    .as_deref()
                    .map(|text| text.lines().filter(|line| !line.starts_with("##")).count()),
                cwd: found.cwd,
                state: found.signals.state,
                since: found.signals.since.map(iso),
                started_at: iso(found.started),
                task: found.signals.task,
                question: found.signals.question,
                permission: found.permission,
                conflict,
            }
        }
    }))
    .await
}

/// A session stopped on a question, without the Git details of `list`.
#[derive(Debug, Clone, PartialEq)]
pub struct WaitingSession {
    pub pid: u32,
    pub agent: &'static str,
    pub project: String,
    pub since: SystemTime,
    /// A command is running, so the question may already be answered.
    pub running: bool,
}

pub async fn waiting(db: &Arc<Mutex<Connection>>) -> Vec<WaitingSession> {
    let Some(dir) = signal_dir() else {
        return Vec::new();
    };
    let mut found = tokio::task::spawn_blocking(move || scan(&dir))
        .await
        .unwrap_or_default();
    found.retain(|found| found.signals.state == SessionState::NeedsYou);
    if found.is_empty() {
        return Vec::new();
    }
    let known = known_projects(db);
    found
        .into_iter()
        .filter_map(|found| {
            Some(WaitingSession {
                pid: found.pid,
                agent: found.agent,
                project: project_label(&known, &found.cwd),
                since: found.signals.since?,
                running: found.running,
            })
        })
        .collect()
}

fn parse_branch(status: &str) -> Option<String> {
    let head = status.lines().next()?.strip_prefix("## ")?;
    let head = head.strip_prefix("No commits yet on ").unwrap_or(head);
    let name = head.split("...").next()?;
    (!name.starts_with("HEAD (")).then(|| name.to_string())
}

/// The agent, the project and the last request of a listed session.
pub async fn described(
    db: &Arc<Mutex<Connection>>,
    pid: u32,
) -> Option<(&'static str, String, Option<String>)> {
    let dir = signal_dir()?;
    let found =
        tokio::task::spawn_blocking(move || scan(&dir).into_iter().find(|found| found.pid == pid))
            .await
            .ok()??;
    let project = project_label(&known_projects(db), &found.cwd);
    Some((found.agent, project, found.signals.task))
}

/// The folder of a listed session; `None` for any other process.
pub fn session_folder(pid: u32) -> Option<String> {
    scan(&signal_dir()?)
        .into_iter()
        .find(|found| found.pid == pid)
        .map(|found| folder_name(&found.cwd))
}

/// The window a session lives in: one owned by an ancestor of the process.
/// An editor can own several, so the one titled after the folder wins.
pub fn window_of<'a>(windows: &'a [WindowInfo], pid: u32, folder: &str) -> Option<&'a WindowInfo> {
    let processes = own_processes();
    let owners: Vec<u32> = ancestors(&processes, pid)
        .iter()
        .map(|process| process.pid)
        .collect();
    pick_window(windows, &owners, folder)
}

fn pick_window<'a>(
    windows: &'a [WindowInfo],
    owners: &[u32],
    folder: &str,
) -> Option<&'a WindowInfo> {
    let owner = owners
        .iter()
        .find(|owner| windows.iter().any(|window| window.pid == **owner))?;
    let mut owned = windows.iter().filter(|window| window.pid == *owner);
    let folder = folder.to_lowercase();
    owned
        .clone()
        .find(|window| window.caption.to_lowercase().contains(&folder))
        .or_else(|| owned.next())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(pid: u32, parent: u32, tty: i64, name: &str) -> (u32, Process) {
        let process = Process {
            pid,
            parent,
            tty,
            start_ticks: u64::from(pid),
            name: name.to_string(),
        };
        (pid, process)
    }

    fn write(dir: &Path, name: &str, content: &str, age_seconds: u64) {
        let path = dir.join(name);
        std::fs::write(&path, content).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(age_seconds))
            .unwrap();
    }

    #[test]
    fn a_command_started_after_the_question_means_it_was_answered() {
        let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as u64;
        let at = |seconds: u64| UNIX_EPOCH + Duration::from_secs(1_000 + seconds);
        let child = |parent: u32, seconds: u64| {
            let (pid, mut process) = process(20, parent, 0, "bash");
            process.start_ticks = seconds * ticks;
            HashMap::from([(pid, process)])
        };
        let runs = |processes: &HashMap<u32, Process>, now: u64| {
            runs_since(processes, 10, at(100), 1_000, at(now), &[])
        };
        assert!(runs(&child(10, 110), 200));
        assert!(!runs(&child(10, 90), 200));
        assert!(!runs(&child(10, 198), 200));
        assert!(!runs(&child(11, 110), 200));
    }

    fn long_ago() -> SystemTime {
        SystemTime::now() - Duration::from_secs(3_600)
    }

    #[test]
    fn reads_a_process_whose_name_has_parentheses() {
        let raw = "42 (a) b) S 7 42 42 34817 42 4194304 1 0 0 0 1 2 0 0 20 0 9 0 12345 1 1";
        let parsed = parse_stat(raw).unwrap();
        assert_eq!(
            (parsed.pid, parsed.parent, parsed.tty, parsed.start_ticks),
            (42, 7, 34817, 12345)
        );
        assert_eq!(parsed.name, "a) b");
    }

    #[test]
    fn lists_only_top_level_agents_in_terminals_outside_the_core() {
        let processes = HashMap::from([
            process(10, 1, 0, "zed-editor"),
            process(11, 10, 5, "zsh"),
            process(12, 11, 5, "claude"),
            process(13, 12, 5, "zsh"),
            process(14, 13, 5, "claude"),
            process(20, 1, 0, "lumard-core"),
            process(21, 20, 6, "codex"),
            process(30, 1, 0, "claude"),
            process(40, 1, 7, "codex"),
        ]);
        let pids: Vec<u32> = outside_agents(&processes, 20)
            .iter()
            .map(|(_, process)| process.pid)
            .collect();
        assert_eq!(pids, vec![12, 40]);
    }

    #[test]
    fn recognizes_the_core_tmux_by_socket_name() {
        assert!(in_lumard_tmux(
            b"A=1\0TMUX=/tmp/tmux-1000/lumard,1,0\0",
            "lumard"
        ));
        assert!(!in_lumard_tmux(
            b"TMUX=/tmp/tmux-1000/default,1,0\0",
            "lumard"
        ));
        assert!(!in_lumard_tmux(b"A=1\0", "lumard"));
    }

    #[test]
    fn the_newest_signal_decides_the_state() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        assert_eq!(
            read_signals(path, 7, long_ago()).state,
            SessionState::Unknown
        );

        write(path, "7.start", "", 60);
        assert_eq!(read_signals(path, 7, long_ago()).state, SessionState::Open);

        write(path, "7.prompt", r#"{"prompt":"corrige  o\nCI"}"#, 50);
        write(path, "7.tool", "", 40);
        let working = read_signals(path, 7, long_ago());
        assert_eq!(working.state, SessionState::Working);
        assert_eq!(working.task.as_deref(), Some("corrige o CI"));
        let age = working.since.unwrap().elapsed().unwrap().as_secs();
        assert!((49..=52).contains(&age));

        write(path, "7.ask", r#"{"message":"quer rodar Bash"}"#, 30);
        let asking = read_signals(path, 7, long_ago());
        assert_eq!(asking.state, SessionState::NeedsYou);
        assert_eq!(asking.question.as_deref(), Some("quer rodar Bash"));

        write(path, "7.tool", "", 20);
        assert_eq!(
            read_signals(path, 7, long_ago()).state,
            SessionState::Working
        );
        write(path, "7.done", "", 10);
        assert_eq!(read_signals(path, 7, long_ago()).state, SessionState::Done);
    }

    #[test]
    fn signals_from_a_previous_owner_of_the_pid_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "7.ask", r#"{"message":"x"}"#, 600);
        let started = SystemTime::now() - Duration::from_secs(60);
        assert_eq!(
            read_signals(dir.path(), 7, started).state,
            SessionState::Unknown
        );
    }

    #[test]
    fn names_the_deepest_registered_project() {
        let known = vec![
            ("Loja".to_string(), "/p/loja".to_string()),
            ("Loja/api".to_string(), "/p/loja/api".to_string()),
        ];
        assert_eq!(project_label(&known, "/p/loja/api/src"), "Loja/api");
        assert_eq!(project_label(&known, "/p/loja-antiga"), "loja-antiga");
    }

    #[test]
    fn reads_the_branch_from_git_status() {
        assert_eq!(
            parse_branch("## main...origin/main [ahead 1]\n M a").as_deref(),
            Some("main")
        );
        assert_eq!(
            parse_branch("## No commits yet on dev").as_deref(),
            Some("dev")
        );
        assert_eq!(parse_branch("## HEAD (no branch)"), None);
    }

    #[test]
    fn prefers_the_window_titled_after_the_folder() {
        let window = |id: &str, pid: u32, caption: &str| WindowInfo {
            id: id.to_string(),
            caption: caption.to_string(),
            class: "zed".to_string(),
            minimized: false,
            desktops: vec![1],
            pid,
        };
        let windows = [
            window("a", 10, "horta — main.rs"),
            window("b", 10, "Loja — app.ts"),
            window("c", 99, "loja"),
        ];
        assert_eq!(pick_window(&windows, &[11, 10], "loja").unwrap().id, "b");
        assert_eq!(pick_window(&windows, &[11, 10], "outra").unwrap().id, "a");
        assert!(pick_window(&windows, &[11], "loja").is_none());
    }

    #[test]
    fn marks_of_pasted_content_are_left_out() {
        assert_eq!(
            clean_text(
                "[Image #1] essa tela <pasted_content id=\"8e23\">\nContexto</pasted_content> [x]"
            )
            .as_deref(),
            Some("essa tela Contexto [x]")
        );
        assert_eq!(clean_text("[Image #1]"), None);
    }

    #[test]
    fn an_internal_message_keeps_the_last_real_request() {
        let dir = tempfile::tempdir().unwrap();
        let started = SystemTime::now() - Duration::from_secs(60);
        let prompt = |text: &str| {
            let payload = serde_json::json!({ "prompt": text }).to_string();
            std::fs::write(dir.path().join("7.prompt"), payload).unwrap();
            read_signals(dir.path(), 7, started)
        };
        let mut tasks = Tasks::new();
        let mut asked = prompt("corrige o CI");
        keep_task(&mut tasks, 7, 100, &mut asked);
        let mut internal = prompt("<task-notification> <task-id>b8</task-id>");
        assert_eq!(internal.task, None);
        let mut reused_pid = prompt("<task-notification> x");
        keep_task(&mut tasks, 7, 100, &mut internal);
        assert_eq!(internal.task.as_deref(), Some("corrige o CI"));
        keep_task(&mut tasks, 7, 999, &mut reused_pid);
        assert_eq!(reused_pid.task, None);
    }

    #[test]
    fn reads_the_request_and_the_question_of_every_agent() {
        use serde_json::json;
        let asked = |payload: Value| request_text(&payload);
        assert_eq!(asked(json!({ "prompt": "a" })).as_deref(), Some("a"));
        assert_eq!(asked(json!({ "lastUserInput": "b" })).as_deref(), Some("b"));
        let question = |payload: Value| question_text(&payload).unwrap();
        assert_eq!(question(json!({ "message": "posso?" })), "posso?");
        assert_eq!(
            question(json!({ "tool_name": "Bash", "tool_input": { "command": "ls" } })),
            "quer permissão para usar Bash"
        );
        assert_eq!(
            question(json!({ "toolCall": { "args": { "questions": [{ "question": "qual?" }] } } })),
            "qual?"
        );
    }
}
