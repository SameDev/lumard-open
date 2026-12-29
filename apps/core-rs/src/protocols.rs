use lumard_language::{tr, trf};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

use crate::tools::local_control::mpris_call;
use crate::tools::run_git;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ProtocolKind {
    Focus { project: Option<String> },
    EndOfDay,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtocolOutcome {
    pub success: bool,
    pub protocol: String,
    pub message: String,
    pub actions_taken: Vec<String>,
}

pub async fn run_protocol(db: &Arc<Mutex<Connection>>, kind: ProtocolKind) -> ProtocolOutcome {
    match kind {
        ProtocolKind::Focus { project } => run_focus_protocol(db, project).await,
        ProtocolKind::EndOfDay => run_end_of_day_protocol(db).await,
    }
}

async fn run_focus_protocol(
    db: &Arc<Mutex<Connection>>,
    project_name: Option<String>,
) -> ProtocolOutcome {
    let mut actions = Vec::new();

    // 1. Iniciar ou retomar música no Spotify
    if mpris_call("Play", &[]).await {
        actions.push(tr("Música iniciada no Spotify", "Music started on Spotify").to_string());
    }

    // 2. Se um projeto foi especificado, abrir VS Code no diretório
    let mut project_msg = String::new();
    if let Some(target) = project_name {
        let conn = db.lock().expect("db mutex poisoned");
        let proj_path: Option<String> = conn
            .query_row(
                "SELECT path FROM projects WHERE slug = ?1 OR name LIKE ?2 LIMIT 1",
                params![target, format!("%{target}%")],
                |row| row.get(0),
            )
            .ok();

        if let Some(path) = proj_path {
            let _ = tokio::process::Command::new("code").arg(&path).spawn();
            actions.push(trf!("Editor aberto em {path}", "Editor opened at {path}"));
            project_msg = trf!(
                " Ambiente aberto no projeto {target}.",
                " Workspace opened on project {target}."
            );
        } else {
            project_msg = trf!(
                " Não encontrei o projeto {target}.",
                " I did not find the project {target}."
            );
        }
    }

    let message = trf!(
        "Protocolo Foco ativado.{project_msg} Foco total em execução.",
        "Focus protocol on.{project_msg} Full focus under way."
    );
    ProtocolOutcome {
        success: true,
        protocol: "foco".to_string(),
        message,
        actions_taken: actions,
    }
}

async fn run_end_of_day_protocol(db: &Arc<Mutex<Connection>>) -> ProtocolOutcome {
    let mut actions = Vec::new();

    // 1. Pausar Spotify
    if mpris_call("Pause", &[]).await {
        actions.push(tr("Música pausada no Spotify", "Music paused on Spotify").to_string());
    }

    // 2. Verificar repositórios Git
    let projects: Vec<(String, String)> = {
        let conn = db.lock().expect("db mutex poisoned");
        conn.prepare("SELECT name, path FROM projects")
            .and_then(|mut stmt| {
                let rows = stmt
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .filter_map(Result::ok)
                    .collect();
                Ok(rows)
            })
            .unwrap_or_default()
    };

    let mut dirty_names = Vec::new();
    for (name, path) in projects {
        if let Ok(out) = run_git(&path, &["status", "--porcelain"]).await {
            if !out.trim().is_empty() {
                dirty_names.push(name);
            }
        }
    }

    let git_msg = if !dirty_names.is_empty() {
        let list = dirty_names.join(", ");
        actions.push(trf!(
            "Repositórios com arquivos pendentes: {list}",
            "Repositories with pending files: {list}"
        ));
        trf!(
            " Atenção aos projetos com alterações não salvas: {list}.",
            " Watch out for the projects with unsaved changes: {list}."
        )
    } else {
        actions.push(
            tr(
                "Todos os projetos locais limpos",
                "All local projects are clean",
            )
            .to_string(),
        );
        tr(
            " Todos os projetos locais estão sincronizados e limpos.",
            " All local projects are in sync and clean.",
        )
        .to_string()
    };

    let message = trf!(
        "Protocolo Fim de Expediente ativado. Música pausada.{git_msg} {farewell}",
        "End of day protocol on. Music paused.{git_msg} {farewell}",
        farewell = crate::util::addressed(
            tr("Bom descanso", "Rest well"),
            crate::util::user_name().as_deref()
        )
    );
    ProtocolOutcome {
        success: true,
        protocol: "fim_de_expediente".to_string(),
        message,
        actions_taken: actions,
    }
}
