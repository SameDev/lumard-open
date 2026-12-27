use super::*;

fn active(path: &str, isolated_source: Option<&str>) -> RunRecord {
    RunRecord {
        id: "r".into(),
        project_name: "P".into(),
        project_path: path.into(),
        source_path: isolated_source.map(str::to_string),
        branch: isolated_source.map(|_| "lumard/run-x".to_string()),
        ..RunRecord::default()
    }
}

#[test]
fn isolated_runs_share_a_repository_but_never_with_a_plain_one() {
    let plain = [active("/repo", None)];
    assert!(conflicting_run(&plain, "/repo", false).is_some());
    assert!(conflicting_run(&plain, "/repo", true).is_some());
    assert!(conflicting_run(&plain, "/other", false).is_none());

    let isolated = [active("/wt/a", Some("/repo"))];
    assert!(conflicting_run(&isolated, "/repo", true).is_none());
    assert!(conflicting_run(&isolated, "/repo", false).is_some());
}
use crate::agent_runs::GitSnapshot;
use crate::tools::run_git;

fn db() -> Db {
    let conn = Connection::open_in_memory().expect("db");
    conn.execute("CREATE TABLE settings (key TEXT PRIMARY KEY NOT NULL, value_json TEXT NOT NULL, sensitivity TEXT NOT NULL, updated_at TEXT NOT NULL)", []).expect("table");
    Arc::new(Mutex::new(conn))
}

#[test]
fn the_tail_keeps_the_last_lines_and_hides_credentials() {
    let many: String = (0..100).map(|n| format!("linha {n}\n")).collect();
    let tail = clip_tail(&format!(
        "{many}\nOPENAI_API_KEY=sk-abcdefghijklmnopqrstuvwxyz0123456789\n"
    ));
    assert!(tail.contains("linha 99") && !tail.contains("linha 10\n"));
    assert!(!tail.contains("sk-abcdefghijklmnopqrstuvwxyz0123456789"));
    assert_eq!(tail.lines().count(), TAIL_LINES);
}

#[tokio::test]
async fn the_report_puts_git_evidence_next_to_unverified_claims() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = dir.path().to_string_lossy().to_string();
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec!["config", "user.email", "t@t"],
        vec!["config", "user.name", "t"],
    ] {
        run_git(&path, &args).await.expect("git");
    }
    std::fs::write(dir.path().join("antes.txt"), "1").expect("write");
    run_git(&path, &["add", "."]).await.expect("add");
    run_git(&path, &["commit", "-q", "-m", "init"])
        .await
        .expect("commit");
    std::fs::write(dir.path().join("sujo.txt"), "ja estava sujo").expect("write");
    let baseline = agent_runs::snapshot(&path).await;

    let terminals = TerminalManager::default();
    let shell = terminals.create_shell(Some(&path), None).expect("shell");
    let db = db();
    let record = RunRecord {
        id: "relatorio-0001".into(),
        agent: "claude".into(),
        project_id: "p".into(),
        project_name: "Teste".into(),
        project_path: path.clone(),
        terminal_id: shell.id.clone(),
        task: "alterar".into(),
        started_at: now(),
        baseline,
        last_bytes: 0,
        last_change_at: now(),
        stopped_by_user: false,
        ..RunRecord::default()
    };
    agent_runs::upsert(&db.lock().expect("lock"), &record).expect("saved");

    std::fs::write(dir.path().join("novo.txt"), "feito pelo agente").expect("write");
    terminals.write(
        &shell.id,
        "printf '<<LUMARD-RELATORIO>>{\"arquivos\":[\"novo.txt\",\"fantasma.rs\"],\"verificacoes\":[{\"comando\":\"pnpm test\",\"resultado\":\"passou\"}],\"falhas\":[],\"decisoes\":[]}<<FIM-LUMARD-RELATORIO>>\\n'\n",
    );
    for _ in 0..40 {
        if terminals
            .replay(&shell.id)
            .is_some_and(|text| text.matches("FIM-LUMARD-RELATORIO").count() >= 2)
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }

    let report = build_report(&db, &terminals, "relatorio")
        .await
        .expect("report");
    assert_eq!(report["git"]["changedBySession"], json!(["novo.txt"]));
    assert_eq!(report["git"]["preexistingUntouchedCount"], 1);
    assert_eq!(report["agentClaims"]["checks"][0]["command"], "pnpm test");
    assert_eq!(
        report["claimMismatch"]["claimedButNotInGit"],
        json!(["fantasma.rs"])
    );
    let notes = report["notes"].to_string();
    assert!(
        notes.contains("não foi confirmado") && notes.contains("confie no Git"),
        "notes: {notes}"
    );
    assert_eq!(report["run"]["state"], "running");
    terminals.close(&shell.id);
    assert!(build_report(&db, &terminals, "nao-existe").await.is_err());
}

