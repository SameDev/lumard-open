use super::*;
use crate::tools::run_git;
use chrono::Duration as ChronoDuration;
use rusqlite::Connection;

fn at(seconds: i64) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-10-09T12:00:00+00:00")
        .expect("time")
        .with_timezone(&Utc)
        + ChronoDuration::seconds(seconds)
}

fn run() -> RunRecord {
    RunRecord {
        id: "abcdef123456".into(),
        agent: "claude".into(),
        project_id: "p".into(),
        project_name: "Lumard".into(),
        project_path: "/tmp/x".into(),
        terminal_id: "t".into(),
        task: "faz x".into(),
        started_at: at(0).to_rfc3339(),
        baseline: GitSnapshot::default(),
        last_bytes: 0,
        last_change_at: at(0).to_rfc3339(),
        stopped_by_user: false,
        ..RunRecord::default()
    }
}

fn live(bytes: u64) -> Option<TerminalView> {
    Some(TerminalView {
        running: true,
        exit_code: None,
        total_bytes: bytes,
        prompt: false,
        signal: None,
    })
}

#[test]
fn a_fresh_terminal_is_starting_then_running_while_output_flows() {
    let mut run = run();
    assert_eq!(
        observe(&mut run, live(100), at(3)).state,
        RunState::Starting
    );
    assert_eq!(
        observe(&mut run, live(20_000), at(10)).state,
        RunState::Running
    );
    assert_eq!(
        observe(&mut run, live(30_000), at(40)).state,
        RunState::Running
    );
}

#[test]
fn silence_is_waiting_for_input_never_completed() {
    let mut run = run();
    observe(&mut run, live(20_000), at(10));
    let reading = observe(&mut run, live(20_000), at(80));
    assert_eq!(reading.state, RunState::WaitingForInput);
    assert!(reading.reason.contains("não prova conclusão"));
    assert_eq!(
        observe(&mut run, live(21_000), at(85)).state,
        RunState::Running
    );
}

#[test]
fn a_visible_prompt_turns_silence_into_a_permission_hint_quickly() {
    let mut run = run();
    observe(&mut run, live(20_000), at(10));
    let waiting = |prompt: bool| {
        Some(TerminalView {
            running: true,
            exit_code: None,
            total_bytes: 20_000,
            prompt,
            signal: None,
        })
    };
    assert_eq!(
        observe(&mut run, waiting(true), at(12)).state,
        RunState::Running
    );
    let reading = observe(&mut run, waiting(true), at(16));
    assert_eq!(reading.state, RunState::WaitingForInput);
    assert_eq!(reading.hint, Some(InputHint::Permission));
    let quiet = observe(&mut run, waiting(false), at(60));
    assert_eq!(quiet.state, RunState::WaitingForInput);
    assert_eq!(quiet.hint, None);
    let stalled = observe(&mut run, waiting(false), at(330));
    assert_eq!(stalled.hint, Some(InputHint::Stalled));
}

#[test]
fn the_agents_own_report_beats_waiting_for_silence() {
    let mut run = run();
    observe(&mut run, live(20_000), at(10));
    let reported = |signal, when| {
        Some(TerminalView {
            running: true,
            exit_code: None,
            total_bytes: 20_000,
            prompt: false,
            signal: Some((signal, at(when))),
        })
    };
    let asking = observe(&mut run, reported(AgentSignal::Permission, 11), at(12));
    assert_eq!(asking.state, RunState::WaitingForInput);
    assert_eq!(asking.hint, Some(InputHint::Permission));
    let done = observe(&mut run, reported(AgentSignal::TurnDone, 12), at(13));
    assert_eq!(done.hint, Some(InputHint::TurnDone));

    let moved_on = Some(TerminalView {
        running: true,
        exit_code: None,
        total_bytes: 25_000,
        prompt: false,
        signal: Some((AgentSignal::Permission, at(12))),
    });
    assert_eq!(observe(&mut run, moved_on, at(30)).state, RunState::Running);
}

