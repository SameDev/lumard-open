use super::*;

impl TerminalManager {
    pub fn write(&self, id: &str, data: &str) -> bool {
        if data.chars().count() > 16_000 {
            return false;
        }
        let session = self.sessions.lock().ok().and_then(|v| v.get(id).cloned());
        let Some(session) = session else {
            return false;
        };
        let Ok(session) = session.lock() else {
            return false;
        };
        session
            .writer
            .lock()
            .map(|mut writer| writer.write_all(data.as_bytes()).is_ok())
            .unwrap_or(false)
    }

    /// The agent's own latest report (via its hooks) and when it arrived.
    pub fn agent_signal(&self, id: &str) -> Option<(AgentSignal, std::time::SystemTime)> {
        let path = signal_file(id);
        let modified = std::fs::metadata(&path).ok()?.modified().ok()?;
        let text = std::fs::read_to_string(&path).ok()?;
        parse_signal(&text).map(|signal| (signal, modified))
    }

    pub(super) fn tmux_of(&self, id: &str) -> Option<TmuxSession> {
        let session = self.sessions.lock().ok()?.get(id)?.clone();
        let session = session.lock().ok()?;
        session.tmux.clone()
    }

    /// Types a message the way a paste would: through tmux's bracketed paste
    /// when the agent asked for it, so a TUI never reads a long line as keys.
    pub fn paste(&self, id: &str, text: &str) -> bool {
        if text.chars().count() > 16_000 {
            return false;
        }
        match self.tmux_of(id) {
            Some(tmux) => tmux.paste(text),
            None => self.write(id, text),
        }
    }

    /// Presses named keys (`Enter`, `Escape`, or a literal character).
    pub fn press(&self, id: &str, keys: &[&str]) -> bool {
        if let Some(tmux) = self.tmux_of(id) {
            return tmux.send_keys(keys);
        }
        keys.iter().all(|key| {
            let data = match *key {
                "Enter" => "\r",
                "Escape" => "\x1b",
                other => other,
            };
            self.write(id, data)
        })
    }

    pub fn resize(&self, id: &str, cols: u16, rows: u16) -> bool {
        let session = self.sessions.lock().ok().and_then(|v| v.get(id).cloned());
        let Some(session) = session else {
            return false;
        };
        session
            .lock()
            .map(|session| {
                session
                    .master
                    .resize(PtySize {
                        cols: cols.clamp(20, 300),
                        rows: rows.clamp(5, 120),
                        pixel_width: 0,
                        pixel_height: 0,
                    })
                    .is_ok()
            })
            .unwrap_or(false)
    }

    pub fn close(&self, id: &str) -> bool {
        let session = self.sessions.lock().ok().and_then(|mut v| v.remove(id));
        let Some(session) = session else {
            let was_finished = self
                .finished
                .lock()
                .ok()
                .is_some_and(|mut finished| finished.remove(id).is_some());
            if was_finished {
                if let Some(socket) = self.tmux_socket.as_deref() {
                    TmuxSession::existing(socket, id).forget();
                }
            }
            return was_finished;
        };
        if let Ok(session) = session.lock() {
            if let Some(tmux) = &session.tmux {
                tmux.kill();
            }
            let _ = session.child.lock().map(|mut child| child.kill());
        }
        true
    }

    pub fn close_all(&self) {
        let ids: Vec<String> = self.list().into_iter().map(|v| v.id).collect();
        for id in ids {
            self.close(&id);
        }
    }
}
