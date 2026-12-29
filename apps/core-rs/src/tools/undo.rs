use lumard_language::{tr, trf};
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{json, Value};

use super::local::local_gate;
use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};
use crate::undo::{UndoError, UndoStore};

pub struct UndoListTool {
    pub undo: UndoStore,
    pub enabled: Arc<dyn Fn() -> bool + Send + Sync>,
}
pub struct UndoApplyTool {
    pub undo: UndoStore,
    pub enabled: Arc<dyn Fn() -> bool + Send + Sync>,
}

fn failure(error: UndoError) -> ToolOutcome {
    ToolOutcome::err(
        error.code(),
        error.to_string(),
        tr("Nada foi desfeito", "Nothing was undone"),
    )
}

#[async_trait]
impl LumardTool for UndoListTool {
    fn name(&self) -> &'static str {
        "undo.list"
    }
    fn description(&self) -> &'static str {
        tr("Lista os arquivos que o próprio Lumard criou ou alterou e que ainda dá para desfazer, do mais recente ao mais antigo.", "Lists the files Lumard itself created or changed and that can still be undone, from most to least recent.")
    }
    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }
    fn requires_local_control(&self) -> bool {
        true
    }
    fn timeout_ms(&self) -> u64 {
        8_000
    }
    async fn execute(&self, ctx: &ToolContext, _input: Value) -> ToolOutcome {
        if let Some(outcome) = local_gate(ctx, &*self.enabled) {
            return outcome;
        }
        match self.undo.list().await {
            Ok(changes) => {
                let summary = trf!(
                    "{} alteração(ões) para desfazer",
                    "{} change(s) to undo",
                    changes.len()
                );
                ToolOutcome::ok(json!({ "changes": changes }), summary)
            }
            Err(error) => failure(error),
        }
    }
}

#[async_trait]
impl LumardTool for UndoApplyTool {
    fn name(&self) -> &'static str {
        "undo.apply"
    }
    fn description(&self) -> &'static str {
        tr("Desfaz uma alteração de arquivo feita pelo próprio Lumard, só quando o usuário pedir. Sem id, desfaz a mais recente; um arquivo criado por ele é apagado. Uma chamada desfaz uma alteração. Não cobre terminais, agentes nem comandos.", "Undoes a file change made by Lumard itself, only when the user asks. Without id, undoes the most recent one; a file it created is deleted. One call undoes one change. Does not cover terminals, agents or commands.")
    }
    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }
    fn requires_local_control(&self) -> bool {
        true
    }
    fn timeout_ms(&self) -> u64 {
        10_000
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "id": { "type": "string", "maxLength": 80, "description": tr("id vindo de undo.list; omita para a mais recente", "id from undo.list; omit it for the most recent") } }, "additionalProperties": false })
    }
    async fn execute(&self, ctx: &ToolContext, input: Value) -> ToolOutcome {
        if let Some(outcome) = local_gate(ctx, &*self.enabled) {
            return outcome;
        }
        let id = input
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty());
        match self.undo.revert(id).await {
            Ok(change) => {
                let summary = if change.created {
                    trf!(
                        "Arquivo criado foi removido: {}",
                        "Created file was removed: {}",
                        change.path.display()
                    )
                } else {
                    trf!(
                        "Versão anterior restaurada: {}",
                        "Previous version restored: {}",
                        change.path.display()
                    )
                };
                ToolOutcome::ok(json!({ "undone": change }), summary)
            }
            Err(error) => failure(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(tainted: bool) -> ToolContext {
        ToolContext {
            correlation_id: "test".to_string(),
            local_control: true,
            tainted,
        }
    }

    #[tokio::test]
    async fn undoes_on_request_but_not_in_a_tainted_turn() {
        let dir = tempfile::tempdir().unwrap();
        let undo = UndoStore::new(&dir.path().join("data"));
        let file = dir.path().join("a.txt");
        undo.write("filesystem.write_file", &file, "novo")
            .await
            .unwrap();
        let tool = UndoApplyTool {
            undo,
            enabled: Arc::new(|| true),
        };

        let blocked = tool.execute(&ctx(true), json!({})).await;
        assert!(matches!(
            blocked,
            ToolOutcome::Err {
                code: "LOCAL_CONTROL_TAINTED_TURN",
                ..
            }
        ));
        assert!(file.exists());

        assert!(matches!(
            tool.execute(&ctx(false), json!({})).await,
            ToolOutcome::Ok { .. }
        ));
        assert!(!file.exists());
    }
}