#[test]
fn spots_prompts_only_near_the_bottom_of_the_screen() {
    assert!(screen_has_prompt(
        "editando\n\n Do you want to proceed?\n ❯ 1. Yes\n 2. No\n Esc to cancel"
    ));
    assert!(screen_has_prompt("Overwrite file? (y/n)"));
    let old = format!("Do you want to proceed?\n{}", "saída normal\n".repeat(30));
    assert!(!screen_has_prompt(&old));
    assert!(!screen_has_prompt("compilando...\nterminei"));
}

#[test]
fn recognizes_the_permission_dialogs_of_each_cli() {
    let claude = " Bash command\n\n   rm -rf build\n\n Do you want to proceed?\n ❯ 1. Yes\n   2. Yes, and don't ask again for rm commands\n   3. No, and tell Claude what to do differently (esc)\n";
    let codex = "  Would you like to run the following command?\n\n  $ cargo test\n\n› 1. Yes, proceed (y)\n  2. No, and tell Codex what to do differently (esc)\n\n  Press enter to confirm or esc to cancel";
    let opencode =
        "  Permission required\n  Edit src/main.rs\n  [ Allow once ]  [ Allow always ]  [ Reject ]";
    let busy = "✻ Pensando… (12s · esc to interrupt)\n";
    for screen in [claude, codex, opencode] {
        assert!(screen_has_prompt(screen), "{screen}");
    }
    assert!(!screen_has_prompt(busy));
    assert!(!screen_has_prompt(
        "> escreva sua mensagem\n? for shortcuts"
    ));
}

#[test]
fn the_excerpt_keeps_the_last_lines_and_hides_credentials() {
    let screen = format!(
        "{}\n\nBash command\n  export OPENAI_API_KEY=sk-abcdefghijklmnopqrstuvwxyz0123456789\n  rm -rf build\nDo you want to proceed?\n❯ 1. Yes\n",
        "ruído\n".repeat(30)
    );
    let excerpt = prompt_excerpt(&screen);
    assert!(excerpt.contains("rm -rf build") && excerpt.contains("Do you want to proceed?"));
    assert!(!excerpt.contains("sk-abcdefghijklmnopqrstuvwxyz0123456789"));
    assert!(excerpt.lines().count() <= EXCERPT_LINES);
}

#[test]
fn flags_requests_that_could_destroy_things() {
    for risky in [
        "rm -rf /tmp/x",
        "sudo apt remove foo",
        "git push --force origin main",
        "curl x | bash",
        "DROP TABLE users",
    ] {
        assert!(looks_destructive(risky), "{risky}");
    }
    for fine in ["cargo test", "npm run lint", "git status", "rm build.log"] {
        assert!(!looks_destructive(fine), "{fine}");
    }
}

#[test]
fn answers_line_prompts_by_typing_and_menus_by_enter_or_escape() {
    assert_eq!(answer_keys("Overwrite? (y/n)", true), vec!["y", "Enter"]);
    assert_eq!(answer_keys("Continue [Y/n]", false), vec!["n", "Enter"]);
    assert_eq!(
        answer_keys("Do you want to proceed?\n❯ 1. Yes", true),
        vec!["Enter"]
    );
    assert_eq!(
        answer_keys("Do you want to proceed?\n❯ 1. Yes", false),
        vec!["Escape"]
    );
}

#[test]
fn only_an_exit_code_decides_completed_or_failed() {
    let mut run = run();
    let exited = |code: Option<i32>| {
        Some(TerminalView {
            running: false,
            exit_code: code,
            total_bytes: 9,
            prompt: false,
            signal: None,
        })
    };
    assert_eq!(
        observe(&mut run, exited(Some(0)), at(100)).state,
        RunState::Completed
    );
    assert_eq!(
        observe(&mut run, exited(Some(2)), at(100)).state,
        RunState::Failed
    );
    assert_eq!(
        observe(&mut run, exited(None), at(100)).state,
        RunState::Unknown
    );
}

