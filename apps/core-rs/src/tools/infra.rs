use async_trait::async_trait;
use serde_json::{json, Value};

use crate::infra::{ContainerAction, InfraHub};
use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};

pub struct InfraStatusTool {
    pub hub: InfraHub,
}

pub struct InfraContainerActionTool {
    pub hub: InfraHub,
}

pub struct InfraContainerRemoveTool {
    pub hub: InfraHub,
}

pub struct InfraContainerProcessesTool {
    pub hub: InfraHub,
}

#[async_trait]
impl LumardTool for InfraStatusTool {
    fn name(&self) -> &'static str {
        "infra.status"
    }

    fn description(&self) -> &'static str {
        "Lista os containers (Docker local e CasaOS) com estado, CPU e memória, mais CPU, RAM, disco e rede de cada máquina."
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

    async fn execute(&self, _ctx: &ToolContext, _input: Value) -> ToolOutcome {
        let snapshot = self.hub.merged_snapshot().await;
        let running: usize = snapshot
            .sources
            .iter()
            .flat_map(|source| &source.containers)
            .filter(|container| container.state == "running")
            .count();
        let total: usize = snapshot
            .sources
            .iter()
            .map(|source| source.containers.len())
            .sum();
        ToolOutcome::ok(
            serde_json::to_value(&snapshot).unwrap_or_else(|_| json!({})),
            format!("{running} de {total} containers em execução"),
        )
    }
}

#[async_trait]
impl LumardTool for InfraContainerActionTool {
    fn name(&self) -> &'static str {
        "infra.container_action"
    }

    fn description(&self) -> &'static str {
        "Inicia, para ou reinicia um container do Docker (local ou do sistema, onde rodam os apps do CasaOS; source casaos age no Docker do sistema). Exige confirmação (GO)."
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }

    fn timeout_ms(&self) -> u64 {
        45_000
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "source": { "type": "string", "enum": ["docker", "docker-system", "casaos"] },
                "container": { "type": "string", "description": "Nome ou id do container" },
                "action": { "type": "string", "enum": ["start", "stop", "restart"] }
            },
            "required": ["source", "container", "action"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let text = |key: &str| input.get(key).and_then(Value::as_str).unwrap_or("").trim();
        let Some(action) = ContainerAction::parse(text("action"))
            .filter(|action| *action != ContainerAction::Remove)
        else {
            return ToolOutcome::err(
                "INVALID_INPUT",
                "action deve ser start, stop ou restart",
                "Ação de container inválida",
            );
        };
        match self
            .hub
            .container_action(text("source"), text("container"), action)
            .await
        {
            Ok(name) => ToolOutcome::ok(
                json!({ "container": name, "action": action.verb() }),
                format!("Container {name}: {} concluído", action.verb()),
            ),
            Err(message) => ToolOutcome::err("INFRA_ACTION_FAILED", message.clone(), message),
        }
    }
}

#[async_trait]
impl LumardTool for InfraContainerRemoveTool {
    fn name(&self) -> &'static str {
        "infra.container_remove"
    }

    fn description(&self) -> &'static str {
        "Exclui um container do Docker que já está parado (docker rm, sem -f e sem apagar volumes). Ação perigosa: o usuário precisa digitar o nome da ferramenta para confirmar. Se estiver rodando, pare antes com infra.container_action."
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Dangerous
    }

    fn timeout_ms(&self) -> u64 {
        45_000
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "source": { "type": "string", "enum": ["docker", "docker-system", "casaos"] },
                "container": { "type": "string", "description": "Nome ou id do container" }
            },
            "required": ["source", "container"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let text = |key: &str| input.get(key).and_then(Value::as_str).unwrap_or("").trim();
        match self
            .hub
            .container_action(text("source"), text("container"), ContainerAction::Remove)
            .await
        {
            Ok(name) => ToolOutcome::ok(
                json!({ "container": name, "action": "remove" }),
                format!("Container {name} excluído"),
            ),
            Err(message) => ToolOutcome::err("INFRA_ACTION_FAILED", message.clone(), message),
        }
    }
}

#[async_trait]
impl LumardTool for InfraContainerProcessesTool {
    fn name(&self) -> &'static str {
        "infra.container_processes"
    }

    fn description(&self) -> &'static str {
        "Lista os processos que rodam dentro de um container (PID, usuário, CPU, memória, tempo, comando)."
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

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "source": { "type": "string", "enum": ["docker", "docker-system", "casaos"] },
                "container": { "type": "string", "description": "Nome ou id do container" }
            },
            "required": ["source", "container"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let text = |key: &str| input.get(key).and_then(Value::as_str).unwrap_or("").trim();
        match self
            .hub
            .container_processes(text("source"), text("container"))
            .await
        {
            Ok(processes) => ToolOutcome::ok(
                json!({ "container": text("container"), "processes": processes }),
                format!("{} processo(s) em {}", processes.len(), text("container")),
            ),
            Err(message) => ToolOutcome::err("INFRA_PROCESSES_FAILED", message.clone(), message),
        }
    }
}
