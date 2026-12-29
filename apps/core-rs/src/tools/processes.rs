use lumard_language::{tr, trf};
use std::os::unix::fs::MetadataExt;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::security::redaction::redact_command_line;
use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};

const LIST_DEFAULT: usize = 25;
const LIST_MAX: usize = 80;
const PROTECTED: [&str; 14] = [
    "systemd",
    "dbus-daemon",
    "dbus-broker",
    "xorg",
    "xwayland",
    "gnome-shell",
    "plasmashell",
    "kwin_wayland",
    "kwin_x11",
    "sway",
    "hyprland",
    "pipewire",
    "wireplumber",
    "sshd",
];

pub struct SystemProcessesTool;
pub struct SystemProcessKillTool;

#[derive(Debug, Clone, PartialEq)]
pub struct ProcessRow {
    pub pid: u32,
    pub cpu: String,
    pub memory: String,
    pub elapsed_seconds: u64,
    pub name: String,
    pub command: String,
}

pub fn parse_ps(output: &str) -> Vec<ProcessRow> {
    output
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let pid = parts.next()?.parse().ok()?;
            let cpu = parts.next()?.to_string();
            let memory = parts.next()?.to_string();
            let elapsed_seconds = parts.next()?.parse().ok()?;
            let name = parts.next()?.to_string();
            let command = redact_command_line(&parts.collect::<Vec<_>>().join(" "))
                .chars()
                .take(240)
                .collect();
            Some(ProcessRow {
                pid,
                cpu,
                memory,
                elapsed_seconds,
                name,
                command,
            })
        })
        .collect()
}

fn failure(code: &'static str, message: impl Into<String>) -> ToolOutcome {
    let message = message.into();
    ToolOutcome::err(code, message.clone(), message)
}

fn is_protected(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.contains("lumard") || PROTECTED.iter().any(|protected| lower == *protected)
}

/// Why this pid must not be signalled, or `None` when it may be: it has to
/// be the user's own process, still the one he saw (same name), and neither
/// Lumard itself nor the desktop session.
pub fn kill_refusal(pid: u32, expected_name: &str) -> Option<String> {
    if pid <= 1 || pid == std::process::id() {
        return Some(
            tr(
                "Esse processo não pode ser encerrado.",
                "That process cannot be ended.",
            )
            .to_string(),
        );
    }
    let proc_dir = format!("/proc/{pid}");
    let Ok(metadata) = std::fs::metadata(&proc_dir) else {
        return Some(trf!(
            "O processo {pid} não existe mais.",
            "Process {pid} no longer exists."
        ));
    };
    if metadata.uid() != unsafe { libc::getuid() } {
        return Some(
            tr(
                "Só processos do seu usuário podem ser encerrados.",
                "Only your user's processes can be ended.",
            )
            .to_string(),
        );
    }
    let name = std::fs::read_to_string(format!("{proc_dir}/comm"))
        .map(|value| value.trim().to_string())
        .unwrap_or_default();
    if !name.eq_ignore_ascii_case(expected_name.trim()) {
        return Some(trf!(
            "O PID {pid} agora é \"{name}\", não \"{}\": o processo mudou desde o pedido.",
            "PID {pid} is now \"{name}\", not \"{}\": the process changed since the request.",
            expected_name.trim()
        ));
    }
    if is_protected(&name) {
        return Some(trf!(
            "\"{name}\" é um processo protegido (sistema, sessão ou o próprio Lumard).",
            "\"{name}\" is a protected process (system, session or Lumard itself)."
        ));
    }
    None
}

