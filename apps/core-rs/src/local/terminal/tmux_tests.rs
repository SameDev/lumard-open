use std::process::Command;

use super::*;

fn tmux_available() -> bool {
    Command::new("tmux").arg("-V").output().is_ok()
}

fn wait_for(mut done: impl FnMut() -> bool) -> bool {
    for _ in 0..60 {
        if done() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
}

#[test]
fn agent_terminal_survives_a_new_manager_and_reports_its_exit_code() {
    if !tmux_available() {
        return;
    }
    let socket = format!("lumard-test-{}", Uuid::new_v4());
    let first = TerminalManager::with_tmux_socket(&socket);
    let started = first
        .create(
            "claude",
            Path::new("/tmp"),
            Some("project".to_string()),
            "sh",
            &["-c", "read line; echo got:$line; exit 7"],
            Some("Claude Code"),
            true,
            None,
        )
        .expect("persistent terminal");
    drop(first);

    let second = TerminalManager::with_tmux_socket(&socket);
    assert_eq!(second.recover(), 1);
    let recovered = second.descriptor(&started.id).expect("recovered");
    assert_eq!(recovered.kind, "claude");
    assert_eq!(recovered.title, "Claude Code");
    assert_eq!(recovered.project_id.as_deref(), Some("project"));
    assert!(recovered.running);

    assert!(second.write(&started.id, "hello\n"));
    assert!(wait_for(|| second
        .descriptor(&started.id)
        .is_some_and(|d| !d.running)));
    assert_eq!(second.descriptor(&started.id).unwrap().exit_code, Some(7));
    assert!(second.replay(&started.id).unwrap().contains("got:hello"));

    second.close(&started.id);
    let _ = tmux_command(&socket).arg("kill-server").status();
}

#[test]
fn a_run_that_ended_while_the_core_was_down_is_remembered_with_its_exit_code() {
    if !tmux_available() {
        return;
    }
    let socket = format!("lumard-test-{}", Uuid::new_v4());
    let first = TerminalManager::with_tmux_socket(&socket);
    let started = first
        .create(
            "codex",
            Path::new("/tmp"),
            None,
            "sh",
            &["-c", "sleep 1; exit 3"],
            None,
            true,
            None,
        )
        .expect("persistent terminal");
    drop(first);
    assert!(wait_for(
        || !TmuxSession::existing(&socket, &started.id).alive()
    ));

    let second = TerminalManager::with_tmux_socket(&socket);
    assert_eq!(second.recover(), 0);
    let remembered = second.descriptor(&started.id).expect("remembered");
    assert!(!remembered.running);
    assert_eq!(remembered.exit_code, Some(3));
    assert_eq!(second.activity(&started.id), Some((false, 0)));
    assert!(second.agent_terminals().iter().any(|v| v.id == started.id));

    assert!(second.close(&started.id));
    assert!(second.descriptor(&started.id).is_none());
    let _ = tmux_command(&socket).arg("kill-server").status();
}

#[test]
fn recovery_brings_back_scrolled_off_history_and_reads_the_screen() {
    if !tmux_available() {
        return;
    }
    let socket = format!("lumard-test-{}", Uuid::new_v4());
    let first = TerminalManager::with_tmux_socket(&socket);
    let started = first
        .create(
            "claude",
            Path::new("/tmp"),
            None,
            "sh",
            &[
                "-c",
                "seq 1 120 | sed 's/^/linha /'; echo fim-da-tela; sleep 30",
            ],
            None,
            true,
            None,
        )
        .expect("persistent terminal");
    assert!(wait_for(|| first
        .screen_text(&started.id)
        .is_some_and(|screen| screen.contains("fim-da-tela"))));
    drop(first);

    let second = TerminalManager::with_tmux_socket(&socket);
    assert_eq!(second.recover(), 1);
    let replay = second.replay(&started.id).unwrap();
    assert!(replay.contains("linha 10\r\n"));
    assert!(second
        .screen_text(&started.id)
        .unwrap()
        .contains("fim-da-tela"));

    second.close(&started.id);
    let _ = tmux_command(&socket).arg("kill-server").status();
}

#[test]
fn a_persistent_claude_terminal_hands_its_hooks_a_signal_file() {
    if !tmux_available() {
        return;
    }
    let socket = format!("lumard-test-{}", Uuid::new_v4());
    let manager = TerminalManager::with_tmux_socket(&socket);
    let started = manager
        .create(
            "claude",
            Path::new("/tmp"),
            None,
            "sh",
            &[
                "-c",
                "echo '{\"hook_event_name\":\"Notification\",\"notification_type\":\"permission_prompt\"}' >> \"$LUMARD_SIGNAL_FILE\"; sleep 30",
            ],
            None,
            true,
            None,
        )
        .expect("persistent terminal");
    assert!(wait_for(|| manager.agent_signal(&started.id).is_some()));
    assert_eq!(
        manager.agent_signal(&started.id).map(|(signal, _)| signal),
        Some(AgentSignal::Permission)
    );
    manager.close(&started.id);
    assert!(
        manager.agent_signal(&started.id).is_none(),
        "closing forgets the signal"
    );
    let _ = tmux_command(&socket).arg("kill-server").status();
}

#[test]
fn paste_and_keys_reach_a_tmux_backed_agent() {
    if !tmux_available() {
        return;
    }
    let socket = format!("lumard-test-{}", Uuid::new_v4());
    let manager = TerminalManager::with_tmux_socket(&socket);
    let started = manager
        .create(
            "claude",
            Path::new("/tmp"),
            None,
            "sh",
            &["-c", "read a; echo got:$a; read b; echo then:$b; sleep 30"],
            None,
            true,
            None,
        )
        .expect("persistent terminal");
    assert!(manager.paste(&started.id, "texto com 'aspas' e $vars"));
    assert!(manager.press(&started.id, &["Enter"]));
    assert!(wait_for(|| manager.screen_text(&started.id).is_some_and(
        |screen| screen.contains("got:texto com 'aspas' e $vars")
    )));
    assert!(manager.press(&started.id, &["y", "Enter"]));
    assert!(wait_for(|| manager
        .screen_text(&started.id)
        .is_some_and(|screen| screen.contains("then:y"))));
    manager.close(&started.id);
    let _ = tmux_command(&socket).arg("kill-server").status();
}

#[test]
fn close_ends_the_tmux_session() {
    if !tmux_available() {
        return;
    }
    let socket = format!("lumard-test-{}", Uuid::new_v4());
    let manager = TerminalManager::with_tmux_socket(&socket);
    let started = manager
        .create(
            "claude",
            Path::new("/tmp"),
            None,
            "sleep",
            &["60"],
            None,
            true,
            None,
        )
        .expect("persistent terminal");
    assert!(TmuxSession::existing(&socket, &started.id).alive());
    manager.close(&started.id);
    assert!(wait_for(
        || !TmuxSession::existing(&socket, &started.id).alive()
    ));
    let _ = tmux_command(&socket).arg("kill-server").status();
}
