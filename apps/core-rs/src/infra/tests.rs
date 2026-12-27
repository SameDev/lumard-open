use serde_json::json;

use super::casaos::{parse_casaos_apps, parse_casaos_utilization, CasaOsProvider};
use super::docker::{
    merge_stats, parse_df, parse_docker_ps, parse_docker_stats, parse_docker_top, parse_net_dev,
    valid_container_id, DockerProvider,
};
use super::merge::{drop_duplicate_daemons, merge_casaos_with_system_docker};
use super::*;

#[test]
fn parses_docker_top_and_redacts_secrets_in_the_command() {
    let output = "PID USER %CPU %MEM ELAPSED COMMAND\n101 root 0.1 0.4 01:02:03 postgres -c password=hunter2\n102 www 12.5 1.0 00:00:09 nginx: worker\n";
    let rows = parse_docker_top(output);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].pid, "101");
    assert!(!rows[0].command.contains("hunter2"));
    assert_eq!(rows[1].command, "nginx: worker");
}

#[test]
fn remove_maps_to_docker_rm_without_force_or_volumes() {
    assert_eq!(
        ContainerAction::parse("remove"),
        Some(ContainerAction::Remove)
    );
    assert_eq!(ContainerAction::Remove.docker_verb(), "rm");
    assert_eq!(ContainerAction::Stop.docker_verb(), "stop");
}

#[test]
fn parses_docker_ps_rows() {
    let output = r#"{"ID":"abc123","Image":"postgres:16","Names":"db","Ports":"0.0.0.0:5432->5432/tcp, :::5432->5432/tcp","State":"running","Status":"Up 2 hours"}
{"ID":"def456","Image":"redis","Names":"cache","Ports":"","State":"exited","Status":"Exited (0) 1 day ago"}"#;
    let containers = parse_docker_ps(output);
    assert_eq!(containers.len(), 2);
    assert_eq!(containers[0].name, "db");
    assert_eq!(containers[0].state, "running");
    assert_eq!(containers[0].ports.len(), 2);
    assert_eq!(containers[1].state, "stopped");
    assert!(containers[1].ports.is_empty());
}

#[test]
fn merges_docker_stats_by_id_prefix() {
    let mut containers = parse_docker_ps(
        r#"{"ID":"abc123def456","Image":"x","Names":"db","Ports":"","State":"running","Status":"Up"}"#,
    );
    let stats = parse_docker_stats(
        r#"{"ID":"abc123def456","CPUPerc":"1.50%","MemUsage":"128MiB / 31.3GiB"}"#,
    );
    merge_stats(&mut containers, &stats);
    assert_eq!(containers[0].cpu_percent, Some(1.5));
    assert_eq!(containers[0].memory_bytes, Some(128 * 1_048_576));
}

#[test]
fn sums_network_counters_without_loopback() {
    let content = "Inter-|   Receive\n face |bytes\n    lo: 100 1 0 0 0 0 0 0 100 1 0 0 0 0 0 0\n  eth0: 2000 10 0 0 0 0 0 0 500 5 0 0 0 0 0 0\n  wlan0: 300 3 0 0 0 0 0 0 50 1 0 0 0 0 0 0\n";
    assert_eq!(parse_net_dev(content), (2_300, 550));
}

#[test]
fn parses_df_output() {
    assert_eq!(parse_df("1B-blocks Used\n1000 400\n"), Some((400, 1000)));
}

#[test]
fn rejects_container_ids_that_look_like_flags() {
    assert!(valid_container_id("abc123"));
    assert!(valid_container_id("my_app-1.2"));
    assert!(!valid_container_id("--all"));
    assert!(!valid_container_id("a b"));
    assert!(!valid_container_id("a;rm"));
    assert!(!valid_container_id(""));
}

#[test]
fn parses_casaos_payloads() {
    let host = parse_casaos_utilization(&json!({
        "cpu": { "percent": 35.2, "temperature": 47.0 },
        "mem": { "used": 8_000, "total": 32_000 },
        "sys_disk": { "used": 400, "size": 1_000 },
        "net": [{ "bytesRecv": 10, "bytesSent": 4 }, { "bytesRecv": 5, "bytesSent": 1 }]
    }));
    assert_eq!(host.cpu_percent, Some(35.2));
    assert_eq!(host.temperature_celsius, Some(47.0));
    assert_eq!(host.memory_total_bytes, 32_000);
    assert_eq!(host.disk_used_bytes, Some(400));
    assert_eq!(host.disk_total_bytes, Some(1_000));
    assert_eq!(host.net_rx_bytes, Some(15));
    assert_eq!(host.net_tx_bytes, Some(5));

    let apps = parse_casaos_apps(&json!([
        { "name": "syncthing", "status": "running", "app_type": "v2app", "port": "8384", "image": "x" },
        { "name": "4057ee22c45c6df2373f6023f7ca6fb1e7e4e3c07b4dafd4d4b99998d11394f4", "status": "exited", "app_type": "container" }
    ]));
    assert_eq!(apps[0].name, "syncthing");
    assert_eq!(apps[0].state, "running");
    assert_eq!(apps[0].ports, vec!["8384".to_string()]);
    assert!(!apps[0].controllable);
    assert_eq!(apps[1].name, "4057ee22c45c");
    assert_eq!(apps[1].state, "stopped");
}