#[async_trait]
impl LumardTool for SystemProcessesTool {
    fn name(&self) -> &'static str {
        "process.list"
    }

    fn description(&self) -> &'static str {
        tr("Lista os processos do usuário do usuário nesta máquina, ordenados por CPU ou memória, com PID, CPU, memória, tempo e comando (segredos removidos). Filtro opcional por nome.", "Lists the processes of the current user on this machine, ordered by CPU or memory, with PID, CPU, memory, time and command (secrets removed). Optional filter by name.")
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }

    fn timeout_ms(&self) -> u64 {
        8_000
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "sortBy": { "type": "string", "enum": ["cpu", "memory"] },
                "name": { "type": "string", "maxLength": 80, "description": tr("trecho do nome do processo", "part of the process name") },
                "limit": { "type": "integer", "minimum": 1, "maximum": LIST_MAX }
            },
            "additionalProperties": false
        })
    }

    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let sort = match input.get("sortBy").and_then(Value::as_str) {
            Some("memory") => "-pmem",
            _ => "-pcpu",
        };
        let limit = input
            .get("limit")
            .and_then(Value::as_u64)
            .map(|value| value as usize)
            .unwrap_or(LIST_DEFAULT)
            .clamp(1, LIST_MAX);
        let filter = input
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let uid = unsafe { libc::getuid() }.to_string();
        let output = tokio::time::timeout(
            std::time::Duration::from_secs(6),
            tokio::process::Command::new("ps")
                .args([
                    "-u",
                    &uid,
                    "-o",
                    "pid=,pcpu=,pmem=,etimes=,comm=,args=",
                    "--sort",
                    sort,
                ])
                .output(),
        )
        .await;
        let Ok(Ok(output)) = output else {
            return failure(
                "PROCESSES_FAILED",
                tr(
                    "Não consegui listar os processos.",
                    "Could not list the processes.",
                ),
            );
        };
        let rows: Vec<ProcessRow> = parse_ps(&String::from_utf8_lossy(&output.stdout))
            .into_iter()
            .filter(|row| {
                filter.is_empty()
                    || row.name.to_lowercase().contains(&filter)
                    || row.command.to_lowercase().contains(&filter)
            })
            .collect();
        let total = rows.len();
        let shown: Vec<Value> = rows
            .into_iter()
            .take(limit)
            .map(|row| {
                json!({
                    "pid": row.pid,
                    "name": row.name,
                    "cpuPercent": row.cpu,
                    "memoryPercent": row.memory,
                    "elapsedSeconds": row.elapsed_seconds,
                    "command": row.command,
                })
            })
            .collect();
        ToolOutcome::ok(
            json!({ "processes": shown, "total": total }),
            trf!(
                "{} de {total} processo(s)",
                "{} of {total} process(es)",
                shown.len()
            ),
        )
    }
}

#[async_trait]
impl LumardTool for SystemProcessKillTool {
    fn name(&self) -> &'static str {
        "process.kill"
    }

    fn description(&self) -> &'static str {
        tr("Encerra um processo do usuário do usuário (SIGTERM por padrão; kill só se ele não encerrar). Informe pid e o nome exato visto em process.list. Nunca encerra processos de sistema, da sessão gráfica nem o Lumard. Ação perigosa: o usuário digita o nome da ferramenta para confirmar.", "Ends a process of the current user (SIGTERM by default; kill only if it does not end). Give the pid and the exact name seen in process.list. Never ends system processes, graphical session processes or Lumard. Dangerous action: the user types the tool name to confirm.")
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Dangerous
    }

    fn timeout_ms(&self) -> u64 {
        8_000
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "pid": { "type": "integer", "minimum": 2 },
                "name": { "type": "string", "maxLength": 80, "description": tr("nome do processo como em process.list", "process name as in process.list") },
                "signal": { "type": "string", "enum": ["term", "kill"] }
            },
            "required": ["pid", "name"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let Some(pid) = input
            .get("pid")
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
        else {
            return failure("INVALID_INPUT", tr("pid inválido.", "invalid pid."));
        };
        let name = input.get("name").and_then(Value::as_str).unwrap_or("");
        if let Some(reason) = kill_refusal(pid, name) {
            return failure("PROCESS_KILL_REFUSED", reason);
        }
        let (signal, label) = match input.get("signal").and_then(Value::as_str) {
            Some("kill") => (libc::SIGKILL, "SIGKILL"),
            _ => (libc::SIGTERM, "SIGTERM"),
        };
        let result = unsafe { libc::kill(pid as libc::pid_t, signal) };
        if result == 0 {
            ToolOutcome::ok(
                json!({ "pid": pid, "name": name, "signal": label }),
                trf!(
                    "{label} enviado a {name} (PID {pid})",
                    "{label} sent to {name} (PID {pid})"
                ),
            )
        } else {
            failure(
                "PROCESS_KILL_FAILED",
                tr(
                    "O sistema recusou o sinal.",
                    "The system refused the signal.",
                ),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ps_rows_and_redacts_the_command() {
        let output =
            "  4242  12.5  1.0   300 node node server.js --token=abc123secret\n  bad line\n";
        let rows = parse_ps(output);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].pid, 4242);
        assert_eq!(rows[0].name, "node");
        assert!(!rows[0].command.contains("abc123secret"));
    }

    #[test]
    fn refuses_init_self_missing_and_protected_processes() {
        assert!(kill_refusal(1, "systemd").is_some());
        assert!(kill_refusal(std::process::id(), "x").is_some());
        assert!(kill_refusal(4_194_000, "ghost").is_some());
        assert!(is_protected("lumard-core"));
        assert!(is_protected("Hyprland"));
        assert!(!is_protected("node"));
    }

    #[test]
    fn a_renamed_process_is_not_killed() {
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let pid = child.id();
        // spawn() can return before the kernel has renamed the new process.
        for _ in 0..100 {
            let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
            if name.trim() == "sleep" {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(kill_refusal(pid, "other").unwrap().contains("mudou"));
        assert!(kill_refusal(pid, "sleep").is_none());
        let _ = child.kill();
        let _ = child.wait();
    }
}
