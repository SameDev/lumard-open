use async_trait::async_trait;
use lumard_language::{tr, trf};
use serde::Deserialize;
use serde_json::json;

use std::sync::Arc;

use crate::local::project_path::{select_git_targets, validate_project_path};
use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};

use super::{get_project, run_git, ToolServices};

pub struct GitDiffTool {
    pub services: Arc<ToolServices>,
}

#[derive(Deserialize)]
struct Input {
    #[serde(rename = "projectId")]
    project_id: String,
    #[serde(default)]
    repo: Option<String>,
}

#[async_trait]
impl LumardTool for GitDiffTool {
    fn name(&self) -> &'static str {
        "git.diff"
    }
    fn description(&self) -> &'static str {
        tr(
            "Lê o diff local não confirmado do projeto.",
            "Reads the project's uncommitted local diff.",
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
                "repo": { "type": "string", "description": tr("nome ou id de um repo do projeto; sem ele, junta o diff de todos os repos", "name or id of a repo of the project; without it, joins the diff of all repos") }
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

        let mut raw = String::new();
        let mut any_ok = false;
        for target in &selected {
            let Ok(path) = validate_project_path(&target.path) else {
                continue;
            };
            if let Ok(out) = run_git(
                &path,
                &["diff", "--no-ext-diff", "--no-color", "--unified=3"],
            )
            .await
            {
                any_ok = true;
                if has_repos && !out.trim().is_empty() {
                    raw.push_str(&format!("### {}\n", target.label));
                }
                raw.push_str(&out);
            }
        }
        if !any_ok {
            return ToolOutcome::err(
                "GIT_DIFF_FAILED",
                tr(
                    "Não foi possível consultar o diff do Git.",
                    "Could not read the Git diff.",
                ),
                tr("Falha ao consultar o diff.", "Failed to read the diff."),
            );
        }
        let diff: String = raw.chars().take(100_000).collect();
        let truncated = raw.chars().count() > diff.chars().count();
        let summary = trf!(
            "{}: diff {} caracteres",
            "{}: diff of {} characters",
            project.name,
            diff.chars().count()
        );
        ToolOutcome::ok(json!({ "diff": diff, "truncated": truncated }), summary)
    }
}