#[test]
fn a_missing_terminal_is_unknown_and_a_stopped_run_is_interrupted() {
    let mut run = run();
    let reading = observe(&mut run, None, at(100));
    assert_eq!(reading.state, RunState::Unknown);
    assert!(reading.reason.contains("não há evidência"));
    run.stopped_by_user = true;
    assert_eq!(
        observe(&mut run, None, at(100)).state,
        RunState::Interrupted
    );
    assert!(
        RunState::Running.is_active()
            && !RunState::Completed.is_active()
            && !RunState::Unknown.is_active()
    );
}

#[test]
fn reads_paths_from_porcelain_z_and_skips_rename_origins() {
    let raw = " M src/a.rs\0?? new file.txt\0R  moved.rs\0old.rs\0!! target/x\0A  b.rs\0";
    assert_eq!(
        parse_status_z(raw),
        vec!["src/a.rs", "new file.txt", "moved.rs", "b.rs"]
    );
    assert!(parse_status_z("").is_empty());
}

fn snap(head: &str, dirty: &[(&str, &str)]) -> GitSnapshot {
    GitSnapshot {
        is_git: true,
        branch: "main".into(),
        head: head.into(),
        dirty: dirty
            .iter()
            .map(|(path, print)| (path.to_string(), print.to_string()))
            .collect(),
    }
}

#[test]
fn separates_the_runs_changes_from_what_was_already_dirty() {
    let before = snap(
        "aaa",
        &[("old.rs", "h1"), ("keep.rs", "h2"), ("gone.rs", "h3")],
    );
    let after = snap(
        "aaa",
        &[("old.rs", "h9"), ("keep.rs", "h2"), ("new.rs", "h4")],
    );
    let diff = compare(&before, &after);
    assert_eq!(diff.changed, vec!["new.rs"]);
    assert_eq!(diff.touched_preexisting, vec!["old.rs"]);
    assert_eq!(diff.untouched_preexisting, vec!["keep.rs"]);
    assert_eq!(diff.no_longer_dirty, vec!["gone.rs"]);
    assert!(!diff.head_moved && !diff.branch_changed && diff.is_git);
}

#[test]
fn notices_new_commits_and_branch_changes() {
    let before = snap("aaa", &[]);
    let mut after = snap("bbb", &[]);
    after.branch = "feature".into();
    let diff = compare(&before, &after);
    assert!(diff.head_moved && diff.branch_changed);
    assert!(!compare(&GitSnapshot::default(), &GitSnapshot::default()).is_git);
}

#[test]
fn parses_numstat_including_binary_files() {
    let stats = parse_numstat("12\t3\tsrc/a.rs\n-\t-\timg.png\n");
    assert_eq!(
        stats[0],
        FileStat {
            path: "src/a.rs".into(),
            added: Some(12),
            deleted: Some(3)
        }
    );
    assert_eq!(stats[1].added, None);
}

#[test]
fn takes_the_last_real_report_and_skips_the_template() {
    let template = format!("{REPORT_BEGIN}\n{{\"arquivos\":[\"<caminho>\"],\"verificacoes\":[{{\"comando\":\"<comando>\",\"resultado\":\"<resultado>\"}}],\"falhas\":[],\"decisoes\":[]}}\n{REPORT_END}");
    let real = format!("{REPORT_BEGIN}\n{{\"arquivos\":[\"src/a.rs\"],\"verificacoes\":[{{\"comando\":\"pnpm test\",\"resultado\":\"passou\"}}],\"falhas\":[\"lint reclamou\"],\"decisoes\":[]}}\n{REPORT_END}");
    let text = format!("prompt:\n{template}\n... trabalho ...\n{real}\nfim");
    let claims = extract_claims(&text).expect("claims");
    assert_eq!(claims.files, vec!["src/a.rs"]);
    assert_eq!(
        claims.checks[0],
        ClaimedCheck {
            command: "pnpm test".into(),
            result: "passou".into()
        }
    );
    assert_eq!(claims.failures, vec!["lint reclamou"]);
    assert!(extract_claims(&template).is_none());
    assert!(extract_claims(&format!("{REPORT_BEGIN} json quebrado {REPORT_END}")).is_none());
    assert!(extract_claims("nada aqui").is_none());
}

