use async_trait::async_trait;
use lumard_language::{tr, trf};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::Path;

use crate::local::project_path::validate_project_path;
use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};

use super::{get_project, is_path_inside, read_budgeted_excerpt, ToolServices};
use std::sync::Arc;

const MAX_PROJECT_CONTEXT_CHARS: usize = 24_000;
const PER_SOURCE_INSTRUCTION_CHARS: usize = 6_000;

#[derive(Deserialize)]
struct Input {
    #[serde(rename = "projectId")]
    project_id: String,
}

#[derive(Serialize)]
struct InstructionExcerpt {
    file: String,
    content: String,
    truncated: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RepoContext {
    name: String,
    path: String,
    repository_url: Option<String>,
    default_branch: Option<String>,
    instructions: Vec<InstructionExcerpt>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ContextFileExcerpt {
    file_name: String,
    content: String,
    truncated: bool,
}

/// Mirrors readInstructions: AGENTS.md then CLAUDE.md, each realpath'd and
/// containment-checked against the project root before being read.
async fn read_instructions(project_path: &Path, budget: &mut usize) -> Vec<InstructionExcerpt> {
    let mut results = vec![];
    for file in ["AGENTS.md", "CLAUDE.md"] {
        if *budget == 0 {
            break;
        }
        let Ok(candidate) = tokio::fs::canonicalize(project_path.join(file)).await else {
            continue;
        };
        if !is_path_inside(project_path, &candidate) {
            continue;
        }
        let (content, truncated) = read_budgeted_excerpt(&candidate, budget).await;
        results.push(InstructionExcerpt {
            file: file.to_string(),
            content,
            truncated,
        });
    }
    results
}

/// Reads one source's instructions out of at most `PER_SOURCE_INSTRUCTION_CHARS`
/// of the shared budget, so a long root CLAUDE.md can't starve the repos.
async fn read_capped_instructions(
    path: &Path,
    budget: &mut usize,
    prefix: Option<&str>,
) -> Vec<InstructionExcerpt> {
    let mut sub = (*budget).min(PER_SOURCE_INSTRUCTION_CHARS);
    let before = sub;
    let mut found = read_instructions(path, &mut sub).await;
    *budget -= before - sub;
    if let Some(prefix) = prefix {
        for item in &mut found {
            item.file = format!("{prefix}/{}", item.file);
        }
    }
    found
}

fn registered_repos(
    services: &ToolServices,
    project_id: &str,
) -> Vec<(String, String, Option<String>, Option<String>)> {
    let conn = services.db.lock().expect("db mutex poisoned");
    conn.prepare("SELECT name, path, repository_url, default_branch FROM project_repos WHERE project_id = ?1 ORDER BY position, name")
        .and_then(|mut stmt| {
            stmt.query_map(params![project_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))
                .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        })
        .unwrap_or_default()
}

/// Mirrors readContextFiles: uploaded project files under
/// dataDir/projects/<id>/context, containment-checked against that root,
/// capped at the first 12 rows (same order the DB returns, no orderBy —
/// matching the query behavior, which doesn't sort either).
async fn read_context_files(
    services: &ToolServices,
    project_id: &str,
    budget: &mut usize,
) -> Vec<ContextFileExcerpt> {
    if *budget == 0 {
        return vec![];
    }
    let Ok(data_root) = tokio::fs::canonicalize(&services.data_dir).await else {
        return vec![];
    };
    let real_root_raw = data_root.join("projects").join(project_id).join("context");
    let Ok(real_root) = tokio::fs::canonicalize(&real_root_raw).await else {
        return vec![];
    };
    if !is_path_inside(&data_root, &real_root) {
        return vec![];
    }

    let files: Vec<(String, String)> = {
        let conn = services.db.lock().expect("db mutex poisoned");
        let mut stmt = match conn
            .prepare("SELECT file_name, storage_path FROM project_files WHERE project_id = ?1")
        {
            Ok(stmt) => stmt,
            Err(_) => return vec![],
        };
        stmt.query_map(params![project_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        .unwrap_or_default()
    };

    let mut results = vec![];
    for (file_name, storage_path) in files.into_iter().take(12) {
        if *budget == 0 {
            break;
        }
        let Ok(candidate) = tokio::fs::canonicalize(&storage_path).await else {
            continue;
        };
        if !is_path_inside(&real_root, &candidate) {
            continue;
        }
        let (content, truncated) = read_budgeted_excerpt(&candidate, budget).await;
        results.push(ContextFileExcerpt {
            file_name,
            content,
            truncated,
        });
    }
    results
}

pub struct ProjectGetContextTool {
    pub services: Arc<ToolServices>,
}

#[async_trait]
impl LumardTool for ProjectGetContextTool {
    fn name(&self) -> &'static str {
        "project.get_context"
    }
    fn description(&self) -> &'static str {
        tr("Lê o projeto cadastrado e suas instruções principais, incluindo os repositórios do projeto (AGENTS.md/CLAUDE.md de cada um) quando houver vários. Use o projectId exato fornecido pelo contexto da conversa ou por project.list.", "Reads the registered project and its main instructions, including the project's repositories (AGENTS.md/CLAUDE.md of each) when there are several. Use the exact projectId given by the conversation context or by project.list.")
    }
    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }
    fn timeout_ms(&self) -> u64 {
        5_000
    }

    fn parameters(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "projectId": {
                    "type": "string",
                    "description": tr("ID exato do projeto cadastrado, disponível no contexto atual da conversa ou em project.list", "Exact ID of the registered project, available in the current conversation context or in project.list")
                }
            },
            "required": ["projectId"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, _ctx: &ToolContext, input: serde_json::Value) -> ToolOutcome {
        let Ok(input) = serde_json::from_value::<Input>(input) else {
            return ToolOutcome::err(
                "INVALID_TOOL_INPUT",
                tr("projectId é obrigatório.", "projectId is required."),
                tr("Entrada inválida.", "Invalid input."),
            );
        };
        let Some(project) = get_project(&self.services, &input.project_id) else {
            return ToolOutcome::err(
                "PROJECT_NOT_FOUND",
                tr("Projeto não encontrado.", "Project not found."),
                tr("Projeto não encontrado.", "Project not found."),
            );
        };

        let Ok(project_path) = validate_project_path(&project.path) else {
            return ToolOutcome::err(
                "PROJECT_PATH_NOT_ALLOWED",
                tr(
                    "O caminho cadastrado do projeto não pode ser acessado com segurança.",
                    "The registered project path cannot be accessed safely.",
                ),
                tr(
                    "Falha ao acessar o projeto.",
                    "Failed to access the project.",
                ),
            );
        };
        let project_path_buf = std::path::PathBuf::from(&project_path);

        let mut budget = MAX_PROJECT_CONTEXT_CHARS;
        let repo_rows = registered_repos(&self.services, &project.id);
        let instructions = if repo_rows.is_empty() {
            read_instructions(&project_path_buf, &mut budget).await
        } else {
            read_capped_instructions(&project_path_buf, &mut budget, None).await
        };
        let mut repos = Vec::with_capacity(repo_rows.len());
        for (name, raw_path, repository_url, default_branch) in repo_rows {
            let Ok(repo_path) = validate_project_path(&raw_path) else {
                continue;
            };
            let repo_instructions =
                read_capped_instructions(Path::new(&repo_path), &mut budget, Some(&name)).await;
            repos.push(RepoContext {
                name,
                path: repo_path,
                repository_url,
                default_branch,
                instructions: repo_instructions,
            });
        }
        let context_files = read_context_files(&self.services, &project.id, &mut budget).await;

        let summary = trf!(
            "Contexto carregado: {} · {} repo(s), {} instrução(ões), {} arquivo(s)",
            "Context loaded: {} · {} repo(s), {} instruction(s), {} file(s)",
            project.name,
            repos.len(),
            instructions.len()
                + repos
                    .iter()
                    .map(|repo| repo.instructions.len())
                    .sum::<usize>(),
            context_files.len()
        );
        ToolOutcome::ok(
            json!({
                "id": project.id,
                "slug": project.slug,
                "name": project.name,
                "path": project_path,
                "defaultBranch": project.default_branch,
                "instructions": instructions,
                "repos": repos,
                "contextFiles": context_files,
            }),
            summary,
        )
    }
}