fn ctx(local_control: bool) -> ToolContext {
    ToolContext {
        correlation_id: "t".into(),
        local_control,
        tainted: false,
    }
}

fn delegate(db: Db, terminals: TerminalManager, enabled: bool) -> AgentDelegateTool {
    AgentDelegateTool {
        services: Arc::new(crate::tools::ToolServices {
            db: db.clone(),
            data_dir: std::path::PathBuf::from("/tmp"),
        }),
        db,
        terminals,
        enabled: Arc::new(move || enabled),
        clickup: None,
    }
}

fn error_code(outcome: &ToolOutcome) -> &'static str {
    match outcome {
        ToolOutcome::Err { code, .. } => code,
        ToolOutcome::Ok { .. } => "ok",
    }
}

#[tokio::test]
async fn delegation_refuses_before_opening_anything() {
    let db = db();
    db.lock()
        .expect("lock")
        .execute(
            "CREATE TABLE projects (id TEXT, slug TEXT, name TEXT, path TEXT)",
            [],
        )
        .expect("table");
    let off = delegate(db.clone(), TerminalManager::default(), false);
    let task = json!({ "project": "x", "agent": "claude", "objective": "faz algo" });
    assert_eq!(
        error_code(&off.execute(&ctx(false), task.clone()).await),
        "LOCAL_CONTROL_DISABLED"
    );

    let on = delegate(db.clone(), TerminalManager::default(), true);
    let context = ctx(true);
    let run = |input: Value| {
        let on = &on;
        let context = &context;
        async move { on.execute(context, input).await }
    };
    assert_eq!(
        error_code(&run(json!({ "project": "x", "agent": "bash", "objective": "faz" })).await),
        "INVALID_AGENT"
    );
    if agent_installed("claude") {
        assert_eq!(
            error_code(&run(json!({ "project": "x", "agent": "claude", "objective": "  " })).await),
            "INVALID_TASK"
        );
        assert_eq!(error_code(&run(task).await), "PROJECT_NOT_FOUND");
    }
}

#[tokio::test]
async fn only_one_delegation_runs_at_a_time() {
    if !agent_installed("claude") {
        return;
    }
    let home = std::env::var("HOME").expect("HOME");
    let dir = tempfile::tempdir_in(home).expect("tmp in home");
    let path = dir.path().to_string_lossy().to_string();
    let db = db();
    db.lock()
        .expect("lock")
        .execute(
            "CREATE TABLE projects (id TEXT, slug TEXT, name TEXT, path TEXT)",
            [],
        )
        .expect("table");
    db.lock()
        .expect("lock")
        .execute(
            "INSERT INTO projects VALUES ('p1', 'proj', 'Proj', ?1)",
            [&path],
        )
        .expect("project");

    let terminals = TerminalManager::default();
    let shell = terminals.create_shell(Some(&path), None).expect("shell");
    let busy = RunRecord {
        id: "ocupada-0001".into(),
        agent: "codex".into(),
        project_id: "p1".into(),
        project_name: "Proj".into(),
        project_path: path.clone(),
        terminal_id: shell.id.clone(),
        task: "outra tarefa".into(),
        started_at: now(),
        baseline: GitSnapshot::default(),
        last_bytes: 0,
        last_change_at: now(),
        stopped_by_user: false,
        ..RunRecord::default()
    };
    agent_runs::upsert(&db.lock().expect("lock"), &busy).expect("saved");

    let tool = delegate(db.clone(), terminals.clone(), true);
    let outcome = tool
        .execute(
            &ctx(true),
            json!({ "project": "proj", "agent": "claude", "objective": "nova tarefa" }),
        )
        .await;
    assert_eq!(error_code(&outcome), "DELEGATION_IN_PROGRESS");
    assert_eq!(
        db.lock()
            .map(|conn| agent_runs::load(&conn).len())
            .expect("lock"),
        1,
        "nothing new was recorded"
    );

    let stop = AgentRunStopTool {
        db: db.clone(),
        terminals: terminals.clone(),
        enabled: Arc::new(|| true),
    };
    let stopped = stop.execute(&ctx(true), json!({ "id": "ocupada" })).await;
    assert!(matches!(stopped, ToolOutcome::Ok { .. }));
    let runs = list_runs(&db, &terminals, 5);
    assert_eq!(runs[0]["state"], "interrupted");
}

