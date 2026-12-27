use async_trait::async_trait;
use serde_json::json;
use std::sync::Arc;

use crate::protocols::{run_protocol, ProtocolKind};
use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};
use crate::tools::ToolServices;

pub struct SystemProtocolTool {
    pub services: Arc<ToolServices>,
    pub enabled: Arc<dyn Fn() -> bool + Send + Sync>,
}

#[async_trait]
impl LumardTool for SystemProtocolTool {
    fn name(&self) -> &'static str {
        "system.protocol"
    }

    fn description(&self) -> &'static str {
        "Executa um protocolo de ambiente ('foco', 'fim_de_expediente') orquestrando Spotify, Git e editor."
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

    async fn execute(&self, _ctx: &ToolContext, input: serde_json::Value) -> ToolOutcome {
        if !(self.enabled)() {
            return ToolOutcome::err(
                "LOCAL_CONTROL_DISABLED",
                "Controle local desativado nas preferências.",
                "Controle local desativado",
            );
        }

        let name = input
            .get("protocol")
            .and_then(|v| v.as_str())
            .unwrap_or("foco");
        let project = input
            .get("project")
            .and_then(|v| v.as_str())
            .map(ToString::to_string);

        let kind = match name.to_lowercase().as_str() {
            "foco" | "focus" => ProtocolKind::Focus { project },
            "fim_de_expediente" | "eod" | "fim" | "encerrar" => ProtocolKind::EndOfDay,
            _ => {
                return ToolOutcome::err(
                    "INVALID_PROTOCOL",
                    format!("Protocolo desconhecido: '{name}'. Opções: foco, fim_de_expediente"),
                    "Protocolo inválido",
                );
            }
        };

        let outcome = run_protocol(&self.services.db, kind).await;
        ToolOutcome::ok(
            json!({
                "protocol": outcome.protocol,
                "actionsTaken": outcome.actions_taken,
                "message": outcome.message,
            }),
            outcome.message,
        )
    }
}
