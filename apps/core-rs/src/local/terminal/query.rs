use super::*;

impl TerminalManager {
    pub fn list(&self) -> Vec<TerminalDescriptor> {
        let mut all: Vec<TerminalDescriptor> = self
            .sessions
            .lock()
            .expect("terminal mutex poisoned")
            .values()
            .filter_map(|session| {
                session
                    .lock()
                    .ok()
                    .map(|session| session.descriptor.clone())
            })
            .collect();
        if let Ok(finished) = self.finished.lock() {
            all.extend(finished.values().cloned());
        }
        all
    }

    /// Agent CLI terminals (never plain shells), newest first.
    pub fn agent_terminals(&self) -> Vec<TerminalDescriptor> {
        let sessions = self.sessions.lock().expect("terminal mutex poisoned");
        let mut agents: Vec<(u64, TerminalDescriptor)> = sessions
            .values()
            .filter_map(|session| {
                let session = session.lock().ok()?;
                ["claude", "codex", "opencode", "agy"]
                    .contains(&session.descriptor.kind.as_str())
                    .then(|| (session.seq, session.descriptor.clone()))
            })
            .collect();
        agents.sort_by_key(|(seq, _)| std::cmp::Reverse(*seq));
        let mut all: Vec<TerminalDescriptor> = agents
            .into_iter()
            .map(|(_, descriptor)| descriptor)
            .collect();
        if let Ok(finished) = self.finished.lock() {
            all.extend(finished.values().cloned());
        }
        all
    }

    pub fn replay(&self, id: &str) -> Option<String> {
        self.sessions
            .lock()
            .ok()?
            .get(id)?
            .lock()
            .ok()
            .map(|session| {
                session
                    .output
                    .lock()
                    .ok()
                    .map(|v| v.clone())
                    .unwrap_or_default()
            })
    }

    pub fn descriptor(&self, id: &str) -> Option<TerminalDescriptor> {
        let session = self.sessions.lock().ok().and_then(|v| v.get(id).cloned());
        match session {
            Some(session) => Some(session.lock().ok()?.descriptor.clone()),
            None => self.finished.lock().ok()?.get(id).cloned(),
        }
    }

    /// What the terminal shows right now, as plain text. For a tmux-backed
    /// agent that is the real screen; otherwise the cleaned tail of the output.
    pub fn screen_text(&self, id: &str) -> Option<String> {
        let session = self.sessions.lock().ok()?.get(id)?.clone();
        let session = session.lock().ok()?;
        if let Some(tmux) = &session.tmux {
            if let Some(screen) = tmux.screen() {
                return Some(screen);
            }
        }
        let output = session.output.lock().ok()?;
        let start = output.len().saturating_sub(8_000);
        let start = (start..=output.len())
            .find(|index| output.is_char_boundary(*index))
            .unwrap_or(output.len());
        Some(strip_ansi(&output[start..]))
    }

    /// `(still running, total bytes ever written)`: the byte count keeps
    /// growing while a TUI redraws, even once the replay buffer is capped.
    pub fn activity(&self, id: &str) -> Option<(bool, u64)> {
        let session = self.sessions.lock().ok().and_then(|v| v.get(id).cloned());
        let Some(session) = session else {
            return self.finished.lock().ok()?.get(id).map(|_| (false, 0));
        };
        let session = session.lock().ok()?;
        Some((
            session.descriptor.running,
            session.total_bytes.load(Ordering::Relaxed),
        ))
    }

    pub fn subscribe(&self, id: &str) -> Option<broadcast::Receiver<String>> {
        self.sessions
            .lock()
            .ok()?
            .get(id)?
            .lock()
            .ok()
            .map(|session| session.events.subscribe())
    }
}
