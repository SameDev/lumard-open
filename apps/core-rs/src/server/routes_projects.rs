use lumard_language::tr;
use std::path::{Path as FsPath, PathBuf};

use axum::extract::{Path, State};
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::fs;

use crate::events::bus::LumardEvent;
use crate::local::project_path::validate_project_path;
use crate::util::{new_id, now};

use super::error::ApiError;
use super::{publish_event, SharedState};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub path: String,
    pub repository_url: Option<String>,
    pub default_branch: Option<String>,
    pub preferred_agent: Option<String>,
    pub obsidian_note_path: Option<String>,
    pub settings_json: Option<String>,
    pub group_path: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl Project {
    fn from_row(row: &rusqlite::Row) -> rusqlite::Result<Project> {
        Ok(Project {
            id: row.get("id")?,
            slug: row.get("slug")?,
            name: row.get("name")?,
            path: row.get("path")?,
            repository_url: row.get("repository_url")?,
            default_branch: row.get("default_branch")?,
            preferred_agent: row.get("preferred_agent")?,
            obsidian_note_path: row.get("obsidian_note_path")?,
            settings_json: row.get("settings_json")?,
            group_path: row.get("group_path")?,
            created_at: row.get("created_at")?,
            updated_at: row.get("updated_at")?,
        })
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectFile {
    pub id: String,
    pub project_id: String,
    pub file_name: String,
    pub size_bytes: i64,
    pub mime_type: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterProjectInput {
    pub slug: String,
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub repository_url: Option<String>,
    #[serde(default)]
    pub default_branch: Option<String>,
    #[serde(default)]
    pub preferred_agent: Option<String>,
    #[serde(default)]
    pub obsidian_note_path: Option<String>,
    #[serde(default)]
    pub group_path: Option<String>,
}

const MAX_GROUP_DEPTH: usize = 4;
const MAX_GROUP_SEGMENT_CHARS: usize = 40;

fn normalize_group_path(raw: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(raw) = raw else { return Ok(None) };
    let segments: Vec<&str> = raw
        .split('/')
        .map(str::trim)
        .filter(|segment| !segment.is_empty())
        .collect();
    if segments.is_empty() {
        return Ok(None);
    }
    if segments.len() > MAX_GROUP_DEPTH
        || segments
            .iter()
            .any(|segment| segment.chars().count() > MAX_GROUP_SEGMENT_CHARS)
    {
        return Err(ApiError::invalid_request(tr(
            "groupPath aceita até 4 níveis de até 40 caracteres",
            "groupPath takes up to 4 levels of up to 40 characters",
        )));
    }
    Ok(Some(segments.join("/")))
}

fn is_valid_slug(slug: &str) -> bool {
    if slug.is_empty() {
        return false;
    }
    slug.split('-').all(|part| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    })
}

pub async fn list_projects(
    State(state): State<SharedState>,
) -> Result<Json<Vec<Project>>, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let mut stmt = conn.prepare("SELECT * FROM projects ORDER BY created_at DESC")?;
    let projects = stmt
        .query_map([], Project::from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(projects))
}

pub async fn create_project(
    State(state): State<SharedState>,
    Json(input): Json<RegisterProjectInput>,
) -> Result<(axum::http::StatusCode, Json<Project>), ApiError> {
    let slug = input.slug.trim().to_string();
    if !is_valid_slug(&slug) {
        return Err(ApiError::invalid_request(tr(
            "slug inválido",
            "invalid slug",
        )));
    }
    let name = input.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(ApiError::invalid_request(tr(
            "name deve ter entre 1 e 120 caracteres",
            "name must have between 1 and 120 characters",
        )));
    }
    if input.path.trim().is_empty() {
        return Err(ApiError::invalid_request(tr(
            "path é obrigatório",
            "path is required",
        )));
    }
    if let Some(ref agent) = input.preferred_agent {
        if agent != "claude" && agent != "codex" {
            return Err(ApiError::invalid_request(tr(
                "preferredAgent inválido",
                "invalid preferredAgent",
            )));
        }
    }
    if let Some(ref repository_url) = input.repository_url {
        if crate::github::parse_repo(repository_url).is_none() {
            return Err(ApiError::invalid_request(tr(
                "repositoryUrl não é uma URL do GitHub reconhecida",
                "repositoryUrl is not a recognized GitHub URL",
            )));
        }
    }

    {
        let conn = state.db.lock().expect("db mutex poisoned");
        let clash: Option<String> = conn
            .query_row(
                "SELECT id FROM projects WHERE slug = ?1",
                params![slug],
                |row| row.get(0),
            )
            .optional()?;
        if clash.is_some() {
            return Err(ApiError::conflict(
                "PROJECT_ALREADY_REGISTERED",
                tr(
                    "Já existe um projeto com este slug.",
                    "A project with this slug already exists.",
                ),
            ));
        }
    }

    let project_path = validate_project_path(input.path.trim()).map_err(|code| {
        ApiError::bad_request(
            if code == "PROJECT_PATH_NOT_OWNED" { "PROJECT_PATH_NOT_OWNED" } else { "PROJECT_PATH_NOT_ALLOWED" },
            tr("O caminho precisa ser um diretório existente, específico e pertencente ao usuário atual.", "The path must be an existing, specific directory owned by the current user."),
        )
    })?;

    let group_path = normalize_group_path(input.group_path)?;

    let timestamp = now();
    let project = Project {
        id: new_id(),
        slug,
        name,
        path: project_path,
        repository_url: input.repository_url,
        default_branch: input.default_branch,
        preferred_agent: input.preferred_agent,
        obsidian_note_path: input.obsidian_note_path,
        settings_json: None,
        group_path,
        created_at: timestamp.clone(),
        updated_at: timestamp,
    };

    {
        let conn = state.db.lock().expect("db mutex poisoned");
        conn.execute(
            "INSERT INTO projects (id, slug, name, path, repository_url, default_branch, preferred_agent, obsidian_note_path, settings_json, group_path, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            params![project.id, project.slug, project.name, project.path, project.repository_url, project.default_branch, project.preferred_agent, project.obsidian_note_path, project.settings_json, project.group_path, project.created_at, project.updated_at],
        )?;
    }

    publish_event(
        &state,
        LumardEvent::new(
            "project.changed",
            None,
            json!({ "action": "registered", "projectId": project.id, "name": project.name }),
        ),
    );
    Ok((axum::http::StatusCode::CREATED, Json(project)))
}

