use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse};
use axum::Json;
use lumard_language::tr;
use serde::Deserialize;
use serde_json::Value;

use crate::intent_review::{self, Action, Review, ReviewError};

use super::error::ApiError;
use super::SharedState;

const DEFAULT_LIMIT: usize = 30;
const MAX_LIMIT: usize = 100;

const PAGE: &str = include_str!("intent_review.html");

/// The page itself carries no data and no token; it asks the user for the
/// token and calls the authenticated `/v1/intent-samples` routes.
pub async fn page() -> Html<&'static str> {
    Html(PAGE)
}

#[derive(Deserialize)]
pub struct ListQuery {
    limit: Option<usize>,
}

pub async fn list_pending(
    State(state): State<SharedState>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Value>, ApiError> {
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let conn = state.db.lock().expect("db mutex poisoned");
    Ok(Json(intent_review::pending(&conn, limit)?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewInput {
    action: String,
    label: Option<String>,
    tier: Option<String>,
    sensitivity: Option<String>,
}

pub async fn review_sample(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(input): Json<ReviewInput>,
) -> Result<StatusCode, ApiError> {
    let action = match input.action.as_str() {
        "approve" => Action::Approve,
        "reject" => Action::Reject,
        _ => {
            return Err(ApiError::bad_request(
                "INVALID_REVIEW_ACTION",
                tr(
                    "A ação deve ser approve ou reject.",
                    "The action must be approve or reject.",
                ),
            ))
        }
    };
    let conn = state.db.lock().expect("db mutex poisoned");
    let outcome = intent_review::review(
        &conn,
        &id,
        Review {
            action,
            label: input.label,
            tier: input.tier,
            sensitivity: input.sensitivity,
        },
    );
    match outcome {
        Ok(()) => Ok(StatusCode::NO_CONTENT),
        Err(ReviewError::NotFound) => Err(ApiError::not_found(
            "INTENT_SAMPLE_NOT_FOUND",
            tr("Amostra não encontrada.", "Sample not found."),
        )),
        Err(ReviewError::InvalidLabel) => Err(ApiError::bad_request(
            "INVALID_INTENT_LABEL",
            tr(
                "O rótulo deve ter letras minúsculas, números e _ (até 40 caracteres).",
                "The label must have lowercase letters, numbers and _ (up to 40 characters).",
            ),
        )),
        Err(ReviewError::InvalidTier) => Err(ApiError::bad_request(
            "INVALID_TIER",
            tr(
                "O tier deve ser direct, fast ou reasoning.",
                "The tier must be direct, fast or reasoning.",
            ),
        )),
        Err(ReviewError::InvalidSensitivity) => Err(ApiError::bad_request(
            "INVALID_SENSITIVITY",
            tr(
                "A sensibilidade deve ser public ou sensitive.",
                "The sensitivity must be public or sensitive.",
            ),
        )),
        Err(ReviewError::NoLabel) => Err(ApiError::bad_request(
            "INTENT_LABEL_REQUIRED",
            tr(
                "Esta amostra não tem rótulo previsto; escolha um.",
                "This sample has no predicted label; pick one.",
            ),
        )),
    }
}

pub async fn export_approved(
    State(state): State<SharedState>,
) -> Result<impl IntoResponse, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let body = intent_review::export_approved(&conn)?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/x-ndjson; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"intents-reviewed.jsonl\"",
            ),
        ],
        body,
    ))
}
