use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::Json;
use lumard_language::tr;
use serde_json::{json, Value};

use super::error::ApiError;
use super::SharedState;
use crate::tool_sdk::{ToolContext, ToolOutcome};

pub async fn snapshot(State(state): State<SharedState>) -> Json<Value> {
    Json(serde_json::to_value(state.infra.merged_snapshot().await).unwrap_or_else(|_| json!({})))
}

#[derive(serde::Deserialize)]
pub struct ProcessesQuery {
    pub name: Option<String>,
    #[serde(rename = "sortBy")]
    pub sort_by: Option<String>,
}

#[derive(serde::Deserialize)]
pub struct ContainerProcessesQuery {
    pub source: String,
    pub container: String,
}

async fn read_tool(state: &SharedState, name: &str, input: Value) -> Result<Json<Value>, ApiError> {
    let ctx = ToolContext {
        correlation_id: "ui".to_string(),
        local_control: false,
        tainted: false,
    };
    match state.tools.execute(name, input, &ctx).await {
        Some(ToolOutcome::Ok { data, .. }) => Ok(Json(data)),
        Some(ToolOutcome::Err { message, .. }) => Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "INFRA_READ_FAILED",
            message,
        )),
        None => Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "TOOL_NOT_FOUND",
            tr("Ferramenta indisponível.", "Tool unavailable."),
        )),
    }
}

pub async fn processes(
    State(state): State<SharedState>,
    Query(query): Query<ProcessesQuery>,
) -> Result<Json<Value>, ApiError> {
    read_tool(
        &state,
        "process.list",
        json!({ "name": query.name.unwrap_or_default(), "sortBy": query.sort_by.unwrap_or_default(), "limit": 40 }),
    )
    .await
}

pub async fn container_processes(
    State(state): State<SharedState>,
    Query(query): Query<ContainerProcessesQuery>,
) -> Result<Json<Value>, ApiError> {
    read_tool(
        &state,
        "infra.container_processes",
        json!({ "source": query.source, "container": query.container }),
    )
    .await
}
