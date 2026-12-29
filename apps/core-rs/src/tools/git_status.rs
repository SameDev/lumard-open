use async_trait::async_trait;
use lumard_language::{tr, trf};
use serde::Deserialize;
use serde_json::json;

use std::sync::Arc;

use crate::local::project_path::{select_git_targets, validate_project_path};
use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};

use super::{get_project, run_git, ToolServices};

pub struct GitStatusTool {
    pub services: Arc<ToolServices>,
}

#[derive(Deserialize)]
struct Input {
    #[serde(rename = "projectId")]
    project_id: String,
    #[serde(default)]
    repo: Option<String>,
}

struct RepoStatus {
    branch: Option<String>,
    changed_files: Vec<String>,
    raw: String,
}

async fn repo_status(path: &str) -> Result<RepoStatus, String> {
    let raw = run_git(path, &["status", "--short", "--branch", "--no-renames"]).await?;
    let raw = raw.trim().to_string();
    let lines: Vec<&str> = if raw.is_empty() {
        vec![]
    } else {
        raw.split('\n').collect()
    };
    let branch = lines
        .iter()
        .find(|line| line.starts_with("## "))
        .map(|line| {
            line[3..]
                .split("...")
                .next()
                .unwrap_or("")
                .split(" [")
                .next()
                .unwrap_or("")
                .to_string()
        });
    let changed_files = lines
        .iter()
        .filter(|line| !line.starts_with("## "))
        .map(|line| line[3.min(line.len())..].trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    Ok(RepoStatus {
        branch,
        changed_files,
        raw,
    })
}

#[async_trait]
impl LumardTool for GitStatusTool {
    fn name(&self) -> &'static str {
        "git.status"
    }
    fn description(&self) -> &'static str {
        tr(
            "Consulta branch e alterações locais do projeto.",
            "Checks the project's branch and local changes.",
        )
    }
    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }
    fn timeout_ms(&self) -> u64 {
        10_000
    }
    fn parameters(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "projectId": { "type": "string" },
                "repo": { "type": "string", "description": tr("nome ou id de um repo do projeto; sem ele, consulta todos os repos do projeto", "name or id of a repo of the project; without it, checks all repos of the project") }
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
        let selection = {
            let conn = self.services.db.lock().expect("db mutex poisoned");
            select_git_targets(
                &conn,
                &project.id,
                &project.name,
                &project.path,
                input.repo.as_deref(),
            )
        };
        let Some((selected, has_repos)) = selection else {
            return ToolOutcome::err(
                "REPO_NOT_FOUND",
                tr(
                    "Repositório não encontrado neste projeto.",
                    "Repository not found in this project.",
                ),
                tr("Repositório não encontrado.", "Repository not found."),
            );
        };

        let mut entries = Vec::new();
        let mut first_error: Option<String> = None;
        for target in &selected {
            let Ok(path) = validate_project_path(&target.path) else {
                first_error.get_or_insert_with(|| "GIT_STATUS_FAILED".to_string());
                continue;
            };
            match repo_status(&path).await {
                Ok(status) => entries.push((target.label.clone(), status)),
                Err(err) => {
                    first_error.get_or_insert_with(|| {
                        if err.contains("not a git repository") {
                            "NOT_A_GIT_REPOSITORY"
                        } else {
                            "GIT_STATUS_FAILED"
                        }
                        .to_string()
                    });
                }
            }
        }

        if entries.is_empty() {
            let code: &'static str = if first_error.as_deref() == Some("NOT_A_GIT_REPOSITORY") {
                "NOT_A_GIT_REPOSITORY"
            } else {
                "GIT_STATUS_FAILED"
            };
            return ToolOutcome::err(
                code,
                tr(
                    "Não foi possível consultar o estado do Git.",
                    "Could not read the Git state.",
                ),
                tr("Falha ao consultar o Git.", "Failed to query Git."),
            );
        }

        if !has_repos {
            let (label, status) = entries.remove(0);
            let clean = status.changed_files.is_empty();
            let summary = trf!(
                "{label}: {}, {} alteração(ões)",
                "{label}: {}, {} change(s)",
                status.branch.clone().unwrap_or_else(|| tr(
                    "branch desconhecida",
                    "unknown branch"
                )
                .to_string()),
                status.changed_files.len()
            );
            return ToolOutcome::ok(
                json!({ "branch": status.branch, "changedFiles": status.changed_files, "clean": clean, "raw": status.raw }),
                summary,
            );
        }

        let repos: Vec<_> = entries
            .iter()
            .map(|(label, status)| {
                json!({ "repo": label, "branch": status.branch, "changedFiles": status.changed_files, "clean": status.changed_files.is_empty() })
            })
            .collect();
        let dirty = entries
            .iter()
            .filter(|(_, status)| !status.changed_files.is_empty())
            .count();
        let summary = trf!(
            "{}: {} repo(s), {} com alterações",
            "{}: {} repo(s), {} with changes",
            project.name,
            entries.len(),
            dirty
        );
        ToolOutcome::ok(json!({ "repos": repos, "clean": dirty == 0 }), summary)
    }
}
