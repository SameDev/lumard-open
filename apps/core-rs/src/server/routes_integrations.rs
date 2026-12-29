use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use lumard_language::tr;
use serde::Deserialize;
use serde_json::{json, Value};

use super::error::ApiError;
use super::SharedState;

fn present(value: &str) -> bool {
    !value.trim().is_empty()
}

/// Which integrations the running Core actually has configured, by env var
/// name only (never a value), so a missing token or a `.env` that didn't load
/// is visible instead of showing up as a tool that quietly isn't there.
pub async fn integrations_status(State(state): State<SharedState>) -> Json<Value> {
    let config = &state.config;
    let item = |id: &str, label: &str, configured: bool, env: &[&str]| json!({ "id": id, "label": label, "configured": configured, "env": env });
    Json(json!({
        "envFileError": config.env_file_error,
        "integrations": [
            item("github", tr("GitHub (PRs e CI)", "GitHub (PRs and CI)"), present(&config.github_token), &["GITHUB_TOKEN"]),
            item("clickup", "ClickUp", present(&config.clickup_api_token), &["CLICKUP_API_TOKEN"]),
            item("telegram", "Telegram", present(&config.telegram_bot_token), &["TELEGRAM_BOT_TOKEN", "TELEGRAM_CHAT_ID"]),
            item("spotify", "Spotify", present(&config.spotify_client_id) && present(&config.spotify_client_secret), &["SPOTIFY_CLIENT_ID", "SPOTIFY_CLIENT_SECRET"]),
            item("obsidian", "Obsidian", state.obsidian.configured, &["OBSIDIAN_VAULT_PATH"]),
            item("browser", tr("Busca na web (Chromium)", "Web search (Chromium)"), state.browser.configured, &["CHROMIUM_PATH"]),
            item("infra", "Infra (CasaOS)", present(&config.casaos_base_url) && present(&config.casaos_username) && present(&config.casaos_password), &["CASAOS_BASE_URL", "CASAOS_USERNAME", "CASAOS_PASSWORD"]),
        ],
    }))
}

pub async fn obsidian_status(State(state): State<SharedState>) -> Json<Value> {
    Json(
        json!({ "configured": state.obsidian.configured, "vaultPath": if state.obsidian.configured { Some(state.config.obsidian_vault_path.clone()) } else { None::<String> } }),
    )
}
pub async fn obsidian_notes(State(state): State<SharedState>) -> Result<Json<Value>, ApiError> {
    let notes = state.obsidian.list_notes().await.map_err(|error| {
        ApiError::new(
            StatusCode::BAD_REQUEST,
            "OBSIDIAN_UNAVAILABLE",
            error.to_string(),
        )
    })?;
    Ok(Json(json!({ "notes": notes })))
}
pub async fn obsidian_note(
    State(state): State<SharedState>,
    Path(path): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let content = state.obsidian.read_note(&path).await.map_err(|error| {
        let code = if matches!(error, crate::obsidian::ObsidianError::NotFound) {
            "OBSIDIAN_NOTE_NOT_FOUND"
        } else {
            "OBSIDIAN_UNAVAILABLE"
        };
        ApiError::new(
            if code == "OBSIDIAN_NOTE_NOT_FOUND" {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::BAD_REQUEST
            },
            code,
            error.to_string(),
        )
    })?;
    Ok(Json(json!({ "path": path, "content": content })))
}

pub async fn telegram_status(State(state): State<SharedState>) -> Result<Json<Value>, ApiError> {
    if !state.telegram.configured {
        return Ok(Json(json!({ "configured": false })));
    }
    let bot = state.telegram.get_me().await.map_err(|error| {
        ApiError::new(
            StatusCode::BAD_GATEWAY,
            "TELEGRAM_UNAVAILABLE",
            error.to_string(),
        )
    })?;
    Ok(Json(json!({ "configured": true, "bot": bot })))
}
#[derive(Debug, Deserialize)]
pub struct TelegramUpdatesQuery {
    pub offset: Option<i64>,
    pub limit: Option<i64>,
}
pub async fn telegram_updates(
    State(state): State<SharedState>,
    Query(query): Query<TelegramUpdatesQuery>,
) -> Result<Json<Value>, ApiError> {
    let updates = state
        .telegram
        .get_updates(query.offset, query.limit.unwrap_or(20))
        .await
        .map_err(|error| {
            ApiError::new(
                StatusCode::BAD_GATEWAY,
                "TELEGRAM_UNAVAILABLE",
                error.to_string(),
            )
        })?;
    Ok(Json(json!({ "updates": updates })))
}

pub async fn browser_open(
    State(state): State<SharedState>,
    Json(input): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let url = input.get("url").and_then(Value::as_str).unwrap_or("");
    if url.len() > 2_000 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "BROWSER_URL_TOO_LONG",
            tr(
                "A URL do navegador excede o limite permitido.",
                "The browser URL is over the allowed limit.",
            ),
        ));
    }
    let page = state.browser.open(url).await.map_err(|error| {
        ApiError::new(
            StatusCode::BAD_REQUEST,
            "BROWSER_UNAVAILABLE",
            error.to_string(),
        )
    })?;
    Ok(Json(
        serde_json::to_value(page).unwrap_or_else(|_| json!({})),
    ))
}
