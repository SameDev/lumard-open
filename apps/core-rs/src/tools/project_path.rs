use lumard_language::{tr, trf};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use crate::local::project_locator::find_project_candidates;
use crate::local::project_path::validate_project_path;
use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};
use crate::util::now;

pub struct ProjectLocateTool {
    pub db: Arc<Mutex<Connection>>,
}

pub struct ProjectUpdatePathTool {
    pub db: Arc<Mutex<Connection>>,
}

fn find_project(
    db: &Mutex<Connection>,
    reference: &str,
) -> Option<(String, String, String, String)> {
    let conn = db.lock().ok()?;
    conn.query_row(
        "SELECT id, slug, name, path FROM projects WHERE id=?1 OR slug=?1 OR name=?1 COLLATE NOCASE",
        [reference],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )
    .optional()
    .ok()
    .flatten()
}

pub async fn candidates_for(name: String, slug: String, current_path: String) -> Vec<String> {
    tokio::task::spawn_blocking(move || find_project_candidates(&name, &slug, &current_path))
        .await
        .unwrap_or_default()
}

fn project_reference(input: &Value) -> Option<&str> {
    input
        .get("projectId")
        .and_then(Value::as_str)
        .or_else(|| input.get("projectName").and_then(Value::as_str))
}

#[async_trait]
impl LumardTool for ProjectLocateTool {
    fn name(&self) -> &'static str {
        "project.locate"
    }
    fn description(&self) -> &'static str {
        tr("Procura no computador onde um projeto cadastrado está agora, quando o caminho salvo não existe mais. Só lê; para corrigir o cadastro use project.update_path depois do usuário concordar.", "Looks on the computer for where a registered project is now, when the saved path no longer exists. Read only; to fix the registration use project.update_path after the user agrees.")
    }
    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }
    fn timeout_ms(&self) -> u64 {
        15_000
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "projectId": { "type": "string" }, "projectName": { "type": "string" } }, "additionalProperties": false })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let Some(reference) = project_reference(&input) else {
            return ToolOutcome::err(
                "PROJECT_NOT_FOUND",
                tr(
                    "Informe um projeto cadastrado.",
                    "Give a registered project.",
                ),
                tr("Projeto não informado", "Project not given"),
            );
        };
        let Some((id, slug, name, path)) = find_project(&self.db, reference) else {
            return ToolOutcome::err(
                "PROJECT_NOT_FOUND",
                tr("Projeto não encontrado.", "Project not found."),
                tr("Projeto não encontrado", "Project not found"),
            );
        };
        let path_exists = validate_project_path(&path).is_ok();
        let candidates = candidates_for(name.clone(), slug, path.clone()).await;
        let summary = if candidates.is_empty() {
            trf!(
                "Nenhum local alternativo encontrado para {name}",
                "No alternative location found for {name}"
            )
        } else {
            trf!(
                "{} local(is) possível(is) para {name}",
                "{} possible location(s) for {name}",
                candidates.len()
            )
        };
        ToolOutcome::ok(
            json!({ "projectId": id, "projectName": name, "registeredPath": path, "registeredPathValid": path_exists, "candidates": candidates }),
            summary,
        )
    }
}

#[async_trait]
impl LumardTool for ProjectUpdatePathTool {
    fn name(&self) -> &'static str {
        "project.update_path"
    }
    fn description(&self) -> &'static str {
        tr("Atualiza o diretório de um projeto cadastrado. Peça a confirmação do usuário mostrando o caminho antigo e o novo; normalmente o novo vem de project.locate.", "Updates the directory of a registered project. Ask for the user's confirmation showing the old and the new path; the new one usually comes from project.locate.")
    }
    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }
    fn timeout_ms(&self) -> u64 {
        5_000
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "projectId": { "type": "string" }, "projectName": { "type": "string" }, "path": { "type": "string", "minLength": 1, "maxLength": 4096 } }, "required": ["path"], "additionalProperties": false })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let Some(reference) = project_reference(&input) else {
            return ToolOutcome::err(
                "PROJECT_NOT_FOUND",
                tr(
                    "Informe um projeto cadastrado.",
                    "Give a registered project.",
                ),
                tr("Projeto não informado", "Project not given"),
            );
        };
        let Some((id, _, name, old_path)) = find_project(&self.db, reference) else {
            return ToolOutcome::err(
                "PROJECT_NOT_FOUND",
                tr("Projeto não encontrado.", "Project not found."),
                tr("Projeto não encontrado", "Project not found"),
            );
        };
        let requested = input.get("path").and_then(Value::as_str).unwrap_or("");
        let Ok(new_path) = validate_project_path(requested) else {
            return ToolOutcome::err(
                "PROJECT_PATH_NOT_ALLOWED",
                tr("O caminho precisa ser um diretório existente, específico e pertencente ao usuário atual.", "The path must be an existing, specific directory owned by the current user."),
                tr("Caminho rejeitado", "Path rejected"),
            );
        };
        let updated = self.db.lock().ok().and_then(|conn| {
            conn.execute(
                "UPDATE projects SET path=?1, updated_at=?2 WHERE id=?3",
                params![new_path, now(), id],
            )
            .ok()
        });
        if updated.is_none() {
            return ToolOutcome::err(
                "PROJECT_UPDATE_FAILED",
                tr(
                    "Não foi possível atualizar o projeto.",
                    "Could not update the project.",
                ),
                tr(
                    "Falha ao atualizar o projeto",
                    "Failed to update the project",
                ),
            );
        }
        ToolOutcome::ok(
            json!({ "projectId": id, "projectName": name, "oldPath": old_path, "path": new_path }),
            trf!(
                "Caminho de {name} atualizado para {new_path}",
                "Path of {name} updated to {new_path}"
            ),
        )
    }
}
