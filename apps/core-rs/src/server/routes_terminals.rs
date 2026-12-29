use axum::extract::ws::{Message, WebSocket};
use axum::extract::{Path, State, WebSocketUpgrade};
use axum::http::StatusCode;
use axum::Json;
use futures_util::{SinkExt, StreamExt};
use lumard_language::tr;
use rusqlite::OptionalExtension;
use serde::Deserialize;
use serde_json::{json, Value};

use super::error::ApiError;
use super::{publish_event, SharedState};
use crate::events::bus::LumardEvent;
use crate::local::project_path::{find_project_repo, validate_project_path};

pub(super) fn enabled(state: &SharedState) -> Result<(), ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let raw: Option<String> = conn
        .query_row(
            "SELECT value_json FROM settings WHERE key='ui.preferences'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    let active = raw
        .and_then(|v| serde_json::from_str::<Value>(&v).ok())
        .and_then(|v| v.get("localControl").and_then(Value::as_bool))
        .unwrap_or(false);
    if active {
        Ok(())
    } else {
        Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "LOCAL_CONTROL_DISABLED",
            tr(
                "Ative Controle local nas Configurações para usar terminais e ações no computador.",
                "Turn on Local control in Settings to use terminals and actions on the computer.",
            ),
        ))
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateTerminal {
    pub kind: Option<String>,
    pub project_id: Option<String>,
    pub repo_id: Option<String>,
}

