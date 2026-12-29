use lumard_language::trf;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::json;

use crate::events::bus::LumardEvent;
use crate::local::project_path::git_targets;
use crate::server::{publish_event, SharedState};
use crate::tools::run_git;

const TICK: Duration = Duration::from_secs(60);

#[derive(Clone, Default)]
struct ProjectGitState {
    head: Option<String>,
    dirty: bool,
}

/// Polls each registered project's git working tree once a minute and
/// publishes `project.file_changed`/`project.commit_created` only on a
/// state transition (clean -> dirty, HEAD moved) — never every tick, so a
/// routine wired to either event (see
/// `server::routes_routines::ALLOWED_EVENT_TRIGGERS`) fires once per actual
/// change instead of once a minute forever. A project whose path isn't a
/// git repo (or vanished) just fails `run_git` and is skipped that tick,
/// same as `tools::git_status` already tolerates.
pub fn start(state: SharedState) {
    tokio::spawn(async move {
        let known: Mutex<HashMap<String, ProjectGitState>> = Mutex::new(HashMap::new());
        loop {
            check_projects(&state, &known).await;
            tokio::time::sleep(TICK).await;
        }
    });
}

async fn check_projects(state: &SharedState, known: &Mutex<HashMap<String, ProjectGitState>>) {
    let projects = match list_projects(state) {
        Ok(projects) => projects,
        Err(error) => {
            tracing::warn!(error = %error, "project_watcher: falha ao listar projetos");
            return;
        }
    };
    let targets: Vec<(String, String, String, String)> = {
        let conn = state.db.lock().expect("db mutex poisoned");
        projects
            .iter()
            .flat_map(|(id, name, path)| {
                git_targets(&conn, id, name, path)
                    .into_iter()
                    .map(|target| (id.clone(), target.id, target.label, target.path))
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    for (project_id, key, label, path) in targets {
        check_project(state, known, &project_id, &key, &label, &path).await;
    }
}

fn list_projects(state: &SharedState) -> rusqlite::Result<Vec<(String, String, String)>> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let mut stmt = conn.prepare("SELECT id, name, path FROM projects")?;
    let rows = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

async fn check_project(
    state: &SharedState,
    known: &Mutex<HashMap<String, ProjectGitState>>,
    project_id: &str,
    key: &str,
    project_name: &str,
    path: &str,
) {
    let Ok(status_output) = run_git(path, &["status", "--porcelain"]).await else {
        return;
    };
    let dirty = !status_output.trim().is_empty();
    let head = run_git(path, &["rev-parse", "HEAD"])
        .await
        .ok()
        .map(|output| output.trim().to_string());

    let previous = known
        .lock()
        .expect("project_watcher mutex poisoned")
        .get(key)
        .cloned();
    let is_first_check = previous.is_none();
    let previous = previous.unwrap_or_default();

    if !is_first_check && !previous.dirty && dirty {
        publish_event(
            state,
            LumardEvent::new(
                "project.file_changed",
                None,
                json!({ "projectId": project_id, "projectName": project_name, "message": trf!("Mudanças não commitadas em {project_name}", "Uncommitted changes in {project_name}") }),
            ),
        );
    }
    if !is_first_check {
        if let (Some(previous_head), Some(current_head)) =
            (previous.head.as_deref(), head.as_deref())
        {
            if previous_head != current_head {
                publish_event(
                    state,
                    LumardEvent::new(
                        "project.commit_created",
                        None,
                        json!({ "projectId": project_id, "projectName": project_name, "commit": current_head, "message": trf!("Novo commit em {project_name}", "New commit in {project_name}") }),
                    ),
                );
            }
        }
    }

    known
        .lock()
        .expect("project_watcher mutex poisoned")
        .insert(key.to_string(), ProjectGitState { head, dirty });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::BrowserClient;
    use crate::config::Config;
    use crate::events::bus::EventBus;
    use crate::local::terminal::TerminalManager;
    use crate::obsidian::ObsidianClient;
    use crate::server::AppState;
    use crate::telegram::TelegramClient;
    use crate::tool_sdk::ToolRegistry;
    use std::collections::HashMap as StdHashMap;
    use std::process::Command;
    use std::sync::{atomic::AtomicBool, Arc};

    fn test_state() -> SharedState {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("lumard.db");
        std::mem::forget(dir);
        let conn = crate::db::open(&db_path).expect("open db");
        let db = Arc::new(Mutex::new(conn));
        let config = Config::test_default();
        Arc::new(AppState {
            token: "test".to_string(),
            db,
            bus: EventBus::new(),
            config: config.clone(),
            tools: ToolRegistry::new(),
            llm: Arc::new(crate::llm::LlmRouter::new(config.clone())),
            generation_flags: Arc::new(Mutex::new(StdHashMap::<String, Arc<AtomicBool>>::new())),
            terminals: TerminalManager::default(),
            obsidian: ObsidianClient::from_config(&config),
            telegram: TelegramClient::from_config(&config),
            browser: BrowserClient::from_config(&config),
            infra: crate::infra::InfraHub::disabled(),
            skills: crate::skills::SkillIndex::empty(),
            session_locked: std::sync::Arc::new(|| false),
        })
    }

    fn git(repo: &std::path::Path, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(args)
            .status()
            .expect("run git");
        assert!(status.success(), "git {args:?} failed");
    }

    fn init_repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        git(dir.path(), &["init", "-q"]);
        git(dir.path(), &["config", "user.email", "test@example.com"]);
        git(dir.path(), &["config", "user.name", "Test"]);
        std::fs::write(dir.path().join("README.md"), "oi").unwrap();
        git(dir.path(), &["add", "."]);
        git(dir.path(), &["commit", "-q", "-m", "initial"]);
        dir
    }

    #[tokio::test]
    async fn first_check_never_publishes() {
        let state = test_state();
        let repo = init_repo();
        std::fs::write(repo.path().join("untracked.txt"), "novo").unwrap();
        let known = Mutex::new(HashMap::new());
        let mut events = state.bus.subscribe();

        check_project(
            &state,
            &known,
            "p1",
            "p1",
            "Projeto",
            &repo.path().to_string_lossy(),
        )
        .await;

        assert!(events.try_recv().is_err());
    }

    #[tokio::test]
    async fn publishes_file_changed_on_a_clean_to_dirty_transition() {
        let state = test_state();
        let repo = init_repo();
        let known = Mutex::new(HashMap::new());
        let path = repo.path().to_string_lossy().to_string();

        check_project(&state, &known, "p1", "p1", "Projeto", &path).await;
        let mut events = state.bus.subscribe();
        std::fs::write(repo.path().join("untracked.txt"), "novo").unwrap();
        check_project(&state, &known, "p1", "p1", "Projeto", &path).await;

        let event = events.try_recv().expect("expected an event");
        assert_eq!(event.kind, "project.file_changed");
        assert_eq!(event.payload["projectId"], "p1");
    }

    #[tokio::test]
    async fn publishes_commit_created_when_head_moves() {
        let state = test_state();
        let repo = init_repo();
        let known = Mutex::new(HashMap::new());
        let path = repo.path().to_string_lossy().to_string();

        check_project(&state, &known, "p1", "p1", "Projeto", &path).await;
        let mut events = state.bus.subscribe();
        std::fs::write(repo.path().join("README.md"), "mudou").unwrap();
        git(repo.path(), &["commit", "-q", "-am", "segundo commit"]);
        check_project(&state, &known, "p1", "p1", "Projeto", &path).await;

        let event = events.try_recv().expect("expected an event");
        assert_eq!(event.kind, "project.commit_created");
        assert_eq!(event.payload["projectId"], "p1");
    }

    #[tokio::test]
    async fn skips_a_path_that_is_not_a_git_repo_without_panicking() {
        let state = test_state();
        let dir = tempfile::tempdir().unwrap();
        let known = Mutex::new(HashMap::new());

        check_project(
            &state,
            &known,
            "p1",
            "p1",
            "Projeto",
            &dir.path().to_string_lossy(),
        )
        .await;

        assert!(known.lock().unwrap().get("p1").is_none());
    }
}
