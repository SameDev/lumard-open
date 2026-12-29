use crate::local::project_path::git_targets;
use crate::tools::run_git;
use crate::tools::system_status::{docker_containers, load_average, memory_bytes, uptime_seconds};
use chrono::{DateTime, Local, Timelike, Utc};
use futures_util::future::join_all;
use lumard_language::{tr, trf};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SitrepReport {
    pub spoken: String,
    pub dirty_projects: Vec<String>,
    pub docker_containers: Vec<String>,
    pub open_tasks_count: usize,
    pub pending_confirmations_count: usize,
    pub reminders_count: usize,
    pub system: Value,
}

use rusqlite::Connection;
use std::sync::{Arc, Mutex};

pub async fn build_sitrep(db: &Arc<Mutex<Connection>>) -> SitrepReport {
    let now_utc = Utc::now();
    let now_local = Local::now();

    // 1. Projetos Git
    let projects: Vec<(String, String)> = {
        let conn = db.lock().expect("db mutex poisoned");
        conn.prepare("SELECT id, name, path FROM projects")
            .and_then(|mut stmt| {
                let rows: Vec<(String, String, String)> = stmt
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                    .filter_map(Result::ok)
                    .collect();
                Ok(rows)
            })
            .unwrap_or_default()
            .into_iter()
            .flat_map(|(id, name, path)| {
                git_targets(&conn, &id, &name, &path)
                    .into_iter()
                    .map(|target| (target.label, target.path))
                    .collect::<Vec<_>>()
            })
            .collect()
    };

    let git_checks = join_all(projects.into_iter().map(|(name, path)| async move {
        let status = run_git(&path, &["status", "--porcelain"]).await;
        match status {
            Ok(output) if !output.trim().is_empty() => Some(name),
            _ => None,
        }
    }))
    .await;
    let dirty_projects: Vec<String> = git_checks.into_iter().flatten().collect();

    // 2. Sistema & Docker
    let docker = docker_containers().await;
    let (free_mem, total_mem) = memory_bytes().await;
    let load = load_average().await;
    let uptime = uptime_seconds().await;

    // 3. Banco local
    let (open_tasks, pending_confirmations, reminders) = {
        let conn = db.lock().expect("db mutex poisoned");
        let tasks = conn
            .query_row(
                "SELECT COUNT(*) FROM tasks WHERE status = 'open'",
                [],
                |r| r.get::<_, usize>(0),
            )
            .unwrap_or(0);

        let now_iso = now_utc.to_rfc3339();
        let confirms = conn
            .query_row(
                "SELECT COUNT(*) FROM confirmations WHERE confirmed_at IS NULL AND rejected_at IS NULL AND expires_at > ?1",
                params![now_iso],
                |r| r.get::<_, usize>(0),
            )
            .unwrap_or(0);

        let rems = conn
            .query_row(
                "SELECT COUNT(*) FROM reminders WHERE delivered_at IS NULL",
                [],
                |r| r.get::<_, usize>(0),
            )
            .unwrap_or(0);

        (tasks, confirms, rems)
    };

    // 4. Geração do discurso executivo (estilo JARVIS)
    let spoken = generate_spoken_briefing(
        now_local,
        &dirty_projects,
        &docker,
        pending_confirmations,
        free_mem,
    );

    SitrepReport {
        spoken,
        dirty_projects,
        docker_containers: docker,
        open_tasks_count: open_tasks,
        pending_confirmations_count: pending_confirmations,
        reminders_count: reminders,
        system: json!({
            "uptimeSeconds": uptime,
            "memory": { "freeBytes": free_mem, "totalBytes": total_mem },
            "cpuLoad": load.map(|(l1, l5, l15)| json!({ "load1m": l1, "load5m": l5, "load15m": l15 })),
        }),
    }
}

fn generate_spoken_briefing(
    now: DateTime<Local>,
    dirty_projects: &[String],
    docker: &[String],
    pending_confirms: usize,
    free_mem_bytes: u64,
) -> String {
    let mut parts = Vec::new();

    // Saudação
    let hour = now.hour();
    let greeting = if (5..12).contains(&hour) {
        tr("Bom dia", "Good morning")
    } else if (12..18).contains(&hour) {
        tr("Boa tarde", "Good afternoon")
    } else {
        tr("Boa noite", "Good evening")
    };
    parts.push(crate::util::addressed(
        greeting,
        crate::util::user_name().as_deref(),
    ));

    // Git
    if !dirty_projects.is_empty() {
        let names = dirty_projects.join(", ");
        parts.push(trf!(
            "Projetos com alterações não salvas: {names}.",
            "Projects with unsaved changes: {names}."
        ));
    } else {
        parts.push(
            tr(
                "Repositórios locais sincronizados.",
                "Local repositories in sync.",
            )
            .to_string(),
        );
    }

    // Docker & Sistema
    let free_gb = free_mem_bytes / (1024 * 1024 * 1024);
    let unit = if free_gb == 1 {
        "gigabyte"
    } else {
        "gigabytes"
    };
    if !docker.is_empty() {
        let containers = match docker.len() {
            1 => tr("1 container ativo", "1 container running").to_string(),
            count => trf!("{count} containers ativos", "{count} containers running"),
        };
        parts.push(trf!(
            "{containers} no Docker e {free_gb} {unit} de memória livre.",
            "{containers} in Docker and {free_gb} {unit} of free memory."
        ));
    } else {
        parts.push(trf!(
            "Sistema operando com {free_gb} {unit} de memória livre.",
            "System running with {free_gb} {unit} of free memory."
        ));
    }

    // Confirmações
    if pending_confirms > 0 {
        if pending_confirms == 1 {
            parts.push(
                tr(
                    "Há uma ação aguardando sua confirmação.",
                    "There is one action waiting for your confirmation.",
                )
                .to_string(),
            );
        } else {
            parts.push(trf!(
                "Há {pending_confirms} ações aguardando sua confirmação.",
                "There are {pending_confirms} actions waiting for your confirmation."
            ));
        }
    }

    parts.push(tr("À sua disposição.", "At your service.").to_string());
    parts.join(" ")
}
