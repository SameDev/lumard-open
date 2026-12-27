use portable_pty::CommandBuilder;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

const GIT_GUARD: &str = r#"#!/bin/sh
real_git=${LUMARD_REAL_GIT:-/usr/bin/git}
approval_file=${LUMARD_AGENT_COMMIT_APPROVAL_FILE:-}
session_file=${LUMARD_AGENT_COMMIT_SESSION_FILE:-}
command_name=
expect_value=0
for arg in "$@"; do
  if [ "$expect_value" -eq 1 ]; then expect_value=0; continue; fi
  case "$arg" in
    -C|-c|--git-dir|--work-tree|--namespace) expect_value=1 ;;
    --git-dir=*|--work-tree=*|--namespace=*|--no-pager|--literal-pathspecs|--no-optional-locks) ;;
    --) break ;;
    -*) ;;
    *) command_name=$arg; break ;;
  esac
done
if [ "$command_name" != "commit" ]; then exec "$real_git" "$@"; fi
amending=0
for arg in "$@"; do [ "$arg" = "--amend" ] && amending=1; done
if [ "$amending" -eq 0 ] && [ -n "$session_file" ] && [ -f "$session_file" ]; then exec "$real_git" "$@"; fi
if [ -n "$approval_file" ] && [ -f "$approval_file" ]; then
  approved_at=$(cat "$approval_file" 2>/dev/null)
  now=$(date +%s)
  case "$approved_at" in *[!0-9]*|'') approved_at=0 ;; esac
  if [ "$approved_at" -gt 0 ] && [ $((now - approved_at)) -le 120 ]; then
    rm -f -- "$approval_file"
    exec "$real_git" "$@"
  fi
  rm -f -- "$approval_file"
fi
if [ "$amending" -eq 1 ]; then
  printf '\nLumard permission required\nThe agent asks to run: git commit --amend\nAllow this commit? (y/n)\n'
else
  printf '\nLumard permission required\nThe agent asks to run: git commit\nAllow this commit? (y/n)\n'
fi
IFS= read -r answer || exit 1
case "$answer" in
  y|Y|yes|YES) [ -z "$approval_file" ] || rm -f -- "$approval_file"; exec "$real_git" "$@" ;;
    *) printf 'Commit denied by the user.\n' >&2; exit 1 ;;
esac
"#;

pub fn agent_env() -> Vec<(String, String)> {
    let mut vars: Vec<(String, String)> = std::env::vars()
        .filter(|(key, _)| {
            let uppercase = key.to_ascii_uppercase();
            !(uppercase.contains("API_KEY")
                || uppercase.contains("ACCESS_TOKEN")
                || uppercase.contains("AUTH_TOKEN")
                || uppercase.ends_with("TOKEN")
                || uppercase.contains("SECRET")
                || uppercase.contains("PASSWORD")
                || uppercase.contains("CREDENTIAL"))
        })
        .filter(|(key, _)| !matches!(key.as_str(), "TERM" | "COLORTERM" | "PATH"))
        .collect();
    vars.push(("TERM".to_string(), "xterm-256color".to_string()));
    vars.push(("COLORTERM".to_string(), "truecolor".to_string()));
    vars.push(("PATH".to_string(), agent_path()));
    vars
}

pub fn commit_guard_env(run_id: &str) -> Result<Vec<(String, String)>, String> {
    let safe_id = run_id
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-')
        .collect::<String>();
    if safe_id.is_empty() || safe_id != run_id {
        return Err("Invalid agent run id for Git commit guard.".to_string());
    }
    let root = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("lumard");
    let bin = root.join("agent-bin");
    std::fs::create_dir_all(&bin).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o700))
        .map_err(|error| error.to_string())?;
    let guard = bin.join("git");
    std::fs::write(&guard, GIT_GUARD).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    std::fs::set_permissions(&guard, std::fs::Permissions::from_mode(0o700))
        .map_err(|error| error.to_string())?;
    let real_git = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|dir| dir.join("git"))
        .find(|path| path.is_file() && path.as_path() != guard.as_path())
        .or_else(|| {
            [PathBuf::from("/usr/bin/git"), PathBuf::from("/bin/git")]
                .into_iter()
                .find(|path| path.is_file())
        })
        .ok_or_else(|| "Git executable not found for agent commit guard.".to_string())?;
    let mut values = agent_env();
    let current_path = values
        .iter()
        .find(|(key, _)| key == "PATH")
        .map(|(_, value)| value.clone())
        .unwrap_or_default();
    values.retain(|(key, _)| key != "PATH");
    values.push((
        "PATH".to_string(),
        format!("{}:{current_path}", bin.display()),
    ));
    values.push((
        "LUMARD_REAL_GIT".to_string(),
        real_git.to_string_lossy().into_owned(),
    ));
    values.push((
        "LUMARD_AGENT_COMMIT_APPROVAL_FILE".to_string(),
        std::env::temp_dir()
            .join(format!("lumard-agent-commit-{safe_id}.once"))
            .to_string_lossy()
            .into_owned(),
    ));
    values.push((
        "LUMARD_AGENT_COMMIT_SESSION_FILE".to_string(),
        root.join("agent-commit-approvals")
            .join(format!("{safe_id}.session"))
            .to_string_lossy()
            .into_owned(),
    ));
    Ok(values)
}

