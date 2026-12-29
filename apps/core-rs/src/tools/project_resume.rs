use lumard_language::{tr, trf};
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};

use super::ToolServices;

pub struct ProjectResumeTool {
    pub services: Arc<ToolServices>,
}

#[async_trait]
impl LumardTool for ProjectResumeTool {
    fn name(&self) -> &'static str {
        "project.resume"
    }

    fn description(&self) -> &'static str {
        tr("Resume onde o usuário parou em um projeto: última conversa, decisão aprovada, próximo passo de foco, tarefas abertas e mudanças observadas no Git. Sem projectId, usa o projeto com atividade mais recente. Use quando ele perguntar 'onde parei' ou pedir para retomar.", "Summarizes where the user stopped in a project: last conversation, approved decision, next focus step, open tasks and changes observed in Git. Without projectId, uses the project with the most recent activity. Use it when they ask 'where did I stop' or ask to resume.")
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }

    fn timeout_ms(&self) -> u64 {
        2_000
    }

    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "projectId": { "type": "string", "description": tr("ID do projeto; omita para usar o projeto mais recente", "Project ID; omit it to use the most recent project") } }, "additionalProperties": false })
    }

    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let project_id = input.get("projectId").and_then(Value::as_str);
        let Ok(conn) = self.services.db.lock() else {
            return ToolOutcome::err(
                "DB_UNAVAILABLE",
                tr("Banco indisponível.", "Database unavailable."),
                tr("Banco indisponível", "Database unavailable"),
            );
        };
        match crate::project_resume::snapshot(&conn, project_id) {
            Ok(Some(data)) => {
                let summary = trf!(
                    "Contexto para retomar {}",
                    "Context to resume {}",
                    data["projectName"]
                        .as_str()
                        .unwrap_or(tr("projeto", "project"))
                );
                ToolOutcome::ok(data, summary)
            }
            Ok(None) => ToolOutcome::err(
                "PROJECT_NOT_FOUND",
                tr("Nenhum projeto encontrado.", "No project found."),
                tr("Projeto não encontrado", "Project not found"),
            ),
            Err(_) => ToolOutcome::err(
                "DB_UNAVAILABLE",
                tr(
                    "Não consegui consultar o projeto.",
                    "Could not look up the project.",
                ),
                tr("Consulta indisponível", "Lookup unavailable"),
            ),
        }
    }
}
