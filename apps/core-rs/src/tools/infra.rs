use async_trait::async_trait;
use lumard_language::{tr, trf};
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
        tr("Lista os containers (Docker local e CasaOS) com estado, CPU e memória, mais CPU, RAM, disco e rede de cada máquina.", "Lists the containers (local Docker and CasaOS) with state, CPU and memory, plus CPU, RAM, disk and network of each machine.")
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
            trf!(
                "{running} de {total} containers em execução",
                "{running} of {total} containers running"
            ),
        )
    }
}

#[async_trait]
impl LumardTool for InfraContainerActionTool {
    fn name(&self) -> &'static str {
        "infra.container_action"
    }

    fn description(&self) -> &'static str {
        tr("Inicia, para ou reinicia um container do Docker (local ou do sistema, onde rodam os apps do CasaOS; source casaos age no Docker do sistema). Exige confirmação (GO).", "Starts, stops or restarts a Docker container (local or system, where the CasaOS apps run; source casaos acts on the system Docker). Requires confirmation (GO).")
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
                "container": { "type": "string", "description": tr("Nome ou id do container", "Container name or id") },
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
                tr(
                    "action deve ser start, stop ou restart",
                    "action must be start, stop or restart",
                ),
                tr("Ação de container inválida", "Invalid container action"),
            );
        };
        match self
            .hub
            .container_action(text("source"), text("container"), action)
            .await
        {
            Ok(name) => ToolOutcome::ok(
                json!({ "container": name, "action": action.verb() }),
                trf!(
                    "Container {name}: {} concluído",
                    "Container {name}: {} done",
                    action.verb()
                ),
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
        tr("Exclui um container do Docker que já está parado (docker rm, sem -f e sem apagar volumes). Ação perigosa: o usuário precisa digitar o nome da ferramenta para confirmar. Se estiver rodando, pare antes com infra.container_action.", "Deletes a Docker container that is already stopped (docker rm, without -f and without deleting volumes). Dangerous action: the user has to type the tool name to confirm. If it is running, stop it first with infra.container_action.")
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
                "container": { "type": "string", "description": tr("Nome ou id do container", "Container name or id") }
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
                trf!("Container {name} excluído", "Container {name} deleted"),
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
        tr("Lista os processos que rodam dentro de um container (PID, usuário, CPU, memória, tempo, comando).", "Lists the processes running inside a container (PID, user, CPU, memory, time, command).")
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
                "container": { "type": "string", "description": tr("Nome ou id do container", "Container name or id") }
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
                trf!(
                    "{} processo(s) em {}",
                    "{} process(es) in {}",
                    processes.len(),
                    text("container")
                ),
            ),
            Err(message) => ToolOutcome::err("INFRA_PROCESSES_FAILED", message.clone(), message),
        }
    }
}
