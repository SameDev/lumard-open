use async_trait::async_trait;
use lumard_language::tr;
use serde_json::json;
use tokio::process::Command;

use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};

pub struct SystemGetStatusTool;

/// Mirrors os.release() on Linux (`uname -r`) since std doesn't expose it directly.
pub(crate) async fn kernel_release() -> String {
    Command::new("uname")
        .arg("-r")
        .output()
        .await
        .ok()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

pub(crate) async fn uptime_seconds() -> u64 {
    tokio::fs::read_to_string("/proc/uptime")
        .await
        .ok()
        .and_then(|contents| contents.split_whitespace().next().map(str::to_string))
        .and_then(|first| first.parse::<f64>().ok())
        .map(|value| value as u64)
        .unwrap_or(0)
}

pub(crate) async fn memory_bytes() -> (u64, u64) {
    let Ok(contents) = tokio::fs::read_to_string("/proc/meminfo").await else {
        return (0, 0);
    };
    let mut total_kb = 0u64;
    let mut available_kb = 0u64;
    for line in contents.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest
                .trim()
                .trim_end_matches(" kB")
                .trim()
                .parse()
                .unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            available_kb = rest
                .trim()
                .trim_end_matches(" kB")
                .trim()
                .parse()
                .unwrap_or(0);
        }
    }
    (available_kb * 1024, total_kb * 1024)
}

pub(crate) async fn load_average() -> Option<(f32, f32, f32)> {
    let contents = tokio::fs::read_to_string("/proc/loadavg").await.ok()?;
    let mut parts = contents.split_whitespace();
    let l1 = parts.next()?.parse::<f32>().ok()?;
    let l5 = parts.next()?.parse::<f32>().ok()?;
    let l15 = parts.next()?.parse::<f32>().ok()?;
    Some((l1, l5, l15))
}

pub(crate) fn cpu_cores() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
}

pub(crate) async fn docker_containers() -> Vec<String> {
    let output = tokio::time::timeout(
        std::time::Duration::from_millis(1500),
        Command::new("docker")
            .args(["ps", "--format", "{{.Names}}"])
            .output(),
    )
    .await;
    match output {
        Ok(Ok(out)) if out.status.success() => String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

#[async_trait]
impl LumardTool for SystemGetStatusTool {
    fn name(&self) -> &'static str {
        "system.get_status"
    }
    fn description(&self) -> &'static str {
        tr(
            "Consulta informações básicas da máquina local.",
            "Checks basic information about the local machine.",
        )
    }
    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }
    fn timeout_ms(&self) -> u64 {
        1_500
    }

    async fn execute(&self, _ctx: &ToolContext, _input: serde_json::Value) -> ToolOutcome {
        let (free_bytes, total_bytes) = memory_bytes().await;
        let load = load_average().await;
        let docker = docker_containers().await;
        let data = json!({
            "platform": std::env::consts::OS,
            "release": kernel_release().await,
            "runtime": format!("lumard-core-rs {}", env!("CARGO_PKG_VERSION")),
            "uptimeSeconds": uptime_seconds().await,
            "cpuCores": cpu_cores(),
            "cpuLoad": load.map(|(l1, l5, l15)| json!({ "load1m": l1, "load5m": l5, "load15m": l15 })),
            "memory": { "freeBytes": free_bytes, "totalBytes": total_bytes },
            "dockerContainers": docker,
        });
        ToolOutcome::ok(
            data,
            tr("Status da máquina consultado", "Machine status checked"),
        )
    }
}