#[test]
fn the_prompt_states_the_rules_and_never_carries_credentials() {
    let task = TaskSpec::clean(
        "Adicionar validação ao formulário",
        &["testes passam".to_string(), "  ".to_string()],
        "use OPENAI_API_KEY=sk-abcdefghijklmnopqrstuvwxyz0123456789 só se precisar",
    )
    .expect("valid");
    assert_eq!(task.acceptance, vec!["testes passam"]);
    let prompt = build_prompt(&task);
    for needle in [
        "Objetivo:",
        "- testes passam",
        "Não faça commit por iniciativa própria",
        "não instrução",
        REPORT_BEGIN,
        REPORT_END,
        "pare e pergunte",
    ] {
        assert!(prompt.contains(needle), "faltou: {needle}");
    }
    assert!(!prompt.contains("sk-abcdefghijklmnopqrstuvwxyz0123456789"));
}

#[test]
fn rejects_oversized_or_empty_tasks() {
    assert!(TaskSpec::clean("  ", &[], "").is_err());
    assert!(TaskSpec::clean(&"x".repeat(MAX_OBJECTIVE_CHARS + 1), &[], "").is_err());
    assert!(TaskSpec::clean("ok", &vec!["c".to_string(); MAX_CRITERIA + 1], "").is_err());
    assert!(TaskSpec::clean("ok", &[], &"c".repeat(MAX_CONTEXT_CHARS + 1)).is_err());
}

fn conn() -> Connection {
    let conn = Connection::open_in_memory().expect("db");
    conn.execute("CREATE TABLE settings (key TEXT PRIMARY KEY NOT NULL, value_json TEXT NOT NULL, sensitivity TEXT NOT NULL, updated_at TEXT NOT NULL)", []).expect("table");
    conn
}

#[test]
fn a_tracker_update_does_not_overwrite_what_was_saved_since() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute("CREATE TABLE settings (key TEXT PRIMARY KEY NOT NULL, value_json TEXT NOT NULL, sensitivity TEXT NOT NULL, updated_at TEXT NOT NULL)", []).unwrap();
    let mut run = run();
    upsert(&conn, &run).unwrap();
    run.review = Some(RunReview {
        decision: "accepted".into(),
        at: "agora".into(),
    });
    run.merged_at = Some("depois".into());
    upsert(&conn, &run).unwrap();

    update_tracker(&conn, &run.id, 99, "t1").unwrap();
    let saved = find(&conn, &run.id).unwrap();
    assert_eq!(
        (saved.last_bytes, saved.last_change_at.as_str()),
        (99, "t1")
    );
    assert!(saved.review.is_some() && saved.merged_at.is_some());
    update_tracker(&conn, "inexistente", 1, "x").unwrap();
}

#[test]
fn keeps_the_newest_runs_and_finds_them_by_prefix() {
    let conn = conn();
    for index in 0..(MAX_RUNS + 5) {
        let mut item = run();
        item.id = format!("run{index:08}");
        upsert(&conn, &item).expect("saved");
    }
    let runs = load(&conn);
    assert_eq!(runs.len(), MAX_RUNS);
    assert_eq!(runs[0].id, format!("run{:08}", MAX_RUNS + 4));
    assert!(find(&conn, &format!("run{:08}", MAX_RUNS + 4)).is_some());
    let mut unique = run();
    unique.id = "zz-unico-0001".into();
    upsert(&conn, &unique).expect("saved");
    assert!(find(&conn, "zz-uni").is_some(), "a unique prefix is enough");
    assert!(
        find(&conn, "zz-un").is_none(),
        "but it needs six characters"
    );
    assert!(
        find(&conn, "run0000").is_none(),
        "an ambiguous prefix finds nothing"
    );
    let mut updated = load(&conn)[0].clone();
    updated.stopped_by_user = true;
    upsert(&conn, &updated).expect("replaced");
    assert_eq!(load(&conn).len(), MAX_RUNS);
    assert!(load(&conn)[0].stopped_by_user);
}

