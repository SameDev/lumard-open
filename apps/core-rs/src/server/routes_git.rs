use axum::extract::{Path, Query, State};
use axum::Json;
use lumard_language::tr;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::events::bus::LumardEvent;
use crate::git_workspace;
use crate::local::project_path::{find_project_repo, validate_project_path};

use super::error::ApiError;
use super::routes_terminals::enabled;
use super::routes_tools::execute_audited_tool;
use super::{publish_event, SharedState};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoQuery {
    pub repo: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeQuery {
    pub repo: Option<String>,
    #[serde(default)]
    pub path: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewQuery {
    pub repo: Option<String>,
    pub path: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffQuery {
    pub repo: Option<String>,
    pub path: String,
    #[serde(default)]
    pub staged: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictQuery {
    pub repo: Option<String>,
    pub path: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveConflictHunkBody {
    pub repo: Option<String>,
    pub path: String,
    pub index: usize,
    pub choice: String,
    pub content: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathsBody {
    pub repo: Option<String>,
    #[serde(default)]
    pub paths: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitBody {
    pub repo: Option<String>,
    pub message: String,
}

pub(super) fn resolve_repo(
    state: &SharedState,
    project_id: &str,
    repo: Option<&str>,
) -> Result<String, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let root: String = conn
        .query_row(
            "SELECT path FROM projects WHERE id = ?1",
            params![project_id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| {
            ApiError::not_found(
                "PROJECT_NOT_FOUND",
                tr("Projeto não encontrado.", "Project not found."),
            )
        })?;
    match repo.map(str::trim).filter(|value| !value.is_empty()) {
        Some(reference) => find_project_repo(&conn, project_id, reference).map(|(_, path)| path),
        None => validate_project_path(&root).ok(),
    }
    .ok_or_else(|| {
        ApiError::not_found(
            "REPO_NOT_FOUND",
            tr(
                "Repositório não encontrado ou com caminho inválido.",
                "Repository not found or with an invalid path.",
            ),
        )
    })
}

fn git_error(code: &'static str, message: String) -> ApiError {
    if message == "NOT_A_GIT_REPO" {
        return ApiError::bad_request(
            "NOT_A_GIT_REPO",
            tr(
                "Este diretório não é um repositório Git.",
                "This directory is not a Git repository.",
            ),
        );
    }
    ApiError::bad_request(code, message)
}

pub async fn status(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Query(query): Query<RepoQuery>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let repo = resolve_repo(&state, &project_id, query.repo.as_deref())?;
    git_workspace::status(&repo)
        .await
        .map(|status| Json(json!(status)))
        .map_err(|message| git_error("GIT_STATUS_FAILED", message))
}

pub async fn tree(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Query(query): Query<TreeQuery>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let repo = resolve_repo(&state, &project_id, query.repo.as_deref())?;
    git_workspace::tree(&repo, &query.path)
        .await
        .map(|tree| Json(json!(tree)))
        .map_err(|message| git_error("GIT_TREE_FAILED", message))
}

pub async fn preview(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Query(query): Query<PreviewQuery>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let repo = resolve_repo(&state, &project_id, query.repo.as_deref())?;
    git_workspace::preview(&repo, &query.path)
        .await
        .map(|preview| Json(json!(preview)))
        .map_err(|message| git_error("GIT_PREVIEW_FAILED", message))
}

pub async fn diff(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Query(query): Query<DiffQuery>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let repo = resolve_repo(&state, &project_id, query.repo.as_deref())?;
    git_workspace::diff(&repo, &query.path, query.staged)
        .await
        .map(|diff| Json(json!(diff)))
        .map_err(|message| git_error("GIT_DIFF_UNAVAILABLE", message))
}

pub async fn conflict_hunks(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Query(query): Query<ConflictQuery>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let repo = resolve_repo(&state, &project_id, query.repo.as_deref())?;
    git_workspace::conflict_hunks(&repo, &query.path)
        .await
        .map(|result| Json(json!(result)))
        .map_err(|message| git_error("GIT_CONFLICTS_FAILED", message))
}

pub async fn resolve_conflict_hunk(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Json(body): Json<ResolveConflictHunkBody>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let repo = resolve_repo(&state, &project_id, body.repo.as_deref())?;
    git_workspace::resolve_conflict_hunk(
        &repo,
        &body.path,
        body.index,
        &body.choice,
        body.content.as_deref(),
    )
    .await
    .map(|result| Json(json!(result)))
    .map_err(|message| git_error("GIT_CONFLICT_RESOLUTION_FAILED", message))
}

pub async fn stage(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Json(body): Json<PathsBody>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let repo = resolve_repo(&state, &project_id, body.repo.as_deref())?;
    git_workspace::stage(&repo, &body.paths)
        .await
        .map(|result| Json(json!(result)))
        .map_err(|message| git_error("GIT_STAGE_FAILED", message))
}

pub async fn unstage(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Json(body): Json<PathsBody>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let repo = resolve_repo(&state, &project_id, body.repo.as_deref())?;
    git_workspace::unstage(&repo, &body.paths)
        .await
        .map(|_| Json(json!({ "ok": true })))
        .map_err(|message| git_error("GIT_UNSTAGE_FAILED", message))
}

pub async fn commit(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Json(body): Json<CommitBody>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let repo = resolve_repo(&state, &project_id, body.repo.as_deref())?;
    let made = git_workspace::commit(&repo, &body.message)
        .await
        .map_err(|message| git_error("GIT_COMMIT_FAILED", message))?;
    publish_event(
        &state,
        LumardEvent::new(
            "git.committed",
            None,
            json!({ "projectId": project_id, "repo": body.repo, "hash": made.hash }),
        ),
    );
    Ok(Json(json!(made)))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogQuery {
    pub repo: Option<String>,
    #[serde(default)]
    pub skip: usize,
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitQuery {
    pub repo: Option<String>,
    pub hash: String,
    pub path: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchBody {
    pub repo: Option<String>,
    pub name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncBody {
    pub repo: Option<String>,
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmBody {
    pub repo: Option<String>,
    #[serde(default)]
    pub confirm: bool,
}

fn require_confirm(confirm: bool) -> Result<(), ApiError> {
    if confirm {
        return Ok(());
    }
    Err(ApiError::bad_request(
        "CONFIRMATION_REQUIRED",
        tr(
            "Esta operação precisa de confirmação explícita (confirm: true).",
            "This operation needs explicit confirmation (confirm: true).",
        ),
    ))
}

pub async fn log(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Query(query): Query<LogQuery>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let repo = resolve_repo(&state, &project_id, query.repo.as_deref())?;
    git_workspace::log(&repo, query.skip, query.limit.unwrap_or(30))
        .await
        .map(|page| Json(json!(page)))
        .map_err(|message| git_error("GIT_LOG_FAILED", message))
}

pub async fn commit_detail(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Query(query): Query<CommitQuery>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let repo = resolve_repo(&state, &project_id, query.repo.as_deref())?;
    match query.path.as_deref() {
        Some(path) => git_workspace::commit_diff(&repo, &query.hash, path)
            .await
            .map(|diff| Json(json!(diff))),
        None => git_workspace::commit_files(&repo, &query.hash)
            .await
            .map(|files| Json(json!(files))),
    }
    .map_err(|message| git_error("GIT_COMMIT_UNAVAILABLE", message))
}

pub async fn branches(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Query(query): Query<RepoQuery>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let repo = resolve_repo(&state, &project_id, query.repo.as_deref())?;
    git_workspace::branches(&repo)
        .await
        .map(|list| Json(json!({ "branches": list })))
        .map_err(|message| git_error("GIT_BRANCHES_FAILED", message))
}

pub async fn switch_branch(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Json(body): Json<BranchBody>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let repo = resolve_repo(&state, &project_id, body.repo.as_deref())?;
    git_workspace::switch_branch(&repo, &body.name)
        .await
        .map(|_| Json(json!({ "ok": true })))
        .map_err(|message| git_error("GIT_SWITCH_FAILED", message))
}

pub async fn create_branch(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Json(body): Json<BranchBody>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let repo = resolve_repo(&state, &project_id, body.repo.as_deref())?;
    git_workspace::create_branch(&repo, &body.name)
        .await
        .map(|_| Json(json!({ "ok": true })))
        .map_err(|message| git_error("GIT_BRANCH_FAILED", message))
}

pub async fn fetch(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Json(body): Json<SyncBody>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    let repo = resolve_repo(&state, &project_id, body.repo.as_deref())?;
    git_workspace::fetch(&repo)
        .await
        .map(|result| Json(json!(result)))
        .map_err(|message| git_error("GIT_FETCH_FAILED", message))
}

pub async fn pull(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Json(body): Json<SyncBody>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    require_confirm(body.confirm)?;
    let repo = resolve_repo(&state, &project_id, body.repo.as_deref())?;
    let result = git_workspace::pull(&repo)
        .await
        .map_err(|message| git_error("GIT_PULL_FAILED", message))?;
    publish_event(
        &state,
        LumardEvent::new(
            "git.pulled",
            None,
            json!({ "projectId": project_id, "repo": body.repo }),
        ),
    );
    Ok(Json(json!(result)))
}

pub async fn push(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Json(body): Json<SyncBody>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    require_confirm(body.confirm)?;
    let repo = resolve_repo(&state, &project_id, body.repo.as_deref())?;
    let result = git_workspace::push(&repo)
        .await
        .map_err(|message| git_error("GIT_PUSH_FAILED", message))?;
    publish_event(
        &state,
        LumardEvent::new(
            "git.pushed",
            None,
            json!({ "projectId": project_id, "repo": body.repo }),
        ),
    );
    Ok(Json(json!(result)))
}

pub async fn operation_action(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Json(body): Json<ConfirmBody>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    require_confirm(body.confirm)?;
    let repo = resolve_repo(&state, &project_id, body.repo.as_deref())?;
    let result = git_workspace::operation_action(&repo, "continue")
        .await
        .map_err(|message| git_error("GIT_CONTINUE_FAILED", message))?;
    Ok(Json(json!(result)))
}

pub async fn operation_abort(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Json(body): Json<ConfirmBody>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    require_confirm(body.confirm)?;
    let repo = resolve_repo(&state, &project_id, body.repo.as_deref())?;
    let result = git_workspace::operation_action(&repo, "abort")
        .await
        .map_err(|message| git_error("GIT_ABORT_FAILED", message))?;
    Ok(Json(json!(result)))
}

pub async fn stash(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Json(body): Json<ConfirmBody>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    require_confirm(body.confirm)?;
    let repo = resolve_repo(&state, &project_id, body.repo.as_deref())?;
    git_workspace::stash(&repo)
        .await
        .map(|result| Json(json!(result)))
        .map_err(|message| git_error("GIT_STASH_FAILED", message))
}

pub async fn discard(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Json(body): Json<ConfirmBody>,
) -> Result<Json<Value>, ApiError> {
    enabled(&state)?;
    require_confirm(body.confirm)?;
    let repo = resolve_repo(&state, &project_id, body.repo.as_deref())?;
    git_workspace::discard(&repo)
        .await
        .map(|result| Json(json!(result)))
        .map_err(|message| git_error("GIT_DISCARD_FAILED", message))
}

pub async fn resolve_with_agent(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> Result<(axum::http::StatusCode, Json<Value>), ApiError> {
    enabled(&state)?;
    let repo = resolve_repo(
        &state,
        &project_id,
        body.get("repo").and_then(Value::as_str),
    )?;
    let status = git_workspace::status(&repo)
        .await
        .map_err(|message| git_error("GIT_STATUS_FAILED", message))?;
    if !status.files.iter().any(|file| file.conflicted) {
        return Err(ApiError::bad_request(
            "NO_CONFLICTS",
            tr(
                "Não há arquivos em conflito neste repositório.",
                "There are no conflicted files in this repository.",
            ),
        ));
    }
    let agent = body.get("agent").and_then(Value::as_str).unwrap_or("codex");
    let isolated = body
        .get("isolated")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let context = git_workspace::conflict_context(&repo, &status);
    let conflict_paths: Vec<String> = status
        .files
        .iter()
        .filter(|file| file.conflicted && git_workspace::safe_conflict_path(&file.path))
        .map(|file| file.path.clone())
        .collect();
    if conflict_paths.is_empty() {
        return Err(ApiError::bad_request(
            "NO_SAFE_CONFLICTS",
            tr(
                "Não há arquivos de conflito seguros para delegar.",
                "There are no conflicted files that are safe to delegate.",
            ),
        ));
    }
    let mut input = json!({
        "project": project_id,
        "agent": agent,
        "isolated": isolated,
        "conflictPaths": if isolated { conflict_paths.clone() } else { Vec::new() },
        "objective": if isolated { tr("Resolva os conflitos Git no worktree isolado. Os arquivos com marcadores foram copiados para esse worktree; use-os como fonte e edite os arquivos para preservar a intenção dos dois lados.", "Resolve the Git conflicts in the isolated worktree. The files with markers were copied to that worktree; use them as the source and edit the files to preserve the intent of both sides.") } else { tr("Resolva os conflitos Git na árvore atual. Edite os arquivos mantendo a intenção dos dois lados e remova os marcadores.", "Resolve the Git conflicts in the current tree. Edit the files keeping the intent of both sides and remove the markers.") },
        "acceptance": [tr("Todos os marcadores de conflito foram removidos", "All conflict markers were removed"), tr("A resolução preserva as mudanças válidas dos dois lados", "The resolution preserves the valid changes of both sides"), tr("Não finalize o merge/rebase nem faça push ou deploy", "Do not finish the merge/rebase and do not push or deploy")],
        "context": context,
        "autoChecks": false
    });
    if let Some(repo_id) = body.get("repo").and_then(Value::as_str) {
        input["repo"] = json!(repo_id);
    }
    let Some((_, outcome)) =
        execute_audited_tool(&state, "agent.delegate", input, None, None, false).await
    else {
        return Err(ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "TOOL_NOT_FOUND",
            tr(
                "A delegação não está disponível.",
                "Delegation is not available.",
            ),
        ));
    };
    match outcome {
        crate::tool_sdk::ToolOutcome::Ok { data, .. } => {
            Ok((axum::http::StatusCode::CREATED, Json(data)))
        }
        crate::tool_sdk::ToolOutcome::Err { code, message, .. } => {
            Err(ApiError::bad_request(code, &message))
        }
    }
}
