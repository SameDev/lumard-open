use lumard_language::trf;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::Value;

const CLAUDE: &str = include_str!("../../../infra/hooks/claude-code.json");
const CODEX: &str = include_str!("../../../infra/hooks/codex.json");
const ANTIGRAVITY: &str = include_str!("../../../infra/hooks/antigravity.json");
const OPENCODE: &str = include_str!("../../../infra/hooks/opencode.js");
/// The name of our entry in Antigravity's `hooks.json`.
const ENTRY: &str = "lumard";
/// Every command of ours writes to this folder, which is how they are told
/// apart from the user's own hooks.
const MARKER: &str = "/lumard-agents";

/// Text is kept as it was written, so the user's settings keep their order
/// and formatting and only the groups of ours change.
type Settings = IndexMap<String, Box<RawValue>>;
type Events = IndexMap<String, Vec<Box<RawValue>>>;

#[derive(Deserialize)]
struct HookFile {
    hooks: Events,
}

/// An agent whose own extension point tells what each session is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookedAgent {
    Claude,
    Codex,
    OpenCode,
    Antigravity,
}

impl HookedAgent {
    pub const ALL: [HookedAgent; 4] = [
        HookedAgent::Claude,
        HookedAgent::Codex,
        HookedAgent::OpenCode,
        HookedAgent::Antigravity,
    ];

