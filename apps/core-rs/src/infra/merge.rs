use super::{InfraHost, InfraSource};

pub(super) fn merge_casaos_with_system_docker(sources: Vec<InfraSource>) -> Vec<InfraSource> {
    let online = |sources: &[InfraSource], id: &str| {
        sources
            .iter()
            .position(|source| source.id == id && source.online)
    };
    let (Some(casaos), Some(system)) = (
        online(&sources, "casaos"),
        online(&sources, "docker-system"),
    ) else {
        return sources;
    };
    let (casaos_host, system_host) = (sources[casaos].host.clone(), sources[system].host.clone());
    let host = match (casaos_host, system_host) {
        (Some(casaos), Some(system)) => Some(InfraHost {
            cpu_percent: casaos.cpu_percent.or(system.cpu_percent),
            temperature_celsius: casaos.temperature_celsius.or(system.temperature_celsius),
            memory_used_bytes: if casaos.memory_total_bytes > 0 {
                casaos.memory_used_bytes
            } else {
                system.memory_used_bytes
            },
            memory_total_bytes: if casaos.memory_total_bytes > 0 {
                casaos.memory_total_bytes
            } else {
                system.memory_total_bytes
            },
            disk_used_bytes: casaos.disk_used_bytes.or(system.disk_used_bytes),
            disk_total_bytes: casaos.disk_total_bytes.or(system.disk_total_bytes),
            net_rx_bytes: casaos.net_rx_bytes.or(system.net_rx_bytes),
            net_tx_bytes: casaos.net_tx_bytes.or(system.net_tx_bytes),
            uptime_seconds: casaos.uptime_seconds.or(system.uptime_seconds),
        }),
        (host, None) | (None, host) => host,
    };
    let containers = sources[system].containers.clone();
    sources
        .into_iter()
        .enumerate()
        .filter(|(index, _)| *index != system)
        .map(|(index, mut source)| {
            if index == casaos {
                source.host = host.clone();
                source.containers = containers.clone();
            }
            source
        })
        .collect()
}

pub(super) fn drop_duplicate_daemons(sources: Vec<InfraSource>) -> Vec<InfraSource> {
    let mut seen: Vec<Vec<String>> = Vec::new();
    sources
        .into_iter()
        .filter(|source| {
            if !source.id.starts_with("docker") || source.containers.is_empty() {
                return true;
            }
            let mut ids: Vec<String> = source
                .containers
                .iter()
                .map(|container| container.id.clone())
                .collect();
            ids.sort();
            if seen.contains(&ids) {
                return false;
            }
            seen.push(ids);
            true
        })
        .collect()
}
