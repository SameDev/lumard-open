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
        "Resume onde o usuário parou em um projeto: última conversa, decisão aprovada, próximo passo de foco, tarefas abertas e mudanças observadas no Git. Sem projectId, usa o projeto com atividade mais recente. Use quando ele perguntar 'onde parei' ou pedir para retomar."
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
        json!({ "type": "object", "properties": { "projectId": { "type": "string", "description": "ID do projeto; omita para usar o projeto mais recente" } }, "additionalProperties": false })
    }

    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let project_id = input.get("projectId").and_then(Value::as_str);
        let Ok(conn) = self.services.db.lock() else {
            return ToolOutcome::err(
                "DB_UNAVAILABLE",
                "Banco indisponível.",
                "Banco indisponível",
            );
        };
        match crate::project_resume::snapshot(&conn, project_id) {
            Ok(Some(data)) => {
                let summary = format!(
                    "Contexto para retomar {}",
                    data["projectName"].as_str().unwrap_or("projeto")
                );
                ToolOutcome::ok(data, summary)
            }
            Ok(None) => ToolOutcome::err(
                "PROJECT_NOT_FOUND",
                "Nenhum projeto encontrado.",
                "Projeto não encontrado",
            ),
            Err(_) => ToolOutcome::err(
                "DB_UNAVAILABLE",
                "Não consegui consultar o projeto.",
                "Consulta indisponível",
            ),
        }
    }
}
