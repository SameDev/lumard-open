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
            "O agente deve ser claude, codex, opencode ou agy.",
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
            format!(
                "A CLI {agent} não está instalada. Disponíveis agora: {}.",
                if installed.is_empty() {
                    "nenhuma".to_string()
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
                "O modo auto está disponível para Claude Code, Codex e Antigravity.",
            )
        }
        _ => return failure("INVALID_AUTONOMY", "autonomy deve ser manual ou auto."),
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
                    format!("Não consegui preparar o scratchpad: {error}"),
                )
            }
        }
    } else {
        let Some((id, name, raw_path)) = project_row(db, text("project").trim()) else {
            return failure("PROJECT_NOT_FOUND", "Projeto cadastrado não encontrado. Se houver ambiguidade, pergunte ao usuário qual é.");
        };
        let Ok(path) = validate_project_path(&raw_path) else {
            return failure("PROJECT_PATH_MISSING", format!("O caminho cadastrado de {name} ({raw_path}) não existe mais. Use project.locate e, com o aval do usuário, project.update_path."));
        };
        (id, name, path)
    };
    let repo_ref = text("repo");
    if scratchpad && !repo_ref.trim().is_empty() {
        return failure(
            "REPO_NEEDS_PROJECT",
            "Um repositório cadastrado exige projeto.",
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
                    format!(
                        "{project_name} não tem um repositório \"{}\" cadastrado.",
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
            "A resolução isolada precisa de um worktree próprio.",
        );
    }
    let active = active_runs(db, terminals);
    if let Some(busy) = conflicting_run(&active, &path, isolated) {
        return failure(
                "DELEGATION_IN_PROGRESS",
                format!(
                    "Já há uma delegação em andamento neste repositório ({} em {}). Leia o relatório com agent.run_report, encerre com agent.run_stop, ou delegue com isolated=true para trabalhar num worktree próprio.",
                    short(&busy.id),
                    busy.project_name
                ),
            );
    }
    if active.len() >= MAX_PARALLEL_RUNS {
        return failure(
                "TOO_MANY_DELEGATIONS",
                format!("Já há {MAX_PARALLEL_RUNS} delegações em andamento; termine ou encerre alguma antes."),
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
                    "Para isolar a delegação o diretório precisa ser um repositório Git. Se o projeto tem vários repos, passe o parâmetro repo.",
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
                            "A lista de conflitos mudou; atualize o Git antes de delegar.",
                        );
                    }
                    for relative in &conflict_paths {
                        if !crate::git_workspace::safe_conflict_path(relative) {
                            agent_review::remove_worktree(&path, &created.path, &created.branch)
                                .await;
                            return failure(
                                "CONFLICT_PATH_INVALID",
                                "Um caminho em conflito não pode ser copiado para o worktree.",
                            );
                        }
                        let from = Path::new(&path).join(relative);
                        let to = Path::new(&created.path).join(relative);
                        let Ok(canonical_from) = std::fs::canonicalize(&from) else {
                            agent_review::remove_worktree(&path, &created.path, &created.branch)
                                .await;
                            return failure(
                                "CONFLICT_FILE_UNAVAILABLE",
                                "Não consegui ler um arquivo em conflito.",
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
                                "O arquivo em conflito sai da raiz do repositório.",
                            );
                        }
                        let Ok(content) = std::fs::read(&canonical_from) else {
                            agent_review::remove_worktree(&path, &created.path, &created.branch)
                                .await;
                            return failure(
                                "CONFLICT_FILE_UNAVAILABLE",
                                "Não consegui ler um arquivo em conflito.",
                            );
                        };
                        if content.len() > 20_000_000 {
                            agent_review::remove_worktree(&path, &created.path, &created.branch)
                                .await;
                            return failure(
                                "CONFLICT_FILE_TOO_LARGE",
                                "Arquivos em conflito acima de 20 MB não podem ser copiados.",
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
                                "O destino do arquivo em conflito não é seguro dentro do worktree.",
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
                    warnings.push(format!(
                            "{} arquivo(s) ainda não commitados na árvore do usuário não existem no worktree do agente.",
                            source_baseline.dirty.len()
                        ));
                }
                let link = input
                    .get("linkDependencies")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                if link && agent_review::link_dependencies(&path, &created.path) {
                    warnings.push("node_modules do repositório ligado ao worktree: o que o agente instalar lá cai no repositório.".to_string());
                } else {
                    warnings.push("O worktree não tem node_modules nem arquivos ignorados pelo Git; o agente precisa instalar o que precisar (ou delegue com linkDependencies).".to_string());
                }
                (created.path.clone(), Some(created))
            }
            Err(message) => {
                return failure(
                    "WORKTREE_FAILED",
                    format!("Não consegui criar o worktree: {}", message.trim()),
                )
            }
        }
    } else {
        (path.clone(), None)
    };
    if autonomous && !isolated && !source_baseline.dirty.is_empty() {
        warnings.push(format!(
            "Modo auto no repositório atual: a árvore já tem {} arquivo(s) alterado(s); o review separa os preexistentes dos arquivos desta sessão.",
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
                    "TERMINAL_LIMIT_REACHED" => {
                        "Há terminais demais abertos; feche algum antes de delegar.".to_string()
                    }
                    other => format!("Não foi possível iniciar a CLI ({other})."),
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
                format!("O agente abriu, mas não consegui registrar a sessão: {message}"),
            );
        }
    }
    if agent == "agy" {
        warnings.push("O Antigravity abre sem pedir confirmação de permissões (--dangerously-skip-permissions). No modo auto, comandos destrutivos podem executar sem prompt; revise o diff e os commits antes de aceitar.".to_string());
    }
    if !baseline.is_git {
        warnings.push("O diretório não é um repositório Git: o relatório não conseguirá comparar alterações. Se o projeto tem vários repos, delegue passando o parâmetro repo.".to_string());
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
        format!(
            "{} iniciado em {} (sessão {})",
            terminal.title,
            project_name,
            short(&record.id)
        ),
    )
}