#[test]
fn drops_a_docker_source_that_is_the_same_daemon() {
    let source = |id: &str, container_id: &str| InfraSource {
        id: id.to_string(),
        label: id.to_string(),
        online: true,
        error: None,
        host: None,
        containers: vec![InfraContainer {
            id: container_id.to_string(),
            name: "x".to_string(),
            image: String::new(),
            state: "running".to_string(),
            status: String::new(),
            cpu_percent: None,
            memory_bytes: None,
            ports: Vec::new(),
            controllable: true,
        }],
    };
    let kept = drop_duplicate_daemons(vec![
        source("docker", "aaa"),
        source("docker-system", "aaa"),
        source("casaos", "aaa"),
    ]);
    assert_eq!(
        kept.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(),
        vec!["docker", "casaos"]
    );
    let distinct = drop_duplicate_daemons(vec![
        source("docker", "aaa"),
        source("docker-system", "bbb"),
    ]);
    assert_eq!(distinct.len(), 2);
}

#[tokio::test]
async fn hub_reports_a_failing_source_as_offline() {
    struct Failing;
    #[async_trait]
    impl InfraProvider for Failing {
        fn id(&self) -> &'static str {
            "casaos"
        }
        fn label(&self) -> &'static str {
            "CasaOS"
        }
        async fn snapshot(&self) -> Result<InfraSource, String> {
            Err("fora do ar".to_string())
        }
        async fn container_action(&self, _: &str, _: ContainerAction) -> Result<String, String> {
            Err("nope".to_string())
        }
    }
    let hub = InfraHub::with_providers(vec![Arc::new(MockProvider), Arc::new(Failing)]);
    let snapshot = hub.snapshot().await;
    assert!(snapshot.sources[0].online);
    assert!(!snapshot.sources[1].online);
    assert_eq!(snapshot.sources[1].error.as_deref(), Some("fora do ar"));
    assert!(hub
        .container_action("nada", "x", ContainerAction::Stop)
        .await
        .is_err());
}

fn plain_source(
    id: &str,
    online: bool,
    container_ids: &[&str],
    host: Option<InfraHost>,
) -> InfraSource {
    InfraSource {
        id: id.to_string(),
        label: id.to_string(),
        online,
        error: None,
        host,
        containers: container_ids
            .iter()
            .map(|container_id| InfraContainer {
                id: container_id.to_string(),
                name: container_id.to_string(),
                image: String::new(),
                state: "running".to_string(),
                status: String::new(),
                cpu_percent: None,
                memory_bytes: None,
                ports: Vec::new(),
                controllable: id == "docker-system",
            })
            .collect(),
    }
}

#[test]
fn casaos_takes_the_system_daemon_containers_and_keeps_its_host_numbers() {
    let casaos_host = InfraHost {
        cpu_percent: Some(40.0),
        temperature_celsius: Some(48.0),
        memory_total_bytes: 100,
        memory_used_bytes: 50,
        disk_total_bytes: Some(1_000),
        disk_used_bytes: Some(800),
        ..InfraHost::default()
    };
    let system_host = InfraHost {
        cpu_percent: Some(90.0),
        memory_total_bytes: 100,
        memory_used_bytes: 60,
        uptime_seconds: Some(60),
        ..InfraHost::default()
    };
    let merged = merge_casaos_with_system_docker(vec![
        plain_source("docker", true, &["d1"], None),
        plain_source("docker-system", true, &["s1", "s2"], Some(system_host)),
        plain_source("casaos", true, &["app-only"], Some(casaos_host)),
    ]);
    assert_eq!(
        merged
            .iter()
            .map(|source| source.id.as_str())
            .collect::<Vec<_>>(),
        vec!["docker", "casaos"]
    );
    let casaos = &merged[1];
    assert_eq!(casaos.containers.len(), 2);
    assert!(casaos
        .containers
        .iter()
        .all(|container| container.controllable));
    let host = casaos.host.as_ref().expect("host");
    assert_eq!(host.cpu_percent, Some(40.0));
    assert_eq!(host.temperature_celsius, Some(48.0));
    assert_eq!(host.disk_total_bytes, Some(1_000));
    assert_eq!(host.uptime_seconds, Some(60));
}

#[test]
fn leaves_the_sources_alone_when_one_of_them_is_down() {
    let sources = vec![
        plain_source("docker-system", true, &["s1"], None),
        plain_source("casaos", false, &[], None),
    ];
    assert_eq!(merge_casaos_with_system_docker(sources.clone()), sources);
}

#[tokio::test]
async fn casaos_actions_go_to_the_system_docker() {
    let hub = InfraHub::with_providers(vec![
        Arc::new(DockerProvider::system()),
        Arc::new(CasaOsProvider::from_config(&Config::test_default())),
    ]);
    let outcome = hub
        .container_action("casaos", "--all", ContainerAction::Stop)
        .await;
    assert_eq!(
        outcome,
        Err("Identificador de container inválido.".to_string())
    );
}