pub fn approve_agent_commit(run_id: &str, session: bool) -> Result<(), String> {
    let values = commit_guard_env(run_id)?;
    let get = |key: &str| {
        values
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.clone())
            .ok_or_else(|| format!("Missing {key}"))
    };
    let once = PathBuf::from(get("LUMARD_AGENT_COMMIT_APPROVAL_FILE")?);
    if let Some(parent) = once.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::write(&once, chrono::Utc::now().timestamp().to_string())
        .map_err(|error| error.to_string())?;
    #[cfg(unix)]
    std::fs::set_permissions(&once, std::fs::Permissions::from_mode(0o600))
        .map_err(|error| error.to_string())?;
    if session {
        let path = PathBuf::from(get("LUMARD_AGENT_COMMIT_SESSION_FILE")?);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::write(&path, "approved\n").map_err(|error| error.to_string())?;
        #[cfg(unix)]
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

pub fn clear_agent_commit_once(run_id: &str) {
    let Ok(values) = commit_guard_env(run_id) else {
        return;
    };
    if let Some((_, path)) = values
        .iter()
        .find(|(key, _)| key == "LUMARD_AGENT_COMMIT_APPROVAL_FILE")
    {
        let _ = std::fs::remove_file(path);
    }
}

pub fn clear_agent_commit_session(run_id: &str) {
    let Ok(values) = commit_guard_env(run_id) else {
        return;
    };
    if let Some((_, path)) = values
        .iter()
        .find(|(key, _)| key == "LUMARD_AGENT_COMMIT_SESSION_FILE")
    {
        let _ = std::fs::remove_file(path);
    }
}

pub fn clear_agent_commit_approval(run_id: &str) {
    let safe_id = run_id
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-')
        .collect::<String>();
    if safe_id.is_empty() || safe_id != run_id {
        return;
    }
    let _ = std::fs::remove_file(
        std::env::temp_dir().join(format!("lumard-agent-commit-{safe_id}.once")),
    );
    let root = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("lumard");
    let _ = std::fs::remove_file(
        root.join("agent-commit-approvals")
            .join(format!("{safe_id}.session")),
    );
}

pub(super) fn apply_agent_env(command: &mut CommandBuilder) {
    command.env_clear();
    for (key, value) in agent_env() {
        command.env(key, value);
    }
}

/// The Core runs under systemd, whose PATH lacks the per-user bin dirs where
/// the agent CLIs live; the spawned terminal gets the same augmented PATH.
/// `LUMARD_AGENT_PATH_FIRST` puts one more directory ahead of all of them
/// (a stand-in agent for tests and sandboxes).
fn agent_path() -> String {
    let inherited = std::env::var("PATH").unwrap_or_default();
    let base = match std::env::var("HOME") {
        Ok(home) => format!("{home}/.local/bin:{home}/.opencode/bin:{inherited}"),
        Err(_) => inherited,
    };
    match std::env::var("LUMARD_AGENT_PATH_FIRST") {
        Ok(first) if !first.trim().is_empty() => format!("{first}:{base}"),
        _ => base,
    }
}

/// Whether the CLI behind an agent kind is on the agent PATH right now.
pub fn agent_installed(kind: &str) -> bool {
    matches!(kind, "claude" | "codex" | "opencode" | "agy") && find_executable(kind).is_some()
}

pub(super) fn find_executable(name: &str) -> Option<String> {
    std::env::split_paths(&agent_path())
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
        .map(|path| path.to_string_lossy().into_owned())
}
