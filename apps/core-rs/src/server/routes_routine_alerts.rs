use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::Local;
use serde::Deserialize;

use crate::routine_alerts::{self, AlertError, AlertInput, RoutineAlert};

use super::error::ApiError;
use super::SharedState;

impl From<AlertError> for ApiError {
    fn from(error: AlertError) -> Self {
        let message = error.message();
        match error {
            AlertError::Invalid(_) => ApiError::bad_request(error.code(), message),
            AlertError::NotFound => ApiError::not_found(error.code(), message),
            AlertError::TooMany => ApiError::conflict(error.code(), message),
            AlertError::Database => ApiError::internal(message),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertBody {
    title: String,
    message: String,
    time_of_day: String,
    weekdays: Vec<String>,
    #[serde(default = "enabled_by_default")]
    enabled: bool,
}

fn enabled_by_default() -> bool {
    true
}

impl From<AlertBody> for AlertInput {
    fn from(body: AlertBody) -> Self {
        AlertInput {
            title: body.title,
            message: body.message,
            time_of_day: body.time_of_day,
            weekdays: body.weekdays,
            enabled: body.enabled,
        }
    }
}

#[derive(Deserialize)]
pub struct SkipBody {
    skip: bool,
}

pub async fn list(State(state): State<SharedState>) -> Result<Json<Vec<RoutineAlert>>, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    Ok(Json(routine_alerts::list(&conn)?))
}

pub async fn create(
    State(state): State<SharedState>,
    Json(body): Json<AlertBody>,
) -> Result<(StatusCode, Json<RoutineAlert>), ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    Ok((
        StatusCode::CREATED,
        Json(routine_alerts::create(&conn, body.into())?),
    ))
}

pub async fn update(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(body): Json<AlertBody>,
) -> Result<Json<RoutineAlert>, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    Ok(Json(routine_alerts::update(&conn, &id, body.into())?))
}

pub async fn skip_today(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(body): Json<SkipBody>,
) -> Result<Json<RoutineAlert>, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    Ok(Json(routine_alerts::set_skip_today(
        &conn,
        &id,
        body.skip,
        Local::now().date_naive(),
    )?))
}

pub async fn remove(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    routine_alerts::delete(&conn, &id)?;
    Ok(StatusCode::NO_CONTENT)
}
