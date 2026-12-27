use std::io::Write;
use std::path::{Path, PathBuf};

use portable_pty::CommandBuilder;

use super::env::{agent_env, apply_agent_env};
use std::process::{Command, Stdio};

/// An agent terminal backed by a tmux session, so the process outlives the
/// Core: the Core only attaches to it and re-attaches after a restart.
#[derive(Clone)]
pub(super) struct TmuxSession {
    pub(super) socket: String,
    pub(super) name: String,
    pub(super) exit_file: PathBuf,
}

pub(super) const SESSION_PREFIX: &str = "lumard-";

pub(super) fn signal_file(id: &str) -> PathBuf {
    exit_dir().join(format!("{SESSION_PREFIX}{id}.signal"))
}
/// Finished runs and their metadata are forgotten after this long.
pub(super) const KEEP_SECONDS: u64 = 7 * 24 * 3600;

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SessionMeta {
    pub(super) socket: String,
    pub(super) kind: String,
    pub(super) title: String,
    pub(super) project_id: Option<String>,
    pub(super) cwd: String,
}

/// `$1` is the file that receives the agent's exit status; tmux ends the
/// session right after, so this is the only place the status survives.
pub(super) const EXIT_WRAPPER: &str =
    r#"f=$1; shift; "$@"; code=$?; printf %s "$code" > "$f"; exit "$code""#;

pub(super) fn tmux_command(socket: &str) -> Command {
    let mut command = Command::new("tmux");
    command.args(["-u", "-L", socket]);
    command.env_remove("TMUX");
    command.stdin(Stdio::null());
    command.stderr(Stdio::null());
    command
}

pub(super) fn exit_dir() -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("lumard-terminals")
}