pub async fn list(
    State(state): State<SharedState>,
) -> Result<Json<Vec<crate::local::terminal::TerminalDescriptor>>, ApiError> {
    enabled(&state)?;
    Ok(Json(state.terminals.list()))
}
pub async fn create(
    State(state): State<SharedState>,
    Json(input): Json<CreateTerminal>,
) -> Result<(StatusCode, Json<crate::local::terminal::TerminalDescriptor>), ApiError> {
    enabled(&state)?;
    let kind = input.kind.unwrap_or_else(|| "shell".to_string());
    if input.project_id.is_none() && input.repo_id.is_some() {
        return Err(ApiError::bad_request(
            "REPO_NEEDS_PROJECT",
            tr(
                "Um repositório cadastrado exige projeto.",
                "A registered repository requires a project.",
            ),
        ));
    }
    let mut repo_name: Option<String> = None;
    let (cwd, project_name) = if let Some(project_id) = input.project_id.clone() {
        let conn = state.db.lock().expect("db mutex poisoned");
        let row: Option<(String, String)> = conn
            .query_row(
                "SELECT path, name FROM projects WHERE id=?1",
                [&project_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((path, name)) = row else {
            return Err(ApiError::not_found(
                "PROJECT_NOT_FOUND",
                tr("Projeto não encontrado.", "Project not found."),
            ));
        };
        let root = validate_project_path(&path).map_err(|_| {
            ApiError::bad_request(
                "PROJECT_PATH_NOT_ALLOWED",
                tr(
                    "O caminho cadastrado do projeto não pode ser acessado com segurança.",
                    "The registered project path cannot be accessed safely.",
                ),
            )
        })?;
        let cwd = match input.repo_id.as_deref() {
            Some(reference) => {
                let (name, repo_path) = find_project_repo(&conn, &project_id, reference)
                    .ok_or_else(|| {
                        ApiError::not_found(
                            "REPO_NOT_FOUND",
                            tr(
                                "Repositório não encontrado neste projeto.",
                                "Repository not found in this project.",
                            ),
                        )
                    })?;
                repo_name = Some(name);
                repo_path
            }
            None => root,
        };
        (Some(cwd), Some(name))
    } else {
        (None, None)
    };
    let scratchpad = if input.project_id.is_none() {
        Some(
            crate::local::scratchpad::directory(&state.config.data_dir).map_err(|_| {
                ApiError::bad_request(
                    "SCRATCHPAD_UNAVAILABLE",
                    tr(
                        "Não consegui preparar o scratchpad do Lumard.",
                        "Could not prepare the Lumard scratchpad.",
                    ),
                )
            })?,
        )
    } else {
        None
    };
    let result = if kind == "shell" {
        state.terminals.create_shell(
            cwd.as_deref()
                .or_else(|| scratchpad.as_ref().and_then(|path| path.to_str())),
            input.project_id,
        )
    } else {
        state.terminals.create_agent(
            &kind,
            cwd.as_deref()
                .or_else(|| scratchpad.as_ref().and_then(|path| path.to_str()))
                .unwrap_or("/"),
            input.project_id.unwrap_or_default(),
            false,
            None,
        )
    };
    let terminal = result.map_err(|code| {
        let message = match code.as_str() {
            "TERMINAL_LIMIT_REACHED" => tr(
                "O limite de terminais abertos foi atingido.",
                "The limit of open terminals was reached.",
            ),
            "AGENT_NOT_INSTALLED" => tr(
                "Esta CLI não está instalada ou não foi encontrada no PATH do usuário.",
                "This CLI is not installed or was not found in the user's PATH.",
            ),
            _ => tr(
                "Não foi possível iniciar o terminal local.",
                "Could not start the local terminal.",
            ),
        };
        ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            Box::leak(code.into_boxed_str()),
            message,
        )
    })?;
    publish_event(
        &state,
        LumardEvent::new(
            "terminal.opened",
            None,
            json!({ "terminalId": terminal.id, "title": terminal.title, "kind": terminal.kind, "projectId": terminal.project_id, "projectName": project_name, "repoName": repo_name }),
        ),
    );
    Ok((StatusCode::CREATED, Json(terminal)))
}
pub async fn close(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    enabled(&state)?;
    if !state.terminals.close(&id) {
        return Err(ApiError::not_found(
            "TERMINAL_NOT_FOUND",
            tr("Terminal não encontrado.", "Terminal not found."),
        ));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
enum Control {
    #[serde(rename = "input")]
    Input { data: String },
    #[serde(rename = "resize")]
    Resize { cols: u16, rows: u16 },
    #[serde(rename = "close")]
    Close,
}

pub async fn stream(
    ws: WebSocketUpgrade,
    headers: axum::http::HeaderMap,
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<axum::response::Response, ApiError> {
    enabled(&state)?;
    if state.terminals.replay(&id).is_none() {
        return Err(ApiError::not_found(
            "TERMINAL_NOT_FOUND",
            tr("Terminal não encontrado.", "Terminal not found."),
        ));
    }
    let offered = headers
        .get("sec-websocket-protocol")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            value
                .split(',')
                .map(str::trim)
                .find(|candidate| candidate.starts_with("lumard-token."))
        })
        .map(str::to_string);
    Ok(ws
        .protocols(offered)
        .on_upgrade(move |socket| handle_stream(socket, state, id)))
}
async fn handle_stream(socket: WebSocket, state: SharedState, id: String) {
    let (mut sender, mut receiver) = socket.split();
    let descriptor = state.terminals.list().into_iter().find(|v| v.id == id);
    let replay = state.terminals.replay(&id).unwrap_or_default();
    let Some(mut output) = state.terminals.subscribe(&id) else {
        return;
    };
    let _ = sender
        .send(Message::Text(
            json!({ "type": "ready", "terminal": descriptor }).to_string(),
        ))
        .await;
    if !replay.is_empty() {
        let _ = sender
            .send(Message::Text(
                json!({ "type": "output", "data": replay }).to_string(),
            ))
            .await;
    }
    loop {
        tokio::select! { received = output.recv() => { if let Ok(data) = received { if sender.send(Message::Text(json!({ "type": "output", "data": data }).to_string())).await.is_err() { break; } } }, incoming = receiver.next() => { match incoming { Some(Ok(Message::Text(text))) => { match serde_json::from_str::<Control>(&text) { Ok(Control::Input { data }) => { let _ = state.terminals.write(&id, &data); }, Ok(Control::Resize { cols, rows }) => { let _ = state.terminals.resize(&id, cols, rows); }, Ok(Control::Close) => { state.terminals.close(&id); break; }, Err(_) => { let _ = sender.send(Message::Text(json!({ "type": "error", "message": tr("Comando de terminal inválido.", "Invalid terminal command.") }).to_string())).await; } } }, Some(Ok(Message::Close(_))) | None => break, _ => {} } } }
    }
}
