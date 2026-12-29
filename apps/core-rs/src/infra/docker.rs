use lumard_language::{tr, trf};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;
use tokio::process::Command;

use super::{
    ContainerAction, ContainerProcess, InfraContainer, InfraHost, InfraProvider, InfraSource,
};
use crate::tools::system_status::{cpu_cores, load_average, memory_bytes, uptime_seconds};

const DOCKER_LIST_TIMEOUT: Duration = Duration::from_secs(4);
const DOCKER_STATS_TIMEOUT: Duration = Duration::from_secs(6);
const DOCKER_STATS_TTL: Duration = Duration::from_secs(15);
const DOCKER_ACTION_TIMEOUT: Duration = Duration::from_secs(40);

pub(super) fn parse_docker_top(output: &str) -> Vec<ContainerProcess> {
    output
        .lines()
        .skip(1)
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let pid = parts.next()?.to_string();
            let user = parts.next()?.to_string();
            let cpu_percent = parts.next()?.to_string();
            let memory_percent = parts.next()?.to_string();
            let elapsed = parts.next()?.to_string();
            let command = parts.collect::<Vec<_>>().join(" ");
            Some(ContainerProcess {
                pid,
                user,
                cpu_percent,
                memory_percent,
                elapsed,
                command: crate::security::redaction::redact_command_line(&command)
                    .chars()
                    .take(300)
                    .collect(),
            })
        })
        .collect()
}

const SYSTEM_DOCKER_SOCKET: &str = "unix:///var/run/docker.sock";

type StatsCache = std::sync::Mutex<Option<(std::time::Instant, Vec<(String, f64, u64)>)>>;

pub struct DockerProvider {
    id: &'static str,
    label: &'static str,
    host: Option<&'static str>,
    stats: StatsCache,
}

impl DockerProvider {
    pub fn current() -> Self {
        DockerProvider {
            id: "docker",
            label: tr("Docker local", "Local Docker"),
            host: None,
            stats: StatsCache::default(),
        }
    }

    pub fn system() -> Self {
        DockerProvider {
            id: "docker-system",
            label: tr("Docker do sistema", "System Docker"),
            host: Some(SYSTEM_DOCKER_SOCKET),
            stats: StatsCache::default(),
        }
    }
}

pub(super) fn normalize_state(state: &str) -> &'static str {
    match state {
        "running" => "running",
        "exited" | "created" | "dead" => "stopped",
        "paused" => "paused",
        "restarting" => "restarting",
        _ => "unknown",
    }
}

pub(super) fn parse_docker_ps(output: &str) -> Vec<InfraContainer> {
    output
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .map(|row| {
            let text = |key: &str| {
                row.get(key)
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()
            };
            InfraContainer {
                id: text("ID"),
                name: text("Names"),
                image: text("Image"),
                state: normalize_state(&text("State")).to_string(),
                status: text("Status"),
                cpu_percent: None,
                memory_bytes: None,
                ports: text("Ports")
                    .split(',')
                    .map(|port| port.trim().to_string())
                    .filter(|port| !port.is_empty())
                    .collect(),
                controllable: true,
            }
        })
        .filter(|container| !container.id.is_empty())
        .collect()
}

pub(super) fn parse_size(value: &str) -> Option<u64> {
    let value = value.trim();
    let split = value.find(|character: char| !(character.is_ascii_digit() || character == '.'))?;
    let amount: f64 = value[..split].parse().ok()?;
    let factor = match value[split..].trim() {
        "B" => 1.0,
        "kB" | "KB" => 1_000.0,
        "KiB" => 1_024.0,
        "MB" => 1_000_000.0,
        "MiB" => 1_048_576.0,
        "GB" => 1_000_000_000.0,
        "GiB" => 1_073_741_824.0,
        _ => return None,
    };
    Some((amount * factor) as u64)
}

pub(super) fn parse_docker_stats(output: &str) -> Vec<(String, f64, u64)> {
    output
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter_map(|row| {
            let id = row.get("ID")?.as_str()?.to_string();
            let cpu = row
                .get("CPUPerc")?
                .as_str()?
                .trim_end_matches('%')
                .parse::<f64>()
                .ok()?;
            let memory = parse_size(row.get("MemUsage")?.as_str()?.split('/').next()?)?;
            Some((id, cpu, memory))
        })
        .collect()
}

pub(super) fn merge_stats(containers: &mut [InfraContainer], stats: &[(String, f64, u64)]) {
    for container in containers {
        let found = stats.iter().find(|(id, _, _)| {
            container.id.starts_with(id.as_str()) || id.starts_with(&container.id)
        });
        if let Some((_, cpu, memory)) = found {
            container.cpu_percent = Some(*cpu);
            container.memory_bytes = Some(*memory);
        }
    }
}

pub(super) fn parse_net_dev(content: &str) -> (u64, u64) {
    content
        .lines()
        .skip(2)
        .filter_map(|line| {
            let (name, counters) = line.split_once(':')?;
            if name.trim() == "lo" {
                return None;
            }
            let fields: Vec<u64> = counters
                .split_whitespace()
                .filter_map(|field| field.parse().ok())
                .collect();
            Some((*fields.first()?, *fields.get(8)?))
        })
        .fold((0, 0), |(rx, tx), (line_rx, line_tx)| {
            (rx + line_rx, tx + line_tx)
        })
}

