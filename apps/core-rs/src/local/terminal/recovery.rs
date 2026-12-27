use super::*;

impl TerminalManager {
    /// Re-adopts the agent terminals that survived a Core restart inside tmux
    /// and remembers the ones that ended while the Core was down.
    pub fn recover(&self) -> usize {
        let Some(socket) = self.tmux_socket.as_deref() else {
            return 0;
        };
        let live: Vec<String> = tmux_command(socket)
            .args(["list-sessions", "-F", "#{session_name}"])
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| {
                String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let mut recovered = 0;
        for (id, meta) in stored_sessions(socket) {
            if self.descriptor(&id).is_some() {
                continue;
            }
            let tmux = TmuxSession::existing(socket, &id);
            let mut descriptor = TerminalDescriptor {
                id: id.clone(),
                kind: meta.kind,
                title: meta.title,
                project_id: meta.project_id,
                cwd: meta.cwd,
                running: true,
                exit_code: None,
            };
            if !live.contains(&tmux.name) {
                if let Some(code) = tmux.exit_code() {
                    descriptor.running = false;
                    descriptor.exit_code = Some(code);
                    if let Ok(mut finished) = self.finished.lock() {
                        finished.insert(id, descriptor);
                    }
                } else {
                    tmux.forget();
                }
                continue;
            }
            let mut seed = tmux.history();
            trim_replay(&mut seed);
            let command = tmux.attach_command();
            if self.attach(descriptor, command, Some(tmux), seed).is_ok() {
                recovered += 1;
            }
        }
        recovered
    }

    pub(super) fn attach(
        &self,
        descriptor: TerminalDescriptor,
        command: CommandBuilder,
        tmux: Option<TmuxSession>,
        seed: String,
    ) -> Result<TerminalDescriptor, String> {
        let pty = native_pty_system()
            .openpty(PtySize {
                rows: 36,
                cols: 120,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|_| "TERMINAL_START_FAILED")?;
        let child = pty
            .slave
            .spawn_command(command)
            .map_err(|_| "TERMINAL_START_FAILED")?;
        let reader = pty
            .master
            .try_clone_reader()
            .map_err(|_| "TERMINAL_START_FAILED")?;
        let writer = pty
            .master
            .take_writer()
            .map_err(|_| "TERMINAL_START_FAILED")?;
        let (events, _) = broadcast::channel(128);
        let id = descriptor.id.clone();
        let output = Arc::new(Mutex::new(seed));
        let total_bytes = Arc::new(AtomicU64::new(0));
        let session = Arc::new(Mutex::new(Session {
            tmux: tmux.clone(),
            descriptor: descriptor.clone(),
            master: pty.master,
            writer: Arc::new(Mutex::new(writer)),
            child: Arc::new(Mutex::new(child)),
            output: output.clone(),
            total_bytes: total_bytes.clone(),
            seq: self.next_seq.fetch_add(1, Ordering::Relaxed),
            events: events.clone(),
        }));
        self.sessions
            .lock()
            .map_err(|_| "TERMINAL_START_FAILED")?
            .insert(id, session.clone());
        std::thread::spawn(move || read_output(reader, output, total_bytes, events));
        let child_session = session;
        std::thread::spawn(move || {
            let child = match child_session.lock() {
                Ok(session) => session.child.clone(),
                Err(_) => return,
            };
            // Polling keeps the session and child locks free between checks;
            // a blocking wait() under them froze write/resize/list/close.
            let mut exit_code = loop {
                let polled = match child.lock() {
                    Ok(mut child) => child.try_wait(),
                    Err(_) => break None,
                };
                match polled {
                    Ok(Some(status)) => break i32::try_from(status.exit_code()).ok(),
                    Ok(None) => {}
                    Err(_) => break None,
                }
                std::thread::sleep(std::time::Duration::from_millis(250));
            };
            if let Some(tmux) = &tmux {
                // The attach client is not the agent: its status says nothing
                // about the run, the exit file the wrapper left does.
                exit_code = if tmux.alive() { None } else { tmux.exit_code() };
            }
            if let Ok(mut session) = child_session.lock() {
                session.descriptor.running = false;
                session.descriptor.exit_code = exit_code;
            }
        });
        Ok(descriptor)
    }

    pub(super) fn live_tmux_sessions(&self) -> Vec<String> {
        let Some(socket) = self.tmux_socket.as_deref() else {
            return Vec::new();
        };
        tmux_command(socket)
            .args(["list-sessions", "-F", "#{session_name}"])
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| {
                String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// tmux sessions of this socket that no terminal here owns and that left
    /// no metadata to adopt them by.
    pub fn orphan_sessions(&self) -> Vec<String> {
        let known: Vec<String> = self.list().into_iter().map(|v| v.id).collect();
        self.live_tmux_sessions()
            .into_iter()
            .filter(|name| {
                name.strip_prefix(SESSION_PREFIX)
                    .is_some_and(|id| !known.iter().any(|known| known == id))
            })
            .collect()
    }

    /// Kills one orphan session by name (never one a terminal owns).
    pub fn kill_orphan_session(&self, name: &str) -> bool {
        let Some(socket) = self.tmux_socket.as_deref() else {
            return false;
        };
        if !self.orphan_sessions().iter().any(|orphan| orphan == name) {
            return false;
        }
        let id = &name[SESSION_PREFIX.len()..];
        TmuxSession::existing(socket, id).kill();
        true
    }
}