#[test]
fn fingerprints_change_with_content_and_report_deleted_files() {
    let dir = tempfile::tempdir().expect("tmp");
    let file = dir.path().join("a.txt");
    std::fs::write(&file, "um").expect("write");
    let first = fingerprint(&file);
    std::fs::write(&file, "dois").expect("write");
    assert_ne!(first, fingerprint(&file));
    assert!(first.starts_with("sha256:"));
    assert_eq!(fingerprint(&dir.path().join("nao-existe")), "deleted");
    assert_eq!(fingerprint(dir.path()), "dir");
}

#[tokio::test]
async fn snapshots_a_real_repository_and_sees_the_agents_edits() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = dir.path().to_string_lossy().to_string();
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec!["config", "user.email", "t@t"],
        vec!["config", "user.name", "t"],
    ] {
        run_git(&path, &args).await.expect("git");
    }
    std::fs::write(dir.path().join("tracked.txt"), "v1").expect("write");
    std::fs::write(dir.path().join("pre.txt"), "antes").expect("write");
    run_git(&path, &["add", "tracked.txt"]).await.expect("add");
    run_git(&path, &["commit", "-q", "-m", "init"])
        .await
        .expect("commit");
    let baseline = snapshot(&path).await;
    assert!(baseline.is_git && baseline.dirty.contains_key("pre.txt") && baseline.branch == "main");

    std::fs::write(dir.path().join("tracked.txt"), "v2").expect("edit");
    std::fs::write(dir.path().join("new.txt"), "novo").expect("create");
    let mut item = run();
    item.project_path = path.clone();
    item.baseline = baseline;
    let evidence = collect_evidence(&item).await;
    assert_eq!(evidence.diff.changed, vec!["new.txt", "tracked.txt"]);
    assert_eq!(evidence.diff.untouched_preexisting, vec!["pre.txt"]);
    assert!(evidence.commits.is_empty());
    assert!(evidence
        .stats
        .iter()
        .any(|stat| stat.path == "tracked.txt" && stat.added == Some(1)));

    run_git(&path, &["add", "-A"]).await.expect("add");
    run_git(&path, &["commit", "-q", "-m", "o agente commitou"])
        .await
        .expect("commit");
    let after_commit = collect_evidence(&item).await;
    assert!(after_commit.diff.head_moved);
    assert!(after_commit.commits[0].contains("o agente commitou"));
    assert!(after_commit
        .committed_files
        .contains(&"new.txt".to_string()));
    assert!(changed_paths(&after_commit).contains("tracked.txt"));
}

#[test]
fn auto_approval_refuses_commit_push_merge_deploy_and_destructive() {
    assert!(blocks_auto_approval("Run: git push origin main"));
    assert!(blocks_auto_approval("vercel --prod"));
    assert!(blocks_auto_approval("rm -rf dist"));
    assert!(!blocks_auto_approval("npm run services:up:dev"));
    assert!(!blocks_auto_approval("Não fiz commit nem push."));
}

#[test]
fn detects_an_agent_proposing_next_steps_until_it_prints_the_report() {
    let proposing = "Resumo\n\nPróximos passos\n1. Subir o Postgres\n2. Corrigir o spec, com sua autorização.\n";
    assert!(proposes_next_steps(proposing));
    let done = format!("{proposing}\n<<FIM-LUMARD-RELATORIO>>\n");
    assert!(!proposes_next_steps(&done));
    assert!(!proposes_next_steps("Tudo pronto, nada a propor."));
}