pub(super) fn parse_df(output: &str) -> Option<(u64, u64)> {
    let line = output.lines().nth(1)?;
    let mut fields = line.split_whitespace();
    let total = fields.next()?.parse().ok()?;
    let used = fields.next()?.parse().ok()?;
    Some((used, total))
}

async fn local_disk() -> Option<(u64, u64)> {
    let output = Command::new("df")
        .args(["-B1", "--output=size,used", "/"])
        .output()
        .await
        .ok()?;
    parse_df(&String::from_utf8_lossy(&output.stdout))
}

async fn local_host() -> InfraHost {
    let (free_bytes, total_bytes) = memory_bytes().await;
    let disk = local_disk().await;
    let net = tokio::fs::read_to_string("/proc/net/dev")
        .await
        .ok()
        .map(|content| parse_net_dev(&content));
    InfraHost {
        cpu_percent: load_average()
            .await
            .map(|(load1, _, _)| (f64::from(load1) / cpu_cores() as f64 * 100.0).clamp(0.0, 100.0)),
        temperature_celsius: None,
        memory_used_bytes: total_bytes.saturating_sub(free_bytes),
        memory_total_bytes: total_bytes,
        disk_used_bytes: disk.map(|(used, _)| used),
        disk_total_bytes: disk.map(|(_, total)| total),
        net_rx_bytes: net.map(|(rx, _)| rx),
        net_tx_bytes: net.map(|(_, tx)| tx),
        uptime_seconds: Some(uptime_seconds().await),
    }
}

async fn run_docker(
    host: Option<&str>,
    args: &[&str],
    timeout: Duration,
) -> Result<String, String> {
    let mut command = Command::new("docker");
    if let Some(host) = host {
        command.args(["-H", host]);
    }
    let output = tokio::time::timeout(timeout, command.args(args).output())
        .await
        .map_err(|_| {
            tr(
                "O Docker não respondeu no tempo limite.",
                "Docker did not answer within the time limit.",
            )
            .to_string()
        })?
        .map_err(|_| {
            tr(
                "Docker indisponível nesta máquina.",
                "Docker is not available on this machine.",
            )
            .to_string()
        })?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(stderr
            .lines()
            .next()
            .unwrap_or(tr(
                "O Docker recusou o comando.",
                "Docker refused the command.",
            ))
            .to_string())
    }
}

pub(super) fn valid_container_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && !value.starts_with(['-', '.'])
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | '-')
        })
}

impl DockerProvider {
    /// `docker stats` samples every container for about a second of CPU, so
    /// the 5-second refresh of the Infra tab reuses the last sample for 15 s.
    async fn cached_stats(&self) -> Vec<(String, f64, u64)> {
        if let Some((at, stats)) = self.stats.lock().expect("stats mutex poisoned").as_ref() {
            if at.elapsed() < DOCKER_STATS_TTL {
                return stats.clone();
            }
        }
        let fresh = run_docker(
            self.host,
            &["stats", "--no-stream", "--format", "{{json .}}"],
            DOCKER_STATS_TIMEOUT,
        )
        .await
        .map(|output| parse_docker_stats(&output))
        .unwrap_or_default();
        if !fresh.is_empty() {
            *self.stats.lock().expect("stats mutex poisoned") =
                Some((std::time::Instant::now(), fresh.clone()));
        }
        fresh
    }
}

#[async_trait]
impl InfraProvider for DockerProvider {
    fn id(&self) -> &'static str {
        self.id
    }

    fn label(&self) -> &'static str {
        self.label
    }

    async fn snapshot(&self) -> Result<InfraSource, String> {
        let (listing, stats, host) = tokio::join!(
            run_docker(
                self.host,
                &["ps", "-a", "--format", "{{json .}}"],
                DOCKER_LIST_TIMEOUT
            ),
            self.cached_stats(),
            local_host()
        );
        let mut containers = parse_docker_ps(&listing?);
        merge_stats(&mut containers, &stats);
        Ok(InfraSource {
            id: self.id().to_string(),
            label: self.label().to_string(),
            online: true,
            error: None,
            host: Some(host),
            containers,
        })
    }

    async fn container_action(
        &self,
        container_id: &str,
        action: ContainerAction,
    ) -> Result<String, String> {
        if !valid_container_id(container_id) {
            return Err(tr(
                "Identificador de container inválido.",
                "Invalid container identifier.",
            )
            .to_string());
        }
        let listing = run_docker(
            self.host,
            &["ps", "-a", "--format", "{{json .}}"],
            DOCKER_LIST_TIMEOUT,
        )
        .await?;
        let container = parse_docker_ps(&listing)
            .into_iter()
            .find(|container| container.id == container_id || container.name == container_id)
            .ok_or_else(|| {
                trf!(
                    "Container {container_id} não existe em {}.",
                    "Container {container_id} does not exist in {}.",
                    self.label
                )
            })?;
        run_docker(
            self.host,
            &[action.docker_verb(), &container.id],
            DOCKER_ACTION_TIMEOUT,
        )
        .await?;
        Ok(container.name)
    }

    async fn container_processes(
        &self,
        container_id: &str,
    ) -> Result<Vec<ContainerProcess>, String> {
        if !valid_container_id(container_id) {
            return Err(tr(
                "Identificador de container inválido.",
                "Invalid container identifier.",
            )
            .to_string());
        }
        let output = run_docker(
            self.host,
            &["top", container_id, "-eo", "pid,user,pcpu,pmem,etime,args"],
            DOCKER_LIST_TIMEOUT,
        )
        .await?;
        Ok(parse_docker_top(&output))
    }
}