impl TmuxSession {
    pub(super) fn existing(socket: &str, id: &str) -> Self {
        let name = format!("{SESSION_PREFIX}{id}");
        let exit_file = exit_dir().join(format!("{name}.exit"));
        TmuxSession {
            socket: socket.to_string(),
            name,
            exit_file,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn start(
        socket: &str,
        id: &str,
        kind: &str,
        title: &str,
        project_id: Option<&str>,
        cwd: &Path,
        executable: &str,
        args: &[&str],
        signal: Option<&Path>,
        commit_guard_run: Option<&str>,
    ) -> Result<Self, String> {
        let session = Self::existing(socket, id);
        let spawned_env = match commit_guard_run {
            Some(run_id) => super::env::commit_guard_env(run_id)?,
            None => agent_env(),
        };
        std::fs::create_dir_all(exit_dir()).map_err(|_| "TERMINAL_START_FAILED")?;
        let _ = std::fs::remove_file(&session.exit_file);
        let mut command = tmux_command(socket);
        command.env_clear();
        for (key, value) in &spawned_env {
            command.env(key, value);
        }
        command
            .args([
                "new-session",
                "-d",
                "-s",
                &session.name,
                "-x",
                "120",
                "-y",
                "36",
                "-c",
            ])
            .arg(cwd);
        for (key, value) in &spawned_env {
            if matches!(key.as_str(), "PATH" | "TERM" | "COLORTERM")
                || key.starts_with("LUMARD_AGENT_COMMIT_")
                || key == "LUMARD_REAL_GIT"
            {
                command.arg("-e").arg(format!("{key}={value}"));
            }
        }
        if let Some(path) = signal {
            command
                .arg("-e")
                .arg(format!("LUMARD_SIGNAL_FILE={}", path.display()));
        }
        command
            .args(["sh", "-c", EXIT_WRAPPER, "sh"])
            .arg(&session.exit_file)
            .arg(executable)
            .args(args);
        for (key, value) in [
            ("status", "off"),
            ("prefix", "None"),
            ("window-size", "latest"),
        ] {
            command
                .arg(";")
                .args(["set-option", "-t", &session.name, key, value]);
        }
        let meta = SessionMeta {
            socket: socket.to_string(),
            kind: kind.to_string(),
            title: title.to_string(),
            project_id: project_id.map(str::to_string),
            cwd: cwd.to_string_lossy().into_owned(),
        };
        std::fs::write(
            session.meta_file(),
            serde_json::to_vec(&meta).map_err(|_| "TERMINAL_START_FAILED")?,
        )
        .map_err(|_| "TERMINAL_START_FAILED")?;
        let started = command
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        if !started {
            session.forget();
            return Err("TERMINAL_START_FAILED".to_string());
        }
        Ok(session)
    }

    pub(super) fn attach_command(&self) -> CommandBuilder {
        let mut command = CommandBuilder::new("tmux");
        command.args(["-u", "-L", &self.socket, "attach-session", "-t", &self.name]);
        command.env_clear();
        apply_agent_env(&mut command);
        command.env_remove("TMUX");
        command
    }

    pub(super) fn meta_file(&self) -> PathBuf {
        exit_dir().join(format!("{}.json", self.name))
    }

    pub(super) fn forget(&self) {
        let _ = std::fs::remove_file(signal_file(&self.name[SESSION_PREFIX.len()..]));
        let _ = std::fs::remove_file(&self.exit_file);
        let _ = std::fs::remove_file(self.meta_file());
    }

    pub(super) fn capture(&self, extra: &[&str]) -> Option<String> {
        let output = tmux_command(&self.socket)
            .args(["capture-pane", "-p", "-t", &self.name])
            .args(extra)
            .output()
            .ok()
            .filter(|output| output.status.success())?;
        Some(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// The lines that scrolled off the screen, as raw text for the replay
    /// buffer; attaching only repaints the visible screen.
    pub(super) fn history(&self) -> String {
        self.capture(&["-e", "-J", "-S", "-20000", "-E", "-1"])
            .map(|text| text.replace('\n', "\r\n"))
            .unwrap_or_default()
    }

    pub(super) fn paste(&self, text: &str) -> bool {
        let buffer = format!("lumard-{}", &self.name[SESSION_PREFIX.len()..]);
        let Ok(mut loader) = tmux_command(&self.socket)
            .args(["load-buffer", "-b", &buffer, "-"])
            .stdin(Stdio::piped())
            .spawn()
        else {
            return false;
        };
        let wrote = loader
            .stdin
            .take()
            .is_some_and(|mut stdin| stdin.write_all(text.as_bytes()).is_ok());
        if !wrote || !loader.wait().is_ok_and(|status| status.success()) {
            return false;
        }
        tmux_command(&self.socket)
            .args(["paste-buffer", "-p", "-d", "-b", &buffer, "-t", &self.name])
            .status()
            .is_ok_and(|status| status.success())
    }

    pub(super) fn send_keys(&self, keys: &[&str]) -> bool {
        tmux_command(&self.socket)
            .args(["send-keys", "-t", &self.name])
            .args(keys)
            .status()
            .is_ok_and(|status| status.success())
    }

    pub(super) fn screen(&self) -> Option<String> {
        self.capture(&[])
    }

    pub(super) fn alive(&self) -> bool {
        tmux_command(&self.socket)
            .args(["has-session", "-t", &self.name])
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }

    pub(super) fn exit_code(&self) -> Option<i32> {
        std::fs::read_to_string(&self.exit_file)
            .ok()
            .and_then(|text| text.trim().parse().ok())
    }

    pub(super) fn kill(&self) {
        let _ = tmux_command(&self.socket)
            .args(["kill-session", "-t", &self.name])
            .status();
        self.forget();
    }
}

/// Metadata of every agent terminal this socket ever started, dropping the
/// ones old enough to forget.
pub(super) fn stored_sessions(socket: &str) -> Vec<(String, SessionMeta)> {
    let Ok(entries) = std::fs::read_dir(exit_dir()) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(id) = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_prefix(SESSION_PREFIX))
            .and_then(|name| name.strip_suffix(".json"))
        else {
            continue;
        };
        let Some(meta) = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<SessionMeta>(&bytes).ok())
            .filter(|meta| meta.socket == socket)
        else {
            continue;
        };
        let age = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .map_or(0, |elapsed| elapsed.as_secs());
        if age > KEEP_SECONDS {
            TmuxSession::existing(socket, id).forget();
            continue;
        }
        found.push((id.to_string(), meta));
    }
    found
}