pub async fn get_project(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<Json<Project>, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let project = conn
        .query_row(
            "SELECT * FROM projects WHERE id = ?1",
            params![id],
            Project::from_row,
        )
        .optional()?
        .ok_or_else(|| {
            ApiError::not_found(
                "PROJECT_NOT_FOUND",
                tr("Projeto não encontrado.", "Project not found."),
            )
        })?;
    Ok(Json(project))
}

pub async fn resume_project(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let snapshot = crate::project_resume::snapshot(&conn, Some(&id))?.ok_or_else(|| {
        ApiError::not_found(
            "PROJECT_NOT_FOUND",
            tr("Projeto não encontrado.", "Project not found."),
        )
    })?;
    Ok(Json(snapshot))
}

pub async fn list_context_files(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<ProjectFile>>, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let exists: Option<String> = conn
        .query_row(
            "SELECT id FROM projects WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()?;
    if exists.is_none() {
        return Err(ApiError::not_found(
            "PROJECT_NOT_FOUND",
            tr("Projeto não encontrado.", "Project not found."),
        ));
    }
    let mut stmt = conn.prepare("SELECT id, project_id, file_name, size_bytes, mime_type, created_at FROM project_files WHERE project_id = ?1 ORDER BY created_at DESC")?;
    let files = stmt
        .query_map(params![id], |row| {
            Ok(ProjectFile {
                id: row.get(0)?,
                project_id: row.get(1)?,
                file_name: row.get(2)?,
                size_bytes: row.get(3)?,
                mime_type: row.get(4)?,
                created_at: row.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(files))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadProjectFileInput {
    pub file_name: String,
    pub content: String,
    #[serde(default)]
    pub mime_type: Option<String>,
}

/// Mirrors safeContextFileName in server.ts: strip to a basename and replace
/// any character outside [a-zA-Z0-9._-], rejecting empty/"."/"..".
fn safe_context_file_name(file_name: &str) -> Result<String, ApiError> {
    let base = FsPath::new(file_name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let sanitized: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    if sanitized.is_empty() || sanitized == "." || sanitized == ".." {
        return Err(ApiError::bad_request(
            "CONTEXT_FILE_NAME_INVALID",
            tr(
                "O nome do arquivo não é válido.",
                "The file name is not valid.",
            ),
        ));
    }
    Ok(sanitized)
}

pub async fn upload_context_file(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(input): Json<UploadProjectFileInput>,
) -> Result<(axum::http::StatusCode, Json<ProjectFile>), ApiError> {
    let project_id = {
        let conn = state.db.lock().expect("db mutex poisoned");
        conn.query_row(
            "SELECT id FROM projects WHERE id = ?1",
            params![id],
            |row| row.get::<_, String>(0),
        )
        .optional()?
        .ok_or_else(|| {
            ApiError::not_found(
                "PROJECT_NOT_FOUND",
                tr("Projeto não encontrado.", "Project not found."),
            )
        })?
    };

    if input.file_name.trim().is_empty() || input.file_name.chars().count() > 255 {
        return Err(ApiError::invalid_request(tr(
            "fileName deve ter entre 1 e 255 caracteres",
            "fileName must have between 1 and 255 characters",
        )));
    }
    let file_name = safe_context_file_name(&input.file_name)?;

    let size_bytes = input.content.len() as i64;
    if size_bytes > 2_000_000 {
        return Err(ApiError::new(
            axum::http::StatusCode::PAYLOAD_TOO_LARGE,
            "CONTEXT_FILE_TOO_LARGE",
            tr(
                "O arquivo de contexto deve ter no máximo 2 MB.",
                "The context file must be at most 2 MB.",
            ),
        ));
    }

    let file_id = new_id();
    let storage_dir: PathBuf = state
        .config
        .data_dir
        .join("projects")
        .join(&project_id)
        .join("context");
    let storage_path = storage_dir.join(format!("{file_id}-{file_name}"));

    fs::create_dir_all(&storage_dir)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&storage_dir, std::fs::Permissions::from_mode(0o700)).await;
    }
    fs::write(&storage_path, &input.content)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&storage_path, std::fs::Permissions::from_mode(0o600)).await;
    }

    let created_at = now();
    {
        let conn = state.db.lock().expect("db mutex poisoned");
        conn.execute(
            "INSERT INTO project_files (id, project_id, file_name, storage_path, size_bytes, mime_type, created_at) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![file_id, project_id, file_name, storage_path.to_string_lossy(), size_bytes, input.mime_type, created_at],
        )?;
    }

    Ok((
        axum::http::StatusCode::CREATED,
        Json(ProjectFile {
            id: file_id,
            project_id,
            file_name,
            size_bytes,
            mime_type: input.mime_type,
            created_at,
        }),
    ))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProjectInput {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub repository_url: Option<String>,
    #[serde(default)]
    pub default_branch: Option<String>,
    #[serde(default)]
    pub group_path: Option<String>,
}

fn blank_to_none(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

pub async fn update_project(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(input): Json<UpdateProjectInput>,
) -> Result<Json<Project>, ApiError> {
    let mut project = {
        let conn = state.db.lock().expect("db mutex poisoned");
        conn.query_row(
            "SELECT * FROM projects WHERE id = ?1",
            params![id],
            Project::from_row,
        )
        .optional()?
        .ok_or_else(|| {
            ApiError::not_found(
                "PROJECT_NOT_FOUND",
                tr("Projeto não encontrado.", "Project not found."),
            )
        })?
    };

    if let Some(name) = input.name {
        let name = name.trim().to_string();
        if name.is_empty() || name.chars().count() > 120 {
            return Err(ApiError::invalid_request(tr(
                "name deve ter entre 1 e 120 caracteres",
                "name must have between 1 and 120 characters",
            )));
        }
        project.name = name;
    }
    if let Some(path) = input.path {
        project.path = validate_project_path(path.trim()).map_err(|code| {
            ApiError::bad_request(
                if code == "PROJECT_PATH_NOT_OWNED" { "PROJECT_PATH_NOT_OWNED" } else { "PROJECT_PATH_NOT_ALLOWED" },
                tr("O caminho precisa ser um diretório existente, específico e pertencente ao usuário atual.", "The path must be an existing, specific directory owned by the current user."),
            )
        })?;
    }
    if input.repository_url.is_some() {
        let repository_url = blank_to_none(input.repository_url);
        if let Some(ref url) = repository_url {
            if crate::github::parse_repo(url).is_none() {
                return Err(ApiError::invalid_request(tr(
                    "repositoryUrl não é uma URL do GitHub reconhecida",
                    "repositoryUrl is not a recognized GitHub URL",
                )));
            }
        }
        project.repository_url = repository_url;
    }
    if input.default_branch.is_some() {
        project.default_branch = blank_to_none(input.default_branch);
    }
    if input.group_path.is_some() {
        project.group_path = normalize_group_path(input.group_path)?;
    }
    project.updated_at = now();

    {
        let conn = state.db.lock().expect("db mutex poisoned");
        conn.execute(
            "UPDATE projects SET name=?1, path=?2, repository_url=?3, default_branch=?4, group_path=?5, updated_at=?6 WHERE id=?7",
            params![project.name, project.path, project.repository_url, project.default_branch, project.group_path, project.updated_at, project.id],
        )?;
    }

    publish_event(
        &state,
        LumardEvent::new(
            "project.changed",
            None,
            json!({ "action": "updated", "projectId": project.id, "name": project.name }),
        ),
    );
    Ok(Json(project))
}

pub async fn delete_project(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<axum::http::StatusCode, ApiError> {
    let name = {
        let conn = state.db.lock().expect("db mutex poisoned");
        let name: String = conn
            .query_row(
                "SELECT name FROM projects WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| {
                ApiError::not_found(
                    "PROJECT_NOT_FOUND",
                    tr("Projeto não encontrado.", "Project not found."),
                )
            })?;
        conn.execute(
            "UPDATE sessions SET project_id=NULL WHERE project_id=?1",
            params![id],
        )?;
        conn.execute(
            "UPDATE tasks SET project_id=NULL WHERE project_id=?1",
            params![id],
        )?;
        conn.execute(
            "UPDATE jobs SET project_id=NULL WHERE project_id=?1",
            params![id],
        )?;
        conn.execute("DELETE FROM project_files WHERE project_id=?1", params![id])?;
        conn.execute("DELETE FROM projects WHERE id=?1", params![id])?;
        name
    };
    let _ = fs::remove_dir_all(state.config.data_dir.join("projects").join(&id)).await;

    publish_event(
        &state,
        LumardEvent::new(
            "project.changed",
            None,
            json!({ "action": "deleted", "projectId": id, "name": name }),
        ),
    );
    Ok(axum::http::StatusCode::NO_CONTENT)
}
