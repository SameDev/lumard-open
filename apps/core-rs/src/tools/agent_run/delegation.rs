use lumard_language::{tr, trf};
use serde_json::{json, Value};
use std::path::Path;

use super::view::*;
use super::*;

/// Opens a delegated run. The tool and the `POST /v1/agent-runs` route both
/// come through here, so they validate and record exactly the same things.
pub async fn start_delegation(
    db: &Db,
    terminals: &TerminalManager,
    data_dir: &Path,
    input: Value,
) -> ToolOutcome {
    let text = |key: &str| {
        input
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let agent = text("agent");
    if !AGENTS.contains(&agent.as_str()) {
        return failure(
            "INVALID_AGENT",
            tr(
                "O agente deve ser claude, codex, opencode ou agy.",
                "The agent must be claude, codex, opencode or agy.",
            ),
        );
    }
    if !agent_installed(&agent) {
        let installed: Vec<&str> = AGENTS
            .iter()
            .copied()
            .filter(|kind| agent_installed(kind))
            .collect();
        return failure(
            "AGENT_NOT_INSTALLED",
            trf!(
                "A CLI {agent} não está instalada. Disponíveis agora: {}.",
                "The CLI {agent} is not installed. Available now: {}.",
                if installed.is_empty() {
                    tr("nenhuma", "none").to_string()
                } else {
                    installed.join(", ")
                }
            ),
        );
    }
    let acceptance: Vec<String> = input
        .get("acceptance")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let autonomy = match input
        .get("autonomy")
        .and_then(Value::as_str)
        .unwrap_or("manual")
    {
        "manual" => None,
        "auto" if matches!(agent.as_str(), "claude" | "codex" | "agy") => Some("auto".to_string()),
        "auto" => {
            return failure(
                "AUTONOMY_UNSUPPORTED",
                tr(
                    "O modo auto está disponível para Claude Code, Codex e Antigravity.",
                    "Auto mode is available for Claude Code, Codex and Antigravity.",
                ),
            )
        }
        _ => {
            return failure(
                "INVALID_AUTONOMY",
                tr(
                    "autonomy deve ser manual ou auto.",
                    "autonomy must be manual or auto.",
                ),
            )
        }
    };
    let autonomous = autonomy.is_some();
    let task = match TaskSpec::clean(&text("objective"), &acceptance, &text("context")) {
        Ok(task) => task,
        Err(message) => return failure("INVALID_TASK", message),
    };
    let run_id = new_id();
    let scratchpad = text("project").trim().is_empty();
    let (project_id, project_name, root_path) = if scratchpad {
        match crate::local::scratchpad::task_directory(data_dir, &run_id).await {
            Ok(path) => (
                String::new(),
                "Scratchpad".to_string(),
                path.to_string_lossy().into_owned(),
            ),
            Err(error) => {
                return failure(
                    "SCRATCHPAD_UNAVAILABLE",
                    trf!(
                        "Não consegui preparar o scratchpad: {error}",
                        "Could not prepare the scratchpad: {error}"
                    ),
                )
            }
        }
    } else {
        let Some((id, name, raw_path)) = project_row(db, text("project").trim()) else {
            return failure("PROJECT_NOT_FOUND", tr("Projeto cadastrado não encontrado. Se houver ambiguidade, pergunte ao usuário qual é.", "Registered project not found. If it is ambiguous, ask the user which one it is."));
        };
        let Ok(path) = validate_project_path(&raw_path) else {
            return failure("PROJECT_PATH_MISSING", trf!("O caminho cadastrado de {name} ({raw_path}) não existe mais. Use project.locate e, com o aval do usuário, project.update_path.", "The registered path of {name} ({raw_path}) no longer exists. Use project.locate and, with the user's consent, project.update_path."));
        };
        (id, name, path)
    };
    let repo_ref = text("repo");
    if scratchpad && !repo_ref.trim().is_empty() {
        return failure(
            "REPO_NEEDS_PROJECT",
            tr(
                "Um repositório cadastrado exige projeto.",
                "A registered repository requires a project.",
            ),
        );
    }
    let (path, repo_name) = if repo_ref.trim().is_empty() {
        (root_path, None)
    } else {
        let found = db
            .lock()
            .ok()
            .and_then(|conn| find_project_repo(&conn, &project_id, repo_ref.trim()));
        match found {
            Some((name, repo_path)) => (repo_path, Some(name)),
            None => {
                return failure(
                    "REPO_NOT_FOUND",
                    trf!(
                        "{project_name} não tem um repositório \"{}\" cadastrado.",
                        "{project_name} has no registered repository \"{}\".",
                        repo_ref.trim()
                    ),
                )
            }
        }
    };
    let isolated = !scratchpad
        && input
            .get("isolated")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    let conflict_paths: Vec<String> = input
        .get("conflictPaths")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let conflict_resolution = !conflict_paths.is_empty();
    if conflict_resolution && !isolated {
        return failure(
            "CONFLICT_RESOLUTION_NEEDS_ISOLATION",
            tr(
                "A resolução isolada precisa de um worktree próprio.",
                "The isolated resolution needs its own worktree.",
            ),
        );
    }
    let active = active_runs(db, terminals);
    if let Some(busy) = conflicting_run(&active, &path, isolated) {
        return failure(
                "DELEGATION_IN_PROGRESS",
                trf!("Já há uma delegação em andamento neste repositório ({} em {}). Leia o relatório com agent.run_report, encerre com agent.run_stop, ou delegue com isolated=true para trabalhar num worktree próprio.", "There is already a delegation in progress in this repository ({} in {}). Read the report with agent.run_report, close it with agent.run_stop, or delegate with isolated=true to work in its own worktree.",
                    short(&busy.id),
                    busy.project_name
                ),
            );
    }
    if active.len() >= MAX_PARALLEL_RUNS {
        return failure(
                "TOO_MANY_DELEGATIONS",
                trf!("Já há {MAX_PARALLEL_RUNS} delegações em andamento; termine ou encerre alguma antes.", "There are already {MAX_PARALLEL_RUNS} delegations in progress; finish or close one first."),
            );
    }
    let prompt = if autonomous {
        agent_runs::build_auto_prompt(&task)
    } else {
        agent_runs::build_prompt(&task)
    };
    let source_baseline = agent_runs::snapshot(&path).await;
    let mut warnings: Vec<String> = Vec::new();
    let (working_path, worktree) = if isolated {
        if !source_baseline.is_git {
            return failure(
                    "ISOLATION_NEEDS_GIT",
                    tr("Para isolar a delegação o diretório precisa ser um repositório Git. Se o projeto tem vários repos, passe o parâmetro repo.", "To isolate the delegation the directory must be a Git repository. If the project has several repos, pass the repo parameter."),
                );
        }
        match agent_review::create_worktree(&path, &run_id).await {
            Ok(created) => {
                if conflict_resolution {
                    let source_status = match crate::git_workspace::status(&path).await {
                        Ok(status) => status,
                        Err(message) => return failure("CONFLICT_STATUS_FAILED", message),
                    };
                    let conflict_files: Vec<String> = source_status
                        .files
                        .iter()
                        .filter(|file| file.conflicted)
                        .map(|file| file.path.clone())
                        .collect();
                    if conflict_paths
                        .iter()
                        .any(|candidate| !conflict_files.contains(candidate))
                    {
                        agent_review::remove_worktree(&path, &created.path, &created.branch).await;
                        return failure(
                            "CONFLICTS_CHANGED",
                            tr(
                                "A lista de conflitos mudou; atualize o Git antes de delegar.",
                                "The list of conflicts changed; refresh Git before delegating.",
                            ),
                        );
                    }
                    for relative in &conflict_paths {
                        if !crate::git_workspace::safe_conflict_path(relative) {
                            agent_review::remove_worktree(&path, &created.path, &created.branch)
                                .await;
                            return failure(
                                "CONFLICT_PATH_INVALID",
                                tr(
                                    "Um caminho em conflito não pode ser copiado para o worktree.",
                                    "A conflicted path cannot be copied to the worktree.",
                                ),
                            );
                        }
                        let from = Path::new(&path).join(relative);
                        let to = Path::new(&created.path).join(relative);
                        let Ok(canonical_from) = std::fs::canonicalize(&from) else {
                            agent_review::remove_worktree(&path, &created.path, &created.branch)
                                .await;
                            return failure(
                                "CONFLICT_FILE_UNAVAILABLE",
                                tr(
                                    "Não consegui ler um arquivo em conflito.",
                                    "Could not read a conflicted file.",
                                ),
                            );
                        };
                        let source_root = std::fs::canonicalize(&path).ok();
                        if !source_root
                            .as_ref()
                            .is_some_and(|root| canonical_from.starts_with(root))
                        {
                            agent_review::remove_worktree(&path, &created.path, &created.branch)
                                .await;
                            return failure(
                                "CONFLICT_PATH_INVALID",
                                tr(
                                    "O arquivo em conflito sai da raiz do repositório.",
                                    "The conflicted file leaves the repository root.",
                                ),
                            );
                        }
                        let Ok(content) = std::fs::read(&canonical_from) else {
                            agent_review::remove_worktree(&path, &created.path, &created.branch)
                                .await;
                            return failure(
                                "CONFLICT_FILE_UNAVAILABLE",
                                tr(
                                    "Não consegui ler um arquivo em conflito.",
                                    "Could not read a conflicted file.",
                                ),
                            );
                        };
                        if content.len() > 20_000_000 {
                            agent_review::remove_worktree(&path, &created.path, &created.branch)
                                .await;
                            return failure(
                                "CONFLICT_FILE_TOO_LARGE",
                                tr(
                                    "Arquivos em conflito acima de 20 MB não podem ser copiados.",
                                    "Conflicted files over 20 MB cannot be copied.",
                                ),
                            );
                        }
                        if let Some(parent) = to.parent() {
                            if let Err(error) = std::fs::create_dir_all(parent) {
                                agent_review::remove_worktree(
                                    &path,
                                    &created.path,
                                    &created.branch,
                                )
                                .await;
                                return failure("CONFLICT_COPY_FAILED", error.to_string());
                            }
                        }
                        let worktree_root = std::fs::canonicalize(&created.path).ok();
                        let parent = to
                            .parent()
                            .and_then(|parent| std::fs::canonicalize(parent).ok());
                        let safe_parent = worktree_root
                            .as_ref()
                            .zip(parent.as_ref())
                            .is_some_and(|(root, parent)| parent.starts_with(root));
                        let is_symlink = std::fs::symlink_metadata(&to)
                            .is_ok_and(|metadata| metadata.file_type().is_symlink());
                        if !safe_parent || is_symlink {
                            agent_review::remove_worktree(&path, &created.path, &created.branch)
                                .await;
                            return failure(
                                "CONFLICT_PATH_INVALID",
                                tr("O destino do arquivo em conflito não é seguro dentro do worktree.", "The destination of the conflicted file is not safe inside the worktree."),
                            );
                        }
                        if let Err(error) = std::fs::write(&to, content) {
                            agent_review::remove_worktree(&path, &created.path, &created.branch)
                                .await;
                            return failure("CONFLICT_COPY_FAILED", error.to_string());
                        }
                    }
                }
                if !source_baseline.dirty.is_empty() {
                    warnings.push(trf!("{} arquivo(s) ainda não commitados na árvore do usuário não existem no worktree do agente.", "{} uncommitted file(s) in the user's tree do not exist in the agent's worktree.",
                            source_baseline.dirty.len()
                        ));
                }
                let link = input
                    .get("linkDependencies")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                if link && agent_review::link_dependencies(&path, &created.path) {
                    warnings.push(tr("node_modules do repositório ligado ao worktree: o que o agente instalar lá cai no repositório.", "the repository's node_modules is linked to the worktree: whatever the agent installs there lands in the repository.").to_string());
                } else {
                    warnings.push(tr("O worktree não tem node_modules nem arquivos ignorados pelo Git; o agente precisa instalar o que precisar (ou delegue com linkDependencies).", "The worktree has no node_modules nor files ignored by Git; the agent has to install what it needs (or delegate with linkDependencies).").to_string());
                }
                (created.path.clone(), Some(created))
            }
            Err(message) => {
                return failure(
                    "WORKTREE_FAILED",
                    trf!(
                        "Não consegui criar o worktree: {}",
                        "Could not create the worktree: {}",
                        message.trim()
                    ),
                )
            }
        }
    } else {
        (path.clone(), None)
    };
    if autonomous && !isolated && !source_baseline.dirty.is_empty() {
        warnings.push(trf!("Modo auto no repositório atual: a árvore já tem {} arquivo(s) alterado(s); o review separa os preexistentes dos arquivos desta sessão.", "Auto mode in the current repository: the tree already has {} changed file(s); the review separates the pre-existing ones from the files of this session.",
            source_baseline.dirty.len()
        ));
    }
    let baseline = if worktree.is_some() {
        agent_runs::snapshot(&working_path).await
    } else {
        source_baseline
    };
    let terminal = match terminals.create_agent_run(
        &agent,
        &working_path,
        project_id.clone(),
        autonomous,
        Some(&prompt),
        &run_id,
    ) {
        Ok(terminal) => terminal,
        Err(reason) => {
            if let Some(created) = &worktree {
                agent_review::remove_worktree(&path, &created.path, &created.branch).await;
            }
            return failure(
                "AGENT_LAUNCH_FAILED",
                match reason.as_str() {
                    "TERMINAL_LIMIT_REACHED" => tr(
                        "Há terminais demais abertos; feche algum antes de delegar.",
                        "Too many terminals open; close one before delegating.",
                    )
                    .to_string(),
                    other => trf!(
                        "Não foi possível iniciar a CLI ({other}).",
                        "Could not start the CLI ({other})."
                    ),
                },
            );
        }
    };
    let started_at = now();
    let record = RunRecord {
        id: run_id,
        agent: agent.clone(),
        project_id,
        project_name: project_name.clone(),
        project_path: working_path.clone(),
        terminal_id: terminal.id.clone(),
        task: redact_sensitive_text(&task.objective)
            .chars()
            .take(300)
            .collect(),
        task_spec: task.redacted(),
        started_at: started_at.clone(),
        baseline: baseline.clone(),
        last_bytes: 0,
        last_change_at: started_at,
        stopped_by_user: false,
        source_path: worktree.is_some().then(|| path.clone()),
        branch: worktree.as_ref().map(|created| created.branch.clone()),
        review: None,
        merged_at: None,
        auto_checks: input
            .get("autoChecks")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        checks: Vec::new(),
        auto_continue: input
            .get("autoContinue")
            .and_then(Value::as_u64)
            .map_or(0, |rounds| rounds.min(5) as u8),
        continues_used: 0,
        autonomy: autonomy.clone(),
        commit_approval_session: false,
        conflict_source_path: conflict_resolution.then(|| path.clone()),
        conflict_paths,
        conflicts_applied: false,
        limit_reached: false,
        handoff_from: None,
        handoff_to: None,
    };
    if let Ok(conn) = db.lock() {
        if let Err(message) = agent_runs::upsert(&conn, &record) {
            return failure(
                "RUN_NOT_SAVED",
                trf!(
                    "O agente abriu, mas não consegui registrar a sessão: {message}",
                    "The agent opened, but I could not record the session: {message}"
                ),
            );
        }
    }
    if agent == "agy" {
        warnings.push(tr("O Antigravity abre sem pedir confirmação de permissões (--dangerously-skip-permissions). No modo auto, comandos destrutivos podem executar sem prompt; revise o diff e os commits antes de aceitar.", "Antigravity opens without asking for permission confirmations (--dangerously-skip-permissions). In auto mode, destructive commands may run without a prompt; review the diff and the commits before accepting.").to_string());
    }
    if !baseline.is_git {
        warnings.push(tr("O diretório não é um repositório Git: o relatório não conseguirá comparar alterações. Se o projeto tem vários repos, delegue passando o parâmetro repo.", "The directory is not a Git repository: the report will not be able to compare changes. If the project has several repos, delegate passing the repo parameter.").to_string());
    }
    ToolOutcome::ok(
        json!({
            "runId": short(&record.id),
            "fullId": record.id,
            "terminalId": terminal.id,
            "agent": agent,
            "project": project_name,
            "repo": repo_name,
            "state": "starting",
            "branch": baseline.branch,
            "isolated": record.is_isolated(),
            "autonomy": record.autonomy,
            "worktreePath": record.is_isolated().then(|| record.project_path.clone()),
            "dirtyFilesBefore": baseline.dirty.len(),
            "warnings": warnings,
        }),
        trf!(
            "{} iniciado em {} (sessão {})",
            "{} started in {} (session {})",
            terminal.title,
            project_name,
            short(&record.id)
        ),
    )
}
