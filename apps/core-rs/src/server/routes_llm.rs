use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use futures_util::StreamExt;
use lumard_language::{tr, trf};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::events::bus::LumardEvent;
use crate::util::now;

use super::error::ApiError;
use super::{publish_event, SharedState};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePreferenceInput {
    pub provider_id: String,
    pub model: String,
}

#[derive(Debug, Deserialize)]
pub struct PullModelInput {
    pub name: String,
}

fn preference(state: &SharedState) -> Value {
    let conn = state.db.lock().expect("db mutex poisoned");
    let value: Option<String> = conn
        .query_row(
            "SELECT value_json FROM settings WHERE key='llm.preference'",
            [],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten();
    value
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_else(|| json!({ "providerId": null, "model": null }))
}

fn save_preference(state: &SharedState, value: &Value) -> Result<(), ApiError> {
    let timestamp = now();
    let conn = state.db.lock().expect("db mutex poisoned");
    let exists: Option<String> = conn
        .query_row(
            "SELECT key FROM settings WHERE key='llm.preference'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if exists.is_some() {
        conn.execute("UPDATE settings SET value_json=?1, sensitivity='normal', updated_at=?2 WHERE key='llm.preference'", params![value.to_string(), timestamp])?;
    } else {
        conn.execute("INSERT INTO settings (key, value_json, sensitivity, updated_at) VALUES ('llm.preference', ?1, 'normal', ?2)", params![value.to_string(), timestamp])?;
    }
    Ok(())
}

pub async fn list_providers(State(state): State<SharedState>) -> Json<Value> {
    state.llm.refresh().await;
    Json(json!({ "providers": state.llm.list(), "preference": preference(&state) }))
}

pub async fn update_preference(
    State(state): State<SharedState>,
    Json(input): Json<UpdatePreferenceInput>,
) -> Result<Json<Value>, ApiError> {
    let provider_id = input.provider_id.trim();
    let model = input.model.trim();
    if provider_id.is_empty() || provider_id.len() > 80 || model.is_empty() || model.len() > 200 {
        return Err(ApiError::invalid_request(tr(
            "providerId e model são obrigatórios",
            "providerId and model are required",
        )));
    }
    let provider = state
        .llm
        .list()
        .into_iter()
        .find(|provider| provider.id == provider_id)
        .ok_or_else(|| {
            ApiError::bad_request(
                "LLM_PROVIDER_NOT_CONFIGURED",
                tr(
                    "Este provedor ainda não está configurado no Core.",
                    "This provider is not configured in the Core yet.",
                ),
            )
        })?;
    if !provider.configured {
        return Err(ApiError::bad_request(
            "LLM_PROVIDER_NOT_CONFIGURED",
            tr(
                "Este provedor ainda não está configurado no Core.",
                "This provider is not configured in the Core yet.",
            ),
        ));
    }
    if !provider.models.iter().any(|known| known == model) {
        return Err(ApiError::bad_request(
            "LLM_MODEL_NOT_CONFIGURED",
            tr(
                "Este modelo não está configurado para o provedor selecionado.",
                "This model is not configured for the selected provider.",
            ),
        ));
    }
    let value = json!({ "providerId": provider_id, "model": model });
    save_preference(&state, &value)?;
    Ok(Json(value))
}

fn validate_model_name(name: &str) -> Result<String, ApiError> {
    let name = name.trim();
    if name.is_empty() || name.len() > 160 || name.contains(['/', '\\', '\n', '\r']) {
        return Err(ApiError::invalid_request(tr(
            "name deve ser um nome de modelo válido",
            "name must be a valid model name",
        )));
    }
    Ok(name.to_string())
}

pub async fn pull_ollama_model(
    State(state): State<SharedState>,
    Json(input): Json<PullModelInput>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let model = validate_model_name(&input.name)?;
    let base_url = state
        .config
        .ollama_base_url
        .trim_end_matches('/')
        .trim_end_matches("/v1")
        .to_string();
    let client = reqwest::Client::new();
    let response = client
        .post(format!("{base_url}/api/pull"))
        .json(&json!({ "model": model, "stream": true }))
        .send()
        .await
        .map_err(|_| {
            ApiError::new(
                StatusCode::BAD_GATEWAY,
                "OLLAMA_UNAVAILABLE",
                tr("Ollama está indisponível.", "Ollama is unavailable."),
            )
        })?;
    if !response.status().is_success() {
        return Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "OLLAMA_PULL_FAILED",
            trf!(
                "Ollama recusou o download (HTTP {}).",
                "Ollama refused the download (HTTP {}).",
                response.status()
            ),
        ));
    }
    let stream = response.bytes_stream();
    let background_state = state.clone();
    let background_model = model.clone();
    tokio::spawn(async move {
        let mut stream = stream;
        let mut buffer = String::new();
        let mut last_error: Option<String> = None;
        while let Some(chunk) = stream.next().await {
            let Ok(chunk) = chunk else {
                last_error = Some(
                    tr(
                        "Falha ao ler o progresso do Ollama.",
                        "Failed to read the Ollama progress.",
                    )
                    .to_string(),
                );
                break;
            };
            buffer.push_str(&String::from_utf8_lossy(&chunk));
            while let Some(position) = buffer.find('\n') {
                let line = buffer[..position].trim().to_string();
                buffer.drain(..position + 1);
                if line.is_empty() {
                    continue;
                }
                if let Ok(payload) = serde_json::from_str::<Value>(&line) {
                    if let Some(error) = payload.get("error").and_then(Value::as_str) {
                        last_error = Some(error.to_string());
                    }
                    publish_event(
                        &background_state,
                        LumardEvent::new(
                            "ollama.pull.progress",
                            None,
                            json!({ "model": background_model, "status": payload.get("status").and_then(Value::as_str).unwrap_or_default(), "digest": payload.get("digest"), "total": payload.get("total"), "completed": payload.get("completed") }),
                        ),
                    );
                }
            }
        }
        if let Some(message) = last_error {
            publish_event(
                &background_state,
                LumardEvent::new(
                    "ollama.pull.failed",
                    None,
                    json!({ "model": background_model, "message": message }),
                ),
            );
        } else {
            background_state.llm.refresh().await;
            publish_event(
                &background_state,
                LumardEvent::new(
                    "ollama.pull.completed",
                    None,
                    json!({ "model": background_model }),
                ),
            );
        }
    });
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({ "status": "started", "model": model })),
    ))
}

pub async fn delete_ollama_model(
    State(state): State<SharedState>,
    Path(name): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let model = validate_model_name(&name)?;
    let base_url = state
        .config
        .ollama_base_url
        .trim_end_matches('/')
        .trim_end_matches("/v1")
        .to_string();
    let response = reqwest::Client::new()
        .delete(format!("{base_url}/api/delete"))
        .json(&json!({ "model": model }))
        .send()
        .await
        .map_err(|_| {
            ApiError::new(
                StatusCode::BAD_GATEWAY,
                "OLLAMA_DELETE_FAILED",
                tr(
                    "Não foi possível remover o modelo no Ollama.",
                    "Could not remove the model from Ollama.",
                ),
            )
        })?;
    if !response.status().is_success() {
        return Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "OLLAMA_DELETE_FAILED",
            tr(
                "Não foi possível remover o modelo no Ollama.",
                "Could not remove the model from Ollama.",
            ),
        ));
    }
    publish_event(
        &state,
        LumardEvent::new("ollama.model.deleted", None, json!({ "model": model })),
    );
    Ok(Json(json!({ "status": "deleted", "model": model })))
}
