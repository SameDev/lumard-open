use async_trait::async_trait;
use lumard_language::tr;

use super::{ContainerAction, InfraContainer, InfraHost, InfraProvider, InfraSource};

pub struct MockProvider;

#[async_trait]
impl InfraProvider for MockProvider {
    fn id(&self) -> &'static str {
        "docker"
    }

    fn label(&self) -> &'static str {
        tr("Docker local (simulado)", "Local Docker (simulated)")
    }

    async fn snapshot(&self) -> Result<InfraSource, String> {
        let container = |id: &str, name: &str, state: &str, cpu: f64| InfraContainer {
            id: id.to_string(),
            name: name.to_string(),
            image: format!("{name}:latest"),
            state: state.to_string(),
            status: if state == "running" {
                "Up 3 hours".to_string()
            } else {
                "Exited (0) 2 days ago".to_string()
            },
            cpu_percent: (state == "running").then_some(cpu),
            memory_bytes: (state == "running").then_some(256 * 1_048_576),
            ports: vec!["8080->80/tcp".to_string()],
            controllable: true,
        };
        Ok(InfraSource {
            id: self.id().to_string(),
            label: self.label().to_string(),
            online: true,
            error: None,
            host: Some(InfraHost {
                cpu_percent: Some(23.0),
                temperature_celsius: Some(47.0),
                memory_used_bytes: 12 * 1_073_741_824,
                memory_total_bytes: 32 * 1_073_741_824,
                disk_used_bytes: Some(400 * 1_073_741_824),
                disk_total_bytes: Some(1_000 * 1_073_741_824),
                net_rx_bytes: Some(1_000_000),
                net_tx_bytes: Some(500_000),
                uptime_seconds: Some(86_400),
            }),
            containers: vec![
                container("aaa111", "postgres", "running", 1.5),
                container("bbb222", "minio", "running", 0.4),
                container("ccc333", "redis", "stopped", 0.0),
            ],
        })
    }

    async fn container_action(
        &self,
        container_id: &str,
        _action: ContainerAction,
    ) -> Result<String, String> {
        Ok(container_id.to_string())
    }
}
