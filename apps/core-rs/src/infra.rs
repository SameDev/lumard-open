mod casaos;
mod docker;
mod merge;
mod mock;
#[cfg(test)]
mod tests;

use lumard_language::{tr, trf};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use futures_util::future::join_all;
use serde::Serialize;

use self::casaos::CasaOsProvider;
use self::docker::DockerProvider;
use self::merge::{drop_duplicate_daemons, merge_casaos_with_system_docker};
use self::mock::MockProvider;
use crate::config::Config;
use crate::util::now;

const SOURCE_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InfraContainer {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
    pub cpu_percent: Option<f64>,
    pub memory_bytes: Option<u64>,
    pub ports: Vec<String>,
    pub controllable: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InfraHost {
    pub cpu_percent: Option<f64>,
    pub temperature_celsius: Option<f64>,
    pub memory_used_bytes: u64,
    pub memory_total_bytes: u64,
    pub disk_used_bytes: Option<u64>,
    pub disk_total_bytes: Option<u64>,
    pub net_rx_bytes: Option<u64>,
    pub net_tx_bytes: Option<u64>,
    pub uptime_seconds: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InfraSource {
    pub id: String,
    pub label: String,
    pub online: bool,
    pub error: Option<String>,
    pub host: Option<InfraHost>,
    pub containers: Vec<InfraContainer>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InfraSnapshot {
    pub sources: Vec<InfraSource>,
    pub generated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerAction {
    Start,
    Stop,
    Restart,
    Remove,
}

impl ContainerAction {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "start" => Some(Self::Start),
            "stop" => Some(Self::Stop),
            "restart" => Some(Self::Restart),
            "remove" => Some(Self::Remove),
            _ => None,
        }
    }

    pub fn verb(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
            Self::Remove => "remove",
        }
    }

    /// `docker rm` never gets `-f` or `-v`: a running container must be
    /// stopped first and its volumes are left alone.
    pub(super) fn docker_verb(self) -> &'static str {
        match self {
            Self::Remove => "rm",
            other => other.verb(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContainerProcess {
    pub pid: String,
    pub user: String,
    pub cpu_percent: String,
    pub memory_percent: String,
    pub elapsed: String,
    pub command: String,
}

#[async_trait]
pub trait InfraProvider: Send + Sync {
    fn id(&self) -> &'static str;
    fn label(&self) -> &'static str;
    async fn snapshot(&self) -> Result<InfraSource, String>;
    async fn container_action(
        &self,
        container_id: &str,
        action: ContainerAction,
    ) -> Result<String, String>;
    async fn container_processes(
        &self,
        _container_id: &str,
    ) -> Result<Vec<ContainerProcess>, String> {
        Err(tr(
            "Esta fonte não lista processos de containers.",
            "This source does not list container processes.",
        )
        .to_string())
    }
}

#[derive(Clone)]
pub struct InfraHub {
    providers: Vec<Arc<dyn InfraProvider>>,
}

impl InfraHub {
    pub fn disabled() -> Self {
        InfraHub {
            providers: Vec::new(),
        }
    }

    pub fn with_providers(providers: Vec<Arc<dyn InfraProvider>>) -> Self {
        InfraHub { providers }
    }

    pub fn from_config(config: &Config) -> Self {
        if config.infra_mock {
            return Self::with_providers(vec![Arc::new(MockProvider)]);
        }
        let mut providers: Vec<Arc<dyn InfraProvider>> = vec![Arc::new(DockerProvider::current())];
        if std::path::Path::new("/var/run/docker.sock").exists() {
            providers.push(Arc::new(DockerProvider::system()));
        }
        let casaos = CasaOsProvider::from_config(config);
        if casaos.configured() {
            providers.push(Arc::new(casaos));
        }
        Self::with_providers(providers)
    }

    pub async fn snapshot(&self) -> InfraSnapshot {
        let sources = join_all(self.providers.iter().map(|provider| async move {
            let result = tokio::time::timeout(SOURCE_TIMEOUT, provider.snapshot()).await;
            match result {
                Ok(Ok(source)) => source,
                Ok(Err(error)) => offline(provider.as_ref(), error),
                Err(_) => offline(
                    provider.as_ref(),
                    tr(
                        "Sem resposta no tempo limite.",
                        "No answer within the time limit.",
                    )
                    .to_string(),
                ),
            }
        }))
        .await;
        InfraSnapshot {
            sources: drop_duplicate_daemons(sources),
            generated_at: now(),
        }
    }

    /// What the app and the agent see: when CasaOS and the system Docker are
    /// both up they are the same machine, so CasaOS gets the daemon's
    /// containers (with their controls) and keeps its own host numbers.
    pub async fn merged_snapshot(&self) -> InfraSnapshot {
        let mut snapshot = self.snapshot().await;
        snapshot.sources = merge_casaos_with_system_docker(snapshot.sources);
        snapshot
    }

    fn provider_for(&self, source_id: &str) -> Result<&Arc<dyn InfraProvider>, String> {
        let source_id = if source_id == "casaos"
            && self
                .providers
                .iter()
                .any(|provider| provider.id() == "docker-system")
        {
            "docker-system"
        } else {
            source_id
        };
        self.providers
            .iter()
            .find(|provider| provider.id() == source_id)
            .ok_or_else(|| {
                trf!(
                    "Fonte de infraestrutura desconhecida: {source_id}.",
                    "Unknown infrastructure source: {source_id}."
                )
            })
    }

    pub async fn container_action(
        &self,
        source_id: &str,
        container_id: &str,
        action: ContainerAction,
    ) -> Result<String, String> {
        self.provider_for(source_id)?
            .container_action(container_id, action)
            .await
    }

    pub async fn container_processes(
        &self,
        source_id: &str,
        container_id: &str,
    ) -> Result<Vec<ContainerProcess>, String> {
        self.provider_for(source_id)?
            .container_processes(container_id)
            .await
    }
}

fn offline(provider: &dyn InfraProvider, error: String) -> InfraSource {
    InfraSource {
        id: provider.id().to_string(),
        label: provider.label().to_string(),
        online: false,
        error: Some(error),
        host: None,
        containers: Vec::new(),
    }
}