fn stand_in_agent() {
    static AGENT: std::sync::Once = std::sync::Once::new();
    AGENT.call_once(|| {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("agent dir").keep();
        let script = dir.join("claude");
        std::fs::write(&script, "#!/bin/sh\necho agente-falso\nexec sleep 60\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::env::set_var("LUMARD_AGENT_PATH_FIRST", dir);
        let data = tempfile::tempdir().expect("data dir").keep();
        std::env::set_var("XDG_DATA_HOME", data);
    });
}

#[tokio::test]
async fn isolated_delegations_run_in_parallel_in_their_own_worktrees() {
    stand_in_agent();
    let home = std::env::var("HOME").expect("HOME");
    let dir = tempfile::tempdir_in(home).expect("tmp in home");
    let path = dir.path().to_string_lossy().to_string();
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec![
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "base",
        ],
    ] {
        run_git(&path, &args).await.expect("git");
    }
    let db = db();
    db.lock()
        .expect("lock")
        .execute(
            "CREATE TABLE projects (id TEXT, slug TEXT, name TEXT, path TEXT)",
            [],
        )
        .expect("table");
    db.lock()
        .expect("lock")
        .execute(
            "INSERT INTO projects VALUES ('p1', 'proj', 'Proj', ?1)",
            [&path],
        )
        .expect("project");
    let terminals = TerminalManager::default();
    let tool = delegate(db.clone(), terminals.clone(), true);
    let start = |isolated: bool| {
        let tool = &tool;
        async move {
            tool.execute(
                &ctx(true),
                json!({ "project": "proj", "agent": "claude", "objective": "tarefa", "isolated": isolated }),
            )
            .await
        }
    };

    let mut worktrees = Vec::new();
    for _ in 0..3 {
        match start(true).await {
            ToolOutcome::Ok { data, .. } => {
                assert_eq!(data["isolated"], true);
                worktrees.push(data["worktreePath"].as_str().expect("path").to_string());
            }
            ToolOutcome::Err { code, message, .. } => panic!("{code}: {message}"),
        }
    }
    assert_eq!(
        worktrees
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        3
    );
    assert!(worktrees
        .iter()
        .all(|path| std::path::Path::new(path).join(".git").exists()));
    assert_eq!(error_code(&start(true).await), "TOO_MANY_DELEGATIONS");
    assert_eq!(error_code(&start(false).await), "DELEGATION_IN_PROGRESS");

    std::fs::write(
        std::path::Path::new(&worktrees[0]).join("novo.txt"),
        "no worktree\n",
    )
    .unwrap();
    let runs = db.lock().map(|conn| agent_runs::load(&conn)).unwrap();
    let first = runs
        .iter()
        .find(|run| run.project_path == worktrees[0])
        .unwrap();
    let report = build_report(&db, &terminals, &first.id).await.unwrap();
    assert_eq!(report["git"]["changedBySession"], json!(["novo.txt"]));
    let other = runs
        .iter()
        .find(|run| run.project_path == worktrees[1])
        .unwrap();
    let untouched = build_report(&db, &terminals, &other.id).await.unwrap();
    assert_eq!(untouched["git"]["changedBySession"], json!([]));

    for run in &runs {
        terminals.close(&run.terminal_id);
        agent_review::remove_worktree(
            run.source_path.as_deref().unwrap(),
            &run.project_path,
            run.branch.as_deref().unwrap(),
        )
        .await;
    }
}