    /// The same ids `agent_sessions` reports.
    pub fn id(self) -> &'static str {
        match self {
            HookedAgent::Claude => "claude",
            HookedAgent::Codex => "codex",
            HookedAgent::OpenCode => "opencode",
            HookedAgent::Antigravity => "agy",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|agent| agent.id() == id)
    }

    /// Where the agent keeps the user's configuration.
    pub(crate) fn folder(self) -> Option<PathBuf> {
        let from_env = |name: &str| {
            std::env::var_os(name)
                .filter(|dir| !dir.is_empty())
                .map(PathBuf::from)
        };
        let home = |dir: &str| dirs::home_dir().map(|home| home.join(dir));
        match self {
            HookedAgent::Claude => from_env("CLAUDE_CONFIG_DIR").or_else(|| home(".claude")),
            HookedAgent::Codex => from_env("CODEX_HOME").or_else(|| home(".codex")),
            HookedAgent::OpenCode => dirs::config_dir().map(|dir| dir.join("opencode")),
            HookedAgent::Antigravity => home(".gemini/config"),
        }
    }

    pub fn path(self) -> Option<PathBuf> {
        let file = match self {
            HookedAgent::Claude => "settings.json",
            HookedAgent::Codex | HookedAgent::Antigravity => "hooks.json",
            HookedAgent::OpenCode => "plugins/lumard-agents.js",
        };
        self.folder().map(|dir| dir.join(file))
    }

    /// Whether the user has this agent: its configuration folder exists.
    pub fn is_present(self) -> bool {
        self.folder().is_some_and(|dir| dir.is_dir())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HookStatus {
    Installed,
    /// Some of ours are there, but not the ones this version ships.
    Outdated,
    Missing,
}

#[derive(Debug)]
pub enum HookError {
    AgentNotFound,
    Unreadable(String),
    ChangedMeanwhile,
    Io(std::io::Error),
}

impl From<std::io::Error> for HookError {
    fn from(error: std::io::Error) -> Self {
        HookError::Io(error)
    }
}

impl From<serde_json::Error> for HookError {
    fn from(error: serde_json::Error) -> Self {
        // Only the position: the file may hold secrets.
        HookError::Unreadable(trf!(
            "linha {}, coluna {}",
            "line {}, column {}",
            error.line(),
            error.column()
        ))
    }
}

fn is_ours(group: &RawValue) -> bool {
    let Ok(group) = serde_json::from_str::<Value>(group.get()) else {
        return false;
    };
    let Some(hooks) = group.get("hooks").and_then(Value::as_array) else {
        return false;
    };
    !hooks.is_empty()
        && hooks.iter().all(|hook| {
            hook.get("command")
                .and_then(Value::as_str)
                .is_some_and(|command| command.contains(MARKER))
        })
}

fn shipped(source: &str) -> Result<Events, HookError> {
    let file: HookFile = serde_json::from_str(source)?;
    file.hooks
        .into_iter()
        .map(|(event, groups)| {
            let groups = groups
                .iter()
                .map(|group| {
                    let value: Value = serde_json::from_str(group.get())?;
                    // A group sits three levels deep in the settings file.
                    let text = serde_json::to_string_pretty(&value)?.replace('\n', "\n      ");
                    RawValue::from_string(text)
                })
                .collect::<Result<_, _>>()?;
            Ok((event, groups))
        })
        .collect()
}

fn parse(text: &str) -> Result<(Settings, Events), HookError> {
    let settings: Settings = if text.trim().is_empty() {
        Settings::new()
    } else {
        serde_json::from_str(text)?
    };
    let events = match settings.get("hooks") {
        Some(raw) => serde_json::from_str(raw.get())?,
        None => Events::new(),
    };
    Ok((settings, events))
}

fn values(groups: &[Box<RawValue>]) -> Vec<Value> {
    groups
        .iter()
        .filter_map(|group| serde_json::from_str(group.get()).ok())
        .collect()
}

fn groups_status(text: &str, source: &str) -> Result<HookStatus, HookError> {
    let (_, events) = parse(text)?;
    let ours: IndexMap<String, Vec<Value>> = events
        .into_iter()
        .map(|(event, mut groups)| {
            groups.retain(|group| is_ours(group));
            (event, values(&groups))
        })
        .filter(|(_, groups)| !groups.is_empty())
        .collect();
    if ours.is_empty() {
        return Ok(HookStatus::Missing);
    }
    let expected: IndexMap<String, Vec<Value>> = shipped(source)?
        .into_iter()
        .map(|(event, groups)| (event, values(&groups)))
        .collect();
    Ok(if ours == expected {
        HookStatus::Installed
    } else {
        HookStatus::Outdated
    })
}

/// The `hooks` object at its depth in the file. Groups are copied verbatim, so
/// a serializer cannot be trusted to indent around them.
fn layout(events: &Events) -> Result<Box<RawValue>, HookError> {
    let entries = events
        .iter()
        .map(|(event, groups)| {
            let name = serde_json::to_string(event)?;
            let groups: Vec<&str> = groups.iter().map(|group| group.get()).collect();
            Ok(format!(
                "    {name}: [\n      {}\n    ]",
                groups.join(",\n      ")
            ))
        })
        .collect::<Result<Vec<_>, serde_json::Error>>()?;
    Ok(RawValue::from_string(format!(
        "{{\n{}\n  }}",
        entries.join(",\n")
    ))?)
}

/// The settings with our groups replaced by the shipped ones (`install`) or
/// taken out. Everything else stays as the user wrote it.
fn rewrite_groups(text: &str, source: &str, install: bool) -> Result<String, HookError> {
    let (mut settings, mut events) = parse(text)?;
    for groups in events.values_mut() {
        groups.retain(|group| !is_ours(group));
    }
    if install {
        for (event, groups) in shipped(source)? {
            events.entry(event).or_default().extend(groups);
        }
    }
    events.retain(|_, groups| !groups.is_empty());
    if events.is_empty() {
        settings.shift_remove("hooks");
    } else {
        settings.insert("hooks".to_string(), layout(&events)?);
    }
    Ok(serde_json::to_string_pretty(&settings)? + "\n")
}

/// Claude Code reports the plan's limits only to the status line. Ours copies
/// them to the signals folder and then runs the user's own command with the
/// same input, so what they see does not change.
const STATUS_LINE_HEAD: &str = r#"i=$(cat); d="$XDG_RUNTIME_DIR/lumard-agents"; r=${i#*'"rate_limits":'}; if [ -d "$d" ] && [ "$r" != "$i" ]; then (umask 077; printf '%s}}' "${r%%\}\}*}" > "$d/claude.usage.$$" && mv -f "$d/claude.usage.$$" "$d/claude.usage"); fi; printf '%s' "$i" | {
"#;
const STATUS_LINE_TAIL: &str = "\n}";
const NO_STATUS_LINE: &str = "cat > /dev/null";

fn status_line(settings: &Settings) -> Option<(IndexMap<String, Box<RawValue>>, String)> {
    let line: IndexMap<String, Box<RawValue>> =
        serde_json::from_str(settings.get("statusLine")?.get()).ok()?;
    let command = serde_json::from_str(line.get("command")?.get()).ok()?;
    Some((line, command))
}

/// The user's command inside ours, `None` when the command is not ours.
fn wrapped(command: &str) -> Option<&str> {
    command
        .strip_prefix(STATUS_LINE_HEAD)?
        .strip_suffix(STATUS_LINE_TAIL)
}

fn claude_status(text: &str) -> Result<HookStatus, HookError> {
    let (settings, _) = parse(text)?;
    let ours = status_line(&settings).is_some_and(|(_, command)| wrapped(&command).is_some());
    Ok(match (groups_status(text, CLAUDE)?, ours) {
        (HookStatus::Installed, false) | (HookStatus::Missing, true) => HookStatus::Outdated,
        (status, _) => status,
    })
}

fn rewrite_status_line(text: &str, install: bool) -> Result<String, HookError> {
    let (mut settings, _) = parse(text)?;
    let current = status_line(&settings);
    let wrap = |command: &str| format!("{STATUS_LINE_HEAD}{command}{STATUS_LINE_TAIL}");
    match (current, install) {
        (Some((line, command)), _) => {
            let next = match (wrapped(&command), install) {
                (None, true) => wrap(&command),
                (Some(NO_STATUS_LINE), false) => {
                    settings.shift_remove("statusLine");
                    return Ok(serde_json::to_string_pretty(&settings)? + "\n");
                }
                (Some(own), false) => own.to_string(),
                _ => return Ok(text.to_string()),
            };
            let raw = settings["statusLine"].get().replacen(
                line["command"].get(),
                &serde_json::to_string(&next)?,
                1,
            );
            settings.insert("statusLine".to_string(), RawValue::from_string(raw)?);
        }
        (None, true) if !settings.contains_key("statusLine") => {
            let command = serde_json::to_string(&wrap(NO_STATUS_LINE))?;
            let raw = format!("{{\n    \"type\": \"command\",\n    \"command\": {command}\n  }}");
            settings.insert("statusLine".to_string(), RawValue::from_string(raw)?);
        }
        (None, _) => return Ok(text.to_string()),
    }
    Ok(serde_json::to_string_pretty(&settings)? + "\n")
}

fn our_entry() -> Result<Value, HookError> {
    let mut file: IndexMap<String, Value> = serde_json::from_str(ANTIGRAVITY)?;
    Ok(file.shift_remove(ENTRY).unwrap_or_default())
}

fn entry_status(text: &str) -> Result<HookStatus, HookError> {
    let (settings, _) = parse(text)?;
    let Some(entry) = settings.get(ENTRY) else {
        return Ok(HookStatus::Missing);
    };
    let entry: Value = serde_json::from_str(entry.get())?;
    Ok(if entry == our_entry()? {
        HookStatus::Installed
    } else {
        HookStatus::Outdated
    })
}

fn rewrite_entry(text: &str, install: bool) -> Result<String, HookError> {
    let (mut settings, _) = parse(text)?;
    settings.shift_remove(ENTRY);
    if install {
        let entry = serde_json::to_string_pretty(&our_entry()?)?.replace('\n', "\n  ");
        settings.insert(ENTRY.to_string(), RawValue::from_string(entry)?);
    }
    Ok(serde_json::to_string_pretty(&settings)? + "\n")
}

impl HookedAgent {
    fn status_of(self, text: &str) -> Result<HookStatus, HookError> {
        match self {
            HookedAgent::Claude => claude_status(text),
            HookedAgent::Codex => groups_status(text, CODEX),
            HookedAgent::Antigravity => entry_status(text),
            HookedAgent::OpenCode => Ok(match text {
                "" => HookStatus::Missing,
                OPENCODE => HookStatus::Installed,
                _ => HookStatus::Outdated,
            }),
        }
    }

    /// The new file, or `None` when nothing of it is left to keep.
    fn rewrite(self, text: &str, install: bool) -> Result<Option<String>, HookError> {
        match self {
            HookedAgent::Claude => {
                rewrite_status_line(&rewrite_groups(text, CLAUDE, install)?, install).map(Some)
            }
            HookedAgent::Codex => rewrite_groups(text, CODEX, install).map(Some),
            HookedAgent::Antigravity => rewrite_entry(text, install).map(Some),
            HookedAgent::OpenCode => Ok(install.then(|| OPENCODE.to_string())),
        }
    }

    pub fn status(self) -> Result<HookStatus, HookError> {
        self.status_of(&read(&self.path().ok_or(HookError::AgentNotFound)?)?)
    }

    pub fn change(self, backups: &Path, install: bool) -> Result<Option<PathBuf>, HookError> {
        let path = self
            .path()
            .filter(|_| self.is_present())
            .ok_or(HookError::AgentNotFound)?;
        self.apply(&path, backups, install)
    }
}

fn read(path: &Path) -> Result<String, HookError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(error.into()),
    }
}

fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?
        .write_all(text.as_bytes())
}

impl HookedAgent {
    /// Installs or removes our hooks and returns where the previous file was
    /// saved. The new file replaces the old one in a single rename.
    fn apply(
        self,
        path: &Path,
        backups: &Path,
        install: bool,
    ) -> Result<Option<PathBuf>, HookError> {
        // A settings file kept in a dotfiles repo is a link: write to its target.
        let target = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let before = read(&target)?;
        let wanted = if install {
            HookStatus::Installed
        } else {
            HookStatus::Missing
        };
        if self.status_of(&before)? == wanted {
            return Ok(None);
        }
        let after = self.rewrite(&before, install)?;
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S%9f");
        let mut saved = None;
        let mut mode = 0o600;
        if let Ok(metadata) = std::fs::metadata(&target) {
            mode = metadata.mode() & 0o777;
            std::fs::create_dir_all(backups)?;
            let backup = backups.join(format!("{}-hooks-{stamp}.bak", self.id()));
            write_private(&backup, &before)?;
            saved = Some(backup);
        }
        let Some(after) = after else {
            std::fs::remove_file(&target)?;
            return Ok(saved);
        };
        if let Some(folder) = target.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let draft = target.with_file_name(format!(".lumard-hooks-{stamp}.tmp"));
        write_private(&draft, &after)?;
        let swapped = std::fs::set_permissions(&draft, std::fs::Permissions::from_mode(mode))
            .map_err(HookError::from)
            .and_then(|()| {
                if read(&target)? != before {
                    return Err(HookError::ChangedMeanwhile);
                }
                std::fs::rename(&draft, &target).map_err(HookError::from)
            });
        if swapped.is_err() {
            let _ = std::fs::remove_file(&draft);
        }
        swapped.map(|()| saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLAUDE_CODE: HookedAgent = HookedAgent::Claude;

    const MINE: &str = r#"{
  "zeta": { "b": 1, "a": [1, 2] },
  "hooks": {
    "Stop": [
      {
        "hooks": [
          { "type": "command", "command": "meu-script" }
        ]
      }
    ]
  },
  "alfa": true
}
"#;

    #[test]
    fn installing_only_adds_lines_and_removing_restores_the_file() {
        let installed = CLAUDE_CODE.rewrite(MINE, true).unwrap().unwrap();
        assert_eq!(
            CLAUDE_CODE.status_of(&installed).unwrap(),
            HookStatus::Installed
        );
        let mut added = installed.lines();
        for line in MINE.lines() {
            let wanted = line.trim_end_matches(',');
            assert!(
                added.any(|candidate| candidate.trim_end_matches(',') == wanted),
                "perdeu ou moveu: {line}"
            );
        }
        assert_eq!(
            CLAUDE_CODE.rewrite(&installed, false).unwrap().unwrap(),
            MINE
        );
        assert_eq!(
            CLAUDE_CODE.rewrite(&installed, true).unwrap().unwrap(),
            installed
        );
    }

    #[test]
    fn reports_missing_outdated_and_installed() {
        assert_eq!(CLAUDE_CODE.status_of("").unwrap(), HookStatus::Missing);
        assert_eq!(CLAUDE_CODE.status_of(MINE).unwrap(), HookStatus::Missing);
        let old = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"touch x/lumard-agents/y"}]}]}}"#;
        assert_eq!(CLAUDE_CODE.status_of(old).unwrap(), HookStatus::Outdated);
        let updated = CLAUDE_CODE.rewrite(old, true).unwrap().unwrap();
        assert_eq!(
            CLAUDE_CODE.status_of(&updated).unwrap(),
            HookStatus::Installed
        );
        assert!(!updated.contains("touch x"));
    }

    #[test]
    fn a_group_shared_with_the_users_own_command_is_left_alone() {
        let shared = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"a/lumard-agents/b"},{"type":"command","command":"meu"}]}]}}"#;
        assert_eq!(CLAUDE_CODE.status_of(shared).unwrap(), HookStatus::Missing);
        assert!(rewrite_groups(shared, CLAUDE, false)
            .unwrap()
            .contains("meu"));
    }

    #[test]
    fn applies_through_a_link_keeping_the_mode_and_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("dotfiles.json");
        std::fs::write(&real, MINE).unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o640)).unwrap();
        let claude = dir.path().join("claude");
        std::fs::create_dir(&claude).unwrap();
        let link = claude.join("settings.json");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let backups = dir.path().join("backups");

        let saved = CLAUDE_CODE.apply(&link, &backups, true).unwrap().unwrap();
        assert_eq!(std::fs::read_to_string(&saved).unwrap(), MINE);
        assert_eq!(std::fs::metadata(&saved).unwrap().mode() & 0o777, 0o600);
        assert!(link.is_symlink());
        assert_eq!(std::fs::metadata(&real).unwrap().mode() & 0o777, 0o640);
        assert_eq!(
            CLAUDE_CODE.status_of(&read(&link).unwrap()).unwrap(),
            HookStatus::Installed
        );
        assert!(CLAUDE_CODE.apply(&link, &backups, true).unwrap().is_none());

        CLAUDE_CODE.apply(&link, &backups, false).unwrap();
        assert_eq!(std::fs::read_to_string(&real).unwrap(), MINE);
    }

    #[test]
    fn refuses_a_broken_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, "{ \"env\": { \"KEY\": \"segredo\" ").unwrap();
        let Err(HookError::Unreadable(place)) = CLAUDE_CODE.apply(&path, dir.path(), true) else {
            panic!("um arquivo inválido não pode ser reescrito");
        };
        assert!(!place.contains("segredo"));
        assert!(std::fs::read_to_string(&path).unwrap().contains("segredo"));
    }

    #[test]
    fn creates_the_file_when_claude_has_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        assert!(CLAUDE_CODE
            .apply(&path, dir.path(), true)
            .unwrap()
            .is_none());
        assert_eq!(
            CLAUDE_CODE.status_of(&read(&path).unwrap()).unwrap(),
            HookStatus::Installed
        );
        CLAUDE_CODE.apply(&path, dir.path(), false).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}\n");
    }

    #[test]
    fn every_agent_installs_updates_and_restores_the_users_file() {
        let mine = "{\n  \"meu\": {\n    \"Stop\": [ { \"command\": \"x\" } ]\n  }\n}\n";
        for agent in HookedAgent::ALL {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("novo/arquivo");
            let status = || agent.status_of(&read(&path).unwrap()).unwrap();
            assert_eq!(status(), HookStatus::Missing);
            assert!(agent.apply(&path, dir.path(), true).unwrap().is_none());
            assert_eq!(status(), HookStatus::Installed, "{}", agent.id());
            agent.apply(&path, dir.path(), false).unwrap();
            assert_eq!(status(), HookStatus::Missing);
            if agent == HookedAgent::OpenCode {
                assert!(!path.exists());
                std::fs::write(&path, "versão antiga").unwrap();
                assert_eq!(status(), HookStatus::Outdated);
                continue;
            }
            std::fs::write(&path, mine).unwrap();
            agent.apply(&path, dir.path(), true).unwrap();
            assert_eq!(status(), HookStatus::Installed);
            agent.apply(&path, dir.path(), false).unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), mine);
        }
    }

    /// Runs the shipped Antigravity commands the way `agy` does: `sh -c` as a
    /// direct child, with the event on stdin.
    #[test]
    fn antigravity_commands_answer_json_and_ignore_other_programs() {
        let entry = our_entry().unwrap();
        let runtime = tempfile::tempdir().unwrap();
        let signals = runtime.path().join("lumard-agents");
        std::fs::create_dir(&signals).unwrap();
        for event in ["SessionStart", "PreInvocation", "Stop"] {
            let command = entry[event][0]["command"].as_str().unwrap();
            let mut child = std::process::Command::new("sh")
                .args(["-c", command])
                .env("XDG_RUNTIME_DIR", runtime.path())
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(b"{}").unwrap();
            let output = child.wait_with_output().unwrap();
            assert!(output.status.success());
            assert_eq!(output.stdout, b"{}\n");
        }
        assert_eq!(std::fs::read_dir(&signals).unwrap().count(), 0);
    }

    #[test]
    fn the_status_line_keeps_working_and_leaves_the_limits_behind() {
        let mine = "{\n  \"statusLine\": { \"type\": \"command\",  \"command\": \"tr a-z A-Z; echo \\\"fim\\\"\", \"padding\": 0 }\n}\n";
        let installed = CLAUDE_CODE.rewrite(mine, true).unwrap().unwrap();
        assert_eq!(
            CLAUDE_CODE.status_of(&installed).unwrap(),
            HookStatus::Installed
        );
        assert_eq!(
            CLAUDE_CODE.rewrite(&installed, false).unwrap().unwrap(),
            mine
        );
        let hooks_only = rewrite_groups(mine, CLAUDE, true).unwrap();
        assert_eq!(
            CLAUDE_CODE.status_of(&hooks_only).unwrap(),
            HookStatus::Outdated
        );

        let runtime = tempfile::tempdir().unwrap();
        let signals = runtime.path().join("lumard-agents");
        std::fs::create_dir(&signals).unwrap();
        let (settings, _) = parse(&installed).unwrap();
        let (_, command) = status_line(&settings).unwrap();
        let run = |input: &str| {
            let mut child = std::process::Command::new("sh")
                .args(["-c", &command])
                .env("XDG_RUNTIME_DIR", runtime.path())
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            let mut stdin = child.stdin.take().unwrap();
            stdin.write_all(input.as_bytes()).unwrap();
            drop(stdin);
            String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
        };
        assert_eq!(run("{\"a\":1}"), "{\"A\":1}fim\n");
        assert_eq!(std::fs::read_dir(&signals).unwrap().count(), 0);

        let limits = r#"{"five_hour":{"used_percentage":23.5,"resets_at":1},"seven_day":{"used_percentage":41.2,"resets_at":2}}"#;
        let input = format!("{{\"cwd\":\"/x\",\"rate_limits\":{limits},\"b\":{{\"c\":{{}}}}}}");
        assert_eq!(run(&input), input.to_uppercase() + "fim\n");
        assert_eq!(
            std::fs::read_to_string(signals.join("claude.usage")).unwrap(),
            limits
        );
    }
}
