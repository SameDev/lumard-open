use async_trait::async_trait;
use lumard_language::{tr, trf};
use serde_json::{json, Value};

use crate::obsidian::ObsidianClient;
use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};
use crate::undo::UndoStore;

pub struct ObsidianSearchTool {
    pub client: ObsidianClient,
}
pub struct ObsidianReadTool {
    pub client: ObsidianClient,
}
pub struct ObsidianWriteTool {
    pub undo: UndoStore,
    pub client: ObsidianClient,
}

fn failure(error: crate::obsidian::ObsidianError, summary: &'static str) -> ToolOutcome {
    let code = match error {
        crate::obsidian::ObsidianError::NotConfigured => "OBSIDIAN_NOT_CONFIGURED",
        crate::obsidian::ObsidianError::NotFound => "OBSIDIAN_NOTE_NOT_FOUND",
        crate::obsidian::ObsidianError::InvalidPath => "OBSIDIAN_PATH_INVALID",
        crate::obsidian::ObsidianError::Write(_) => "OBSIDIAN_WRITE_FAILED",
        crate::obsidian::ObsidianError::Io(_) => "OBSIDIAN_UNAVAILABLE",
    };
    ToolOutcome::err(code, error.to_string(), summary)
}

#[async_trait]
impl LumardTool for ObsidianSearchTool {
    fn name(&self) -> &'static str {
        "obsidian.search_notes"
    }
    fn description(&self) -> &'static str {
        tr(
            "Pesquisa notas Markdown no vault local do Obsidian.",
            "Searches Markdown notes in the local Obsidian vault.",
        )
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
        json!({ "type": "object", "properties": { "query": { "type": "string", "minLength": 2, "maxLength": 200 } }, "required": ["query"], "additionalProperties": false })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let query = input.get("query").and_then(Value::as_str).unwrap_or("");
        match self.client.search(query).await {
            Ok(notes) => ToolOutcome::ok(
                json!({ "notes": notes }),
                trf!(
                    "{} nota(s) encontrada(s) no Obsidian",
                    "{} note(s) found in Obsidian",
                    notes.len()
                ),
            ),
            Err(error) => failure(
                error,
                tr("Busca no Obsidian falhou", "Obsidian search failed"),
            ),
        }
    }
}

#[async_trait]
impl LumardTool for ObsidianReadTool {
    fn name(&self) -> &'static str {
        "obsidian.read_note"
    }
    fn description(&self) -> &'static str {
        tr(
            "Lê uma nota Markdown específica do vault local do Obsidian.",
            "Reads a specific Markdown note from the local Obsidian vault.",
        )
    }
    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }
    fn timeout_ms(&self) -> u64 {
        8_000
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "path": { "type": "string", "minLength": 1, "maxLength": 500 } }, "required": ["path"], "additionalProperties": false })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let path = input.get("path").and_then(Value::as_str).unwrap_or("");
        match self.client.read_note(path).await {
            Ok(content) => ToolOutcome::ok(
                json!({ "path": path, "content": content }),
                trf!("Nota lida: {path}", "Note read: {path}"),
            ),
            Err(error) => failure(
                error,
                tr("Leitura do Obsidian falhou", "Obsidian read failed"),
            ),
        }
    }
}

#[async_trait]
impl LumardTool for ObsidianWriteTool {
    fn name(&self) -> &'static str {
        "obsidian.write_note"
    }
    fn description(&self) -> &'static str {
        tr(
            "Cria ou sobrescreve uma nota Markdown no vault do Obsidian; exige confirmação.",
            "Creates or overwrites a Markdown note in the Obsidian vault; requires confirmation.",
        )
    }
    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }
    fn timeout_ms(&self) -> u64 {
        10_000
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "path": { "type": "string", "minLength": 1, "maxLength": 500 }, "content": { "type": "string", "maxLength": 2000000 } }, "required": ["path", "content"], "additionalProperties": false })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let path = input.get("path").and_then(Value::as_str).unwrap_or("");
        let content = input.get("content").and_then(Value::as_str).unwrap_or("");
        match self
            .client
            .write_note(&self.undo, self.name(), path, content)
            .await
        {
            Ok(note) => ToolOutcome::ok(
                json!({ "note": note }),
                trf!("Nota escrita: {path}", "Note written: {path}"),
            ),
            Err(error) => failure(
                error,
                tr("Escrita no Obsidian falhou", "Obsidian write failed"),
            ),
        }
    }
}
