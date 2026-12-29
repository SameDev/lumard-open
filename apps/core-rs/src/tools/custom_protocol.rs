use async_trait::async_trait;
use lumard_language::{tr, trf};
use serde_json::{json, Value};
use std::sync::Arc;

use crate::custom_protocols::{self, CustomProtocol, ProtocolStep};
use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};
use crate::tools::ToolServices;

pub struct ProtocolListTool {
    pub services: Arc<ToolServices>,
}

pub struct ProtocolSaveTool {
    pub services: Arc<ToolServices>,
}

pub struct ProtocolDeleteTool {
    pub services: Arc<ToolServices>,
}

fn invalid(message: impl Into<String>) -> ToolOutcome {
    let message = message.into();
    ToolOutcome::err("INVALID_PROTOCOL", message.clone(), message)
}

#[async_trait]
impl LumardTool for ProtocolListTool {
    fn name(&self) -> &'static str {
        "protocol.list_custom"
    }

    fn description(&self) -> &'static str {
        tr(
            "Lista os protocolos personalizados do usuário (frases de ativação e passos).",
            "Lists the user's custom protocols (trigger phrases and steps).",
        )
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

    async fn execute(&self, _ctx: &ToolContext, _input: Value) -> ToolOutcome {
        let Ok(conn) = self.services.db.lock() else {
            return invalid(tr("Banco indisponível.", "Database unavailable."));
        };
        let protocols = custom_protocols::load(&conn);
        ToolOutcome::ok(
            json!({ "protocols": protocols }),
            trf!(
                "{} protocolos personalizados",
                "{} custom protocols",
                protocols.len()
            ),
        )
    }
}

#[async_trait]
impl LumardTool for ProtocolSaveTool {
    fn name(&self) -> &'static str {
        "protocol.save_custom"
    }

    fn description(&self) -> &'static str {
        tr("Cria ou substitui um protocolo personalizado: uma frase falada que executa uma sequência de ações locais. Passos permitidos: desktop.open_app {app: spotify|obsidian|discord|firefox|chrome|code}, desktop.open_url {site: youtube|google|github|maps|wikipedia, query} ou {url: https://…}, desktop.focus_window {app}, desktop.set_workspace {number}, agent.open_project {agent: claude|codex|opencode|agy, projectName, repo?, prompt?}, media.play_playlist {playlist}, media.control {action: pause|resume|next|previous}. Exige confirmação (GO).", "Creates or replaces a custom protocol: a spoken phrase that runs a sequence of local actions. Allowed steps: desktop.open_app {app: spotify|obsidian|discord|firefox|chrome|code}, desktop.open_url {site: youtube|google|github|maps|wikipedia, query} or {url: https://…}, desktop.focus_window {app}, desktop.set_workspace {number}, agent.open_project {agent: claude|codex|opencode|agy, projectName, repo?, prompt?}, media.play_playlist {playlist}, media.control {action: pause|resume|next|previous}. Requires confirmation (GO).")
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }

    fn timeout_ms(&self) -> u64 {
        2_000
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": { "type": "string", "description": tr("identificador curto: letras minúsculas, números e _", "short identifier: lowercase letters, numbers and _") },
                "name": { "type": "string" },
                "phrases": { "type": "array", "items": { "type": "string" }, "description": tr("frases que ativam o protocolo, ex.: \"protocolo estudo\"", "phrases that trigger the protocol, e.g. \"study protocol\"") },
                "steps": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "tool": { "type": "string", "enum": ["desktop.open_app", "desktop.open_url", "desktop.focus_window", "desktop.set_workspace", "agent.open_project", "media.play_playlist", "media.control"] },
                            "input": { "type": "object" }
                        },
                        "required": ["tool", "input"]
                    }
                }
            },
            "required": ["id", "name", "phrases", "steps"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let text = |key: &str| {
            input
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        let phrases = input
            .get("phrases")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let steps = input
            .get("steps")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|item| ProtocolStep {
                        tool: item
                            .get("tool")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        input: item.get("input").cloned().unwrap_or(Value::Null),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let protocol = CustomProtocol {
            id: text("id"),
            name: text("name"),
            phrases,
            steps,
        };
        let Ok(conn) = self.services.db.lock() else {
            return invalid(tr("Banco indisponível.", "Database unavailable."));
        };
        match custom_protocols::upsert(&conn, &protocol) {
            Ok(saved) => ToolOutcome::ok(
                json!({ "protocol": saved }),
                trf!("Protocolo {} salvo", "Protocol {} saved", saved.name),
            ),
            Err(message) => invalid(message),
        }
    }
}

#[async_trait]
impl LumardTool for ProtocolDeleteTool {
    fn name(&self) -> &'static str {
        "protocol.delete_custom"
    }

    fn description(&self) -> &'static str {
        tr(
            "Apaga um protocolo personalizado pelo id. Exige confirmação (GO).",
            "Deletes a custom protocol by id. Requires confirmation (GO).",
        )
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }

    fn timeout_ms(&self) -> u64 {
        2_000
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": { "id": { "type": "string" } },
            "required": ["id"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let id = input.get("id").and_then(Value::as_str).unwrap_or("");
        let Ok(conn) = self.services.db.lock() else {
            return invalid(tr("Banco indisponível.", "Database unavailable."));
        };
        match custom_protocols::delete(&conn, id) {
            Ok(true) => ToolOutcome::ok(
                json!({ "id": id }),
                trf!("Protocolo {id} apagado", "Protocol {id} deleted"),
            ),
            Ok(false) => invalid(trf!(
                "Não existe protocolo personalizado com o id {id}.",
                "There is no custom protocol with the id {id}."
            )),
            Err(message) => invalid(message),
        }
    }
}
