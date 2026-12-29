use async_trait::async_trait;
use lumard_language::tr;
use serde_json::json;
use std::sync::Arc;

use crate::sitrep::build_sitrep;
use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};
use crate::tools::ToolServices;

pub struct SystemSitrepTool {
    pub services: Arc<ToolServices>,
}

#[async_trait]
impl LumardTool for SystemSitrepTool {
    fn name(&self) -> &'static str {
        "system.sitrep"
    }

    fn description(&self) -> &'static str {
        tr("Gera um relatório tático consolidado (sitrep): status do Git nos projetos, telemetria e Docker.", "Generates a consolidated situation report (sitrep): Git status of the projects, telemetry and Docker.")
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

    async fn execute(&self, _ctx: &ToolContext, _input: serde_json::Value) -> ToolOutcome {
        let report = build_sitrep(&self.services.db).await;
        let spoken = report.spoken.clone();
        ToolOutcome::ok(
            serde_json::to_value(&report).unwrap_or_else(|_| json!({})),
            spoken,
        )
    }
}
