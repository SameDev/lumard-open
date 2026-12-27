/// Hooks Claude Code runs on its own events; each appends the event's JSON
/// (from stdin) to the file named by `LUMARD_SIGNAL_FILE`. That is a signal
/// from the agent itself, so it needs neither a token nor a network call.
pub const CLAUDE_HOOKS: &str = r#"{"hooks":{"Notification":[{"hooks":[{"type":"command","command":"cat >> \"$LUMARD_SIGNAL_FILE\"; echo >> \"$LUMARD_SIGNAL_FILE\""}]}],"Stop":[{"hooks":[{"type":"command","command":"cat >> \"$LUMARD_SIGNAL_FILE\"; echo >> \"$LUMARD_SIGNAL_FILE\""}]}]}}"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentSignal {
    Permission,
    TurnDone,
}

/// The last thing the agent's hooks reported, from the lines of its signal file.
pub fn parse_signal(text: &str) -> Option<AgentSignal> {
    text.lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line.trim()).ok())
        .filter_map(|event| {
            let name = event.get("hook_event_name").and_then(|v| v.as_str())?;
            let field = |key: &str| {
                event
                    .get(key)
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_lowercase()
            };
            match name {
                "Stop" => Some(AgentSignal::TurnDone),
                "Notification" => {
                    let kind = field("notification_type");
                    let message = field("message");
                    if kind.contains("permission") || message.contains("permission") {
                        Some(AgentSignal::Permission)
                    } else if kind.contains("idle") || message.contains("waiting for your input") {
                        Some(AgentSignal::TurnDone)
                    } else {
                        None
                    }
                }
                _ => None,
            }
        })
        .next_back()
}
