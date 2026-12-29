use lumard_language::{tr, trf};
use std::io::IsTerminal;

use serde_json::Value;

fn color_enabled(stream_is_terminal: bool) -> bool {
    stream_is_terminal && std::env::var_os("NO_COLOR").is_none()
}

pub fn dim(text: &str) -> String {
    if color_enabled(std::io::stdout().is_terminal()) {
        format!("\x1b[2m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

pub fn bold(text: &str) -> String {
    if color_enabled(std::io::stdout().is_terminal()) {
        format!("\x1b[1m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

pub fn short_id(id: &str) -> &str {
    &id[..id.len().min(8)]
}

pub fn decimal(value: f64) -> String {
    format!("{value:.1}").replace('.', tr(",", "."))
}

pub fn bytes(value: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if value < 1024 {
        return format!("{value} B");
    }
    let mut amount = value as f64;
    let mut unit = 0;
    while amount >= 1024.0 && unit < UNITS.len() {
        amount /= 1024.0;
        unit += 1;
    }
    format!("{} {}", decimal(amount), UNITS[unit - 1])
}

fn number(value: &Value, key: &str) -> Option<f64> {
    value.get(key).and_then(Value::as_f64)
}

pub fn host_line(host: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(cpu) = number(host, "cpuPercent") {
        parts.push(format!("CPU {}%", cpu.round()));
    }
    let (used, total) = (
        number(host, "memoryUsedBytes"),
        number(host, "memoryTotalBytes"),
    );
    if let (Some(used), Some(total)) = (used, total) {
        if total > 0.0 {
            parts.push(trf!(
                "RAM {} de {}",
                "RAM {} of {}",
                bytes(used as u64),
                bytes(total as u64)
            ));
        }
    }
    let (used, total) = (
        number(host, "diskUsedBytes"),
        number(host, "diskTotalBytes"),
    );
    if let (Some(used), Some(total)) = (used, total) {
        if total > 0.0 {
            parts.push(trf!(
                "disco {} de {}",
                "disk {} of {}",
                bytes(used as u64),
                bytes(total as u64)
            ));
        }
    }
    if let Some(temperature) = number(host, "temperatureCelsius") {
        parts.push(format!("{}°C", temperature.round()));
    }
    parts.join(" · ")
}

pub fn infra(snapshot: &Value) -> String {
    let mut out = String::new();
    for source in snapshot
        .get("sources")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let label = source.get("label").and_then(Value::as_str).unwrap_or("?");
        if source.get("online") != Some(&Value::Bool(true)) {
            let error = source
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or(tr("sem resposta", "no answer"));
            out.push_str(&format!("{} {label}: offline ({error})\n\n", bold("✗")));
            continue;
        }
        let containers: Vec<&Value> = source
            .get("containers")
            .and_then(Value::as_array)
            .map(|items| items.iter().collect())
            .unwrap_or_default();
        let running: Vec<&&Value> = containers
            .iter()
            .filter(|container| container.get("state").and_then(Value::as_str) == Some("running"))
            .collect();
        out.push_str(&trf!(
            "{} {label}  ({} de {} rodando)\n",
            "{} {label}  ({} of {} running)\n",
            bold("●"),
            running.len(),
            containers.len()
        ));
        if let Some(host) = source.get("host").filter(|host| !host.is_null()) {
            let line = host_line(host);
            if !line.is_empty() {
                out.push_str(&format!("  {}\n", dim(&line)));
            }
        }
        for container in running {
            let name = container.get("name").and_then(Value::as_str).unwrap_or("?");
            let cpu = number(container, "cpuPercent")
                .map_or("—".to_string(), |cpu| format!("{}%", decimal(cpu)));
            let memory = number(container, "memoryBytes")
                .map_or("—".to_string(), |memory| bytes(memory as u64));
            out.push_str(&format!("  {name:<38} {cpu:>7} {memory:>10}\n"));
        }
        out.push('\n');
    }
    out.trim_end().to_string() + "\n"
}

pub fn pending(confirmations: &Value) -> String {
    let rows: Vec<String> = confirmations
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item.get("status").and_then(Value::as_str) == Some("pending"))
        .map(|item| {
            let id = item.get("id").and_then(Value::as_str).unwrap_or("?");
            let risk = item.get("risk").and_then(Value::as_str).unwrap_or("?");
            let description = item
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("");
            let sensitive = if risk == "dangerous" {
                tr(
                    "  [sensível: exige o nome da ferramenta]",
                    "  [sensitive: requires the tool name]",
                )
            } else {
                ""
            };
            format!("{}  {description}{sensitive}", bold(short_id(id)))
        })
        .collect();
    if rows.is_empty() {
        tr("Nada esperando seu GO.\n", "Nothing waiting for your GO.\n").to_string()
    } else {
        rows.join("\n") + "\n"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn formats_sizes_with_decimal_commas() {
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(1536), "1,5 KB");
        assert_eq!(bytes(5 * 1024 * 1024 * 1024), "5,0 GB");
    }

    #[test]
    fn summarizes_hosts_and_running_containers() {
        let snapshot = json!({ "sources": [
            { "label": "CasaOS", "online": true,
              "host": { "cpuPercent": 40.4, "memoryUsedBytes": 1073741824u64, "memoryTotalBytes": 2147483648u64, "temperatureCelsius": 48.0 },
              "containers": [
                { "name": "syncthing", "state": "running", "cpuPercent": 0.5, "memoryBytes": 52428800u64 },
                { "name": "vigia", "state": "stopped" } ] },
            { "label": "Docker local", "online": false, "error": "indisponível", "containers": [] } ] });
        let text = infra(&snapshot);
        assert!(text.contains("CasaOS  (1 de 2 rodando)"));
        assert!(text.contains("CPU 40% · RAM 1,0 GB de 2,0 GB · 48°C"));
        assert!(text.contains("syncthing"));
        assert!(!text.contains("vigia"));
        assert!(text.contains("Docker local: offline (indisponível)"));
    }

    #[test]
    fn lists_only_pending_confirmations_with_short_ids() {
        let confirmations = json!([
            { "id": "1234567890", "status": "pending", "risk": "write", "description": "Parar o container x" },
            { "id": "zzzzzzzzzz", "status": "confirmed", "risk": "write", "description": "feito" },
            { "id": "abcdefghij", "status": "pending", "risk": "dangerous", "description": "Apagar" } ]);
        let text = pending(&confirmations);
        assert!(text.contains("12345678"));
        assert!(text.contains("Parar o container x"));
        assert!(text.contains("abcdefgh"));
        assert!(text.contains("Apagar"));
        assert!(text.contains("[sensível: exige o nome da ferramenta]"));
        assert!(!text.contains("feito"));
        assert_eq!(pending(&json!([])), "Nada esperando seu GO.\n");
    }
}
