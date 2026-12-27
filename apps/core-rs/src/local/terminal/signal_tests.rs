use super::*;

#[test]
fn reads_the_agents_last_report_from_its_hook_lines() {
    let permission = r#"{"hook_event_name":"Notification","notification_type":"permission_prompt","message":"Claude needs your permission to use Bash"}"#;
    let idle = r#"{"hook_event_name":"Notification","message":"Claude is waiting for your input"}"#;
    let stop = r#"{"hook_event_name":"Stop"}"#;
    assert_eq!(parse_signal(permission), Some(AgentSignal::Permission));
    assert_eq!(
        parse_signal(&format!("{permission}\n{stop}\n")),
        Some(AgentSignal::TurnDone)
    );
    assert_eq!(
        parse_signal(&format!("{stop}\n{permission}\n\n")),
        Some(AgentSignal::Permission)
    );
    assert_eq!(parse_signal(idle), Some(AgentSignal::TurnDone));
    assert_eq!(parse_signal("lixo\n{\"x\":1}\n"), None);
    assert_eq!(parse_signal(""), None);
}

#[test]
fn the_hook_settings_are_valid_json_that_append_to_the_signal_file() {
    let settings: serde_json::Value = serde_json::from_str(CLAUDE_HOOKS).expect("json");
    for event in ["Notification", "Stop"] {
        let command = settings["hooks"][event][0]["hooks"][0]["command"]
            .as_str()
            .expect("command");
        assert!(command.contains("LUMARD_SIGNAL_FILE"));
    }
}

#[test]
fn a_claude_terminal_gets_its_signal_file_and_the_hook_settings() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("fake");
    std::fs::write(
        &script,
        "#!/bin/sh\necho \"$@\" | grep -q hooks && echo '{\"hook_event_name\":\"Stop\"}' >> \"$LUMARD_SIGNAL_FILE\"; sleep 5\n",
    )
    .unwrap();
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let manager = TerminalManager::with_tmux_socket("unused");
    let started = manager
        .create(
            "claude",
            dir.path(),
            None,
            script.to_str().unwrap(),
            &["--settings", CLAUDE_HOOKS],
            None,
            false,
            None,
        )
        .expect("terminal");
    assert!(
        manager.agent_signal(&started.id).is_none(),
        "plain terminals do not get a signal file"
    );
    manager.close(&started.id);
}
