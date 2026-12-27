use super::*;

impl TerminalManager {
    pub fn create_shell(
        &self,
        cwd: Option<&str>,
        project_id: Option<String>,
    ) -> Result<TerminalDescriptor, String> {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".to_string());
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
        let directory = cwd.unwrap_or(&home);
        self.create(
            "shell",
            Path::new(directory),
            project_id,
            &shell,
            &["-l"],
            None,
            false,
            None,
        )
    }

    pub fn create_agent(
        &self,
        kind: &str,
        cwd: &str,
        project_id: String,
        autonomous: bool,
        prompt: Option<&str>,
    ) -> Result<TerminalDescriptor, String> {
        self.create_agent_inner(kind, cwd, Some(project_id), autonomous, prompt, None)
    }

    pub fn create_agent_run(
        &self,
        kind: &str,
        cwd: &str,
        project_id: String,
        autonomous: bool,
        prompt: Option<&str>,
        run_id: &str,
    ) -> Result<TerminalDescriptor, String> {
        self.create_agent_inner(
            kind,
            cwd,
            Some(project_id),
            autonomous,
            prompt,
            Some(run_id),
        )
    }

    /// Starts an agent for host/container diagnostics without inventing a
    /// registered source project. It is still a persistent, reviewable agent
    /// terminal and uses the CLI's normal permission prompts.
    pub fn create_diagnostic_agent(
        &self,
        kind: &str,
        cwd: &str,
        prompt: &str,
    ) -> Result<TerminalDescriptor, String> {
        self.create_agent_inner(kind, cwd, None, false, Some(prompt), None)
    }

    fn create_agent_inner(
        &self,
        kind: &str,
        cwd: &str,
        project_id: Option<String>,
        autonomous: bool,
        prompt: Option<&str>,
        commit_guard_run: Option<&str>,
    ) -> Result<TerminalDescriptor, String> {
        let executable = match kind {
            "claude" => "claude",
            "codex" => "codex",
            "opencode" => "opencode",
            "agy" => "agy",
            _ => return Err("AGENT_NOT_INSTALLED".to_string()),
        };
        let path = find_executable(executable).ok_or_else(|| "AGENT_NOT_INSTALLED".to_string())?;
        let title = match kind {
            "claude" => "Claude Code",
            "codex" => "Codex",
            "agy" => "Antigravity",
            _ => "OpenCode",
        };
        // The prompt goes in as an argument: typing it into the PTY right after
        // spawn is lost while the TUI is still starting up.
        let prompt = prompt
            .map(str::trim)
            .filter(|prompt| !prompt.is_empty())
            .map(|prompt| {
                if prompt.starts_with('-') {
                    format!(" {prompt}")
                } else {
                    prompt.to_string()
                }
            });
        let mut args: Vec<&str> = Vec::new();
        match kind {
            "agy" => {
                args.push("--dangerously-skip-permissions");
                if let Some(prompt) = prompt.as_deref() {
                    args.extend(["-i", prompt]);
                }
            }
            "opencode" => {
                if let Some(prompt) = prompt.as_deref() {
                    args.extend(["--prompt", prompt]);
                }
            }
            kind => {
                if kind == "claude" {
                    args.extend(["--settings", CLAUDE_HOOKS]);
                    if autonomous {
                        args.extend(["--permission-mode", "acceptEdits"]);
                    }
                } else if kind == "codex" && autonomous {
                    args.push("--full-auto");
                }
                if let Some(prompt) = prompt.as_deref() {
                    args.push(prompt);
                }
            }
        }
        self.create(
            kind,
            Path::new(cwd),
            project_id,
            &path,
            &args,
            Some(title),
            true,
            commit_guard_run,
        )
    }

    #[cfg(test)]
    pub(crate) fn create_for_test(
        &self,
        kind: &str,
        executable: &str,
        args: &[&str],
    ) -> Result<TerminalDescriptor, String> {
        self.create(
            kind,
            Path::new("/tmp"),
            None,
            executable,
            args,
            None,
            true,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn create(
        &self,
        kind: &str,
        cwd: &Path,
        project_id: Option<String>,
        executable: &str,
        args: &[&str],
        title: Option<&str>,
        persist: bool,
        commit_guard_run: Option<&str>,
    ) -> Result<TerminalDescriptor, String> {
        if self
            .sessions
            .lock()
            .map_err(|_| "TERMINAL_LIMIT_REACHED")?
            .len()
            >= 16
        {
            return Err("TERMINAL_LIMIT_REACHED".to_string());
        }
        let id = Uuid::new_v4().to_string();
        let title = title.map(str::to_string).unwrap_or_else(|| {
            Path::new(executable)
                .file_name()
                .and_then(|v| v.to_str())
                .unwrap_or(kind)
                .to_string()
        });
        let signal = (kind == "claude" && persist).then(|| signal_file(&id));
        if let Some(path) = &signal {
            let _ = std::fs::create_dir_all(exit_dir());
            let _ = std::fs::remove_file(path);
        }
        let tmux = match (persist, &self.tmux_socket) {
            (true, Some(socket)) => Some(TmuxSession::start(
                socket,
                &id,
                kind,
                &title,
                project_id.as_deref(),
                cwd,
                executable,
                args,
                signal.as_deref(),
                commit_guard_run,
            )?),
            _ => None,
        };
        let command = match &tmux {
            Some(tmux) => tmux.attach_command(),
            None => {
                let mut command = CommandBuilder::new(executable);
                command.args(args);
                command.cwd(cwd);
                apply_agent_env(&mut command);
                if let Some(run_id) = commit_guard_run {
                    for (key, value) in super::env::commit_guard_env(run_id)? {
                        command.env(key, value);
                    }
                }
                if let Some(path) = &signal {
                    command.env("LUMARD_SIGNAL_FILE", path);
                }
                command
            }
        };
        let descriptor = TerminalDescriptor {
            id,
            kind: kind.to_string(),
            title,
            project_id,
            cwd: cwd.to_string_lossy().into_owned(),
            running: true,
            exit_code: None,
        };
        let attached = self.attach(descriptor, command, tmux.clone(), String::new());
        if attached.is_err() {
            if let Some(tmux) = &tmux {
                tmux.kill();
            }
        }
        attached
    }
}
