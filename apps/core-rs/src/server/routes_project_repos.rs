use lumard_language::tr;
use std::path::{Path as FsPath, PathBuf};

use axum::extract::{Path, State};
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::events::bus::LumardEvent;
use crate::local::project_path::validate_project_path;
use crate::tools::run_git;
use crate::util::{new_id, now};

use super::error::ApiError;
use super::{publish_event, SharedState};

const DISCOVERY_MAX_DEPTH: usize = 2;
const DISCOVERY_MAX_REPOS: usize = 40;
const SKIPPED_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    "vendor",
    "venv",
    "__pycache__",
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRepo {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub path: String,
    pub repository_url: Option<String>,
    pub default_branch: Option<String>,
    pub preferred_agent: Option<String>,
    pub position: i64,
    pub created_at: String,
    pub updated_at: String,
}

impl ProjectRepo {
    fn from_row(row: &rusqlite::Row) -> rusqlite::Result<ProjectRepo> {
        Ok(ProjectRepo {
            id: row.get("id")?,
            project_id: row.get("project_id")?,
            name: row.get("name")?,
            path: row.get("path")?,
            repository_url: row.get("repository_url")?,
            default_branch: row.get("default_branch")?,
            preferred_agent: row.get("preferred_agent")?,
            position: row.get("position")?,
            created_at: row.get("created_at")?,
            updated_at: row.get("updated_at")?,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoInput {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub repository_url: Option<String>,
    #[serde(default)]
    pub default_branch: Option<String>,
    #[serde(default)]
    pub preferred_agent: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateRepoInput {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub repository_url: Option<String>,
    #[serde(default)]
    pub default_branch: Option<String>,
    #[serde(default)]
    pub preferred_agent: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredRepo {
    pub name: String,
    pub path: String,
    pub repository_url: Option<String>,
    pub default_branch: Option<String>,
    pub already_registered: bool,
}

fn blank_to_none(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn project_root(conn: &rusqlite::Connection, project_id: &str) -> Result<String, ApiError> {
    conn.query_row(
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
    })
}

fn validate_repo_path(root: &str, input: &str) -> Result<String, ApiError> {
    let path = validate_project_path(input.trim()).map_err(|code| {
        ApiError::bad_request(
            if code == "PROJECT_PATH_NOT_OWNED" { "PROJECT_PATH_NOT_OWNED" } else { "PROJECT_PATH_NOT_ALLOWED" },
            tr("O caminho precisa ser um diretório existente, específico e pertencente ao usuário atual.", "The path must be an existing, specific directory owned by the current user."),
        )
    })?;
    if !FsPath::new(&path).starts_with(root) {
        return Err(ApiError::bad_request(
            "REPO_OUTSIDE_PROJECT",
            tr(
                "O repositório precisa estar dentro do diretório do projeto.",
                "The repository must be inside the project directory.",
            ),
        ));
    }
    Ok(path)
}

fn validate_fields(
    name: &str,
    repository_url: &Option<String>,
    preferred_agent: &Option<String>,
) -> Result<(), ApiError> {
    if name.is_empty() || name.chars().count() > 80 {
        return Err(ApiError::invalid_request(tr(
            "name deve ter entre 1 e 80 caracteres",
            "name must have between 1 and 80 characters",
        )));
    }
    if let Some(agent) = preferred_agent {
        if agent != "claude" && agent != "codex" {
            return Err(ApiError::invalid_request(tr(
                "preferredAgent inválido",
                "invalid preferredAgent",
            )));
        }
    }
    if let Some(url) = repository_url {
        if crate::github::parse_repo(url).is_none() {
            return Err(ApiError::invalid_request(tr(
                "repositoryUrl não é uma URL do GitHub reconhecida",
                "repositoryUrl is not a recognized GitHub URL",
            )));
        }
    }
    Ok(())
}

pub async fn list_repos(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
) -> Result<Json<Vec<ProjectRepo>>, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    project_root(&conn, &project_id)?;
    let mut stmt =
        conn.prepare("SELECT * FROM project_repos WHERE project_id = ?1 ORDER BY position, name")?;
    let repos = stmt
        .query_map(params![project_id], ProjectRepo::from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(repos))
}

pub async fn create_repo(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    Json(input): Json<RepoInput>,
) -> Result<(axum::http::StatusCode, Json<ProjectRepo>), ApiError> {
    let name = input.name.trim().to_string();
    let repository_url = blank_to_none(input.repository_url);
    let default_branch = blank_to_none(input.default_branch);
    validate_fields(&name, &repository_url, &input.preferred_agent)?;

    let root = {
        let conn = state.db.lock().expect("db mutex poisoned");
        project_root(&conn, &project_id)?
    };
    let path = validate_repo_path(&root, &input.path)?;

    let timestamp = now();
    let mut repo = ProjectRepo {
        id: new_id(),
        project_id: project_id.clone(),
        name,
        path,
        repository_url,
        default_branch,
        preferred_agent: input.preferred_agent,
        position: 0,
        created_at: timestamp.clone(),
        updated_at: timestamp,
    };

    {
        let conn = state.db.lock().expect("db mutex poisoned");
        let clash: Option<String> = conn
            .query_row(
                "SELECT id FROM project_repos WHERE project_id = ?1 AND path = ?2",
                params![project_id, repo.path],
                |row| row.get(0),
            )
            .optional()?;
        if clash.is_some() {
            return Err(ApiError::conflict(
                "REPO_ALREADY_REGISTERED",
                tr(
                    "Este repositório já está no projeto.",
                    "This repository is already in the project.",
                ),
            ));
        }
        repo.position = conn.query_row(
            "SELECT COALESCE(MAX(position) + 1, 0) FROM project_repos WHERE project_id = ?1",
            params![project_id],
            |row| row.get(0),
        )?;
        conn.execute(
            "INSERT INTO project_repos (id, project_id, name, path, repository_url, default_branch, preferred_agent, position, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![repo.id, repo.project_id, repo.name, repo.path, repo.repository_url, repo.default_branch, repo.preferred_agent, repo.position, repo.created_at, repo.updated_at],
        )?;
    }

    publish_event(
        &state,
        LumardEvent::new(
            "project.changed",
            None,
            json!({ "action": "repo_added", "projectId": project_id, "repoId": repo.id }),
        ),
    );
    Ok((axum::http::StatusCode::CREATED, Json(repo)))
}

pub async fn update_repo(
    State(state): State<SharedState>,
    Path((project_id, repo_id)): Path<(String, String)>,
    Json(input): Json<UpdateRepoInput>,
) -> Result<Json<ProjectRepo>, ApiError> {
    let mut repo = {
        let conn = state.db.lock().expect("db mutex poisoned");
        conn.query_row(
            "SELECT * FROM project_repos WHERE id = ?1 AND project_id = ?2",
            params![repo_id, project_id],
            ProjectRepo::from_row,
        )
        .optional()?
        .ok_or_else(|| {
            ApiError::not_found(
                "REPO_NOT_FOUND",
                tr("Repositório não encontrado.", "Repository not found."),
            )
        })?
    };

    if let Some(name) = input.name {
        repo.name = name.trim().to_string();
    }
    if input.repository_url.is_some() {
        repo.repository_url = blank_to_none(input.repository_url);
    }
    if input.default_branch.is_some() {
        repo.default_branch = blank_to_none(input.default_branch);
    }
    if input.preferred_agent.is_some() {
        repo.preferred_agent = blank_to_none(input.preferred_agent);
    }
    validate_fields(&repo.name, &repo.repository_url, &repo.preferred_agent)?;
    repo.updated_at = now();

    {
        let conn = state.db.lock().expect("db mutex poisoned");
        conn.execute(
            "UPDATE project_repos SET name=?1, repository_url=?2, default_branch=?3, preferred_agent=?4, updated_at=?5 WHERE id=?6",
            params![repo.name, repo.repository_url, repo.default_branch, repo.preferred_agent, repo.updated_at, repo.id],
        )?;
    }

    publish_event(
        &state,
        LumardEvent::new(
            "project.changed",
            None,
            json!({ "action": "repo_updated", "projectId": project_id, "repoId": repo.id }),
        ),
    );
    Ok(Json(repo))
}

pub async fn delete_repo(
    State(state): State<SharedState>,
    Path((project_id, repo_id)): Path<(String, String)>,
) -> Result<axum::http::StatusCode, ApiError> {
    let removed = {
        let conn = state.db.lock().expect("db mutex poisoned");
        conn.execute(
            "DELETE FROM project_repos WHERE id = ?1 AND project_id = ?2",
            params![repo_id, project_id],
        )?
    };
    if removed == 0 {
        return Err(ApiError::not_found(
            "REPO_NOT_FOUND",
            tr("Repositório não encontrado.", "Repository not found."),
        ));
    }
    publish_event(
        &state,
        LumardEvent::new(
            "project.changed",
            None,
            json!({ "action": "repo_removed", "projectId": project_id, "repoId": repo_id }),
        ),
    );
    Ok(axum::http::StatusCode::NO_CONTENT)
}

fn find_git_dirs(root: &FsPath) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if dir.join(".git").exists() {
            found.push(dir);
            continue;
        }
        if depth >= DISCOVERY_MAX_DEPTH {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let file_name = entry.file_name().to_string_lossy().into_owned();
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if !is_dir || file_name.starts_with('.') || SKIPPED_DIRS.contains(&file_name.as_str()) {
                continue;
            }
            stack.push((entry.path(), depth + 1));
        }
    }
    found.sort();
    found.truncate(DISCOVERY_MAX_REPOS);
    found
}

pub async fn discover_repos(
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
) -> Result<Json<Vec<DiscoveredRepo>>, ApiError> {
    let (root, registered) = {
        let conn = state.db.lock().expect("db mutex poisoned");
        let root = project_root(&conn, &project_id)?;
        let mut stmt = conn.prepare("SELECT path FROM project_repos WHERE project_id = ?1")?;
        let registered = stmt
            .query_map(params![project_id], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        (root, registered)
    };

    let scan_root = PathBuf::from(&root);
    let dirs = tokio::task::spawn_blocking(move || find_git_dirs(&scan_root))
        .await
        .map_err(|error| ApiError::internal(error.to_string()))?;

    let mut discovered = Vec::with_capacity(dirs.len());
    for dir in dirs {
        let path = dir.to_string_lossy().into_owned();
        let name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.clone());
        let repository_url = run_git(&path, &["remote", "get-url", "origin"])
            .await
            .ok()
            .map(|out| out.trim().to_string())
            .filter(|url| crate::github::parse_repo(url).is_some());
        let default_branch = run_git(&path, &["rev-parse", "--abbrev-ref", "HEAD"])
            .await
            .ok()
            .map(|out| out.trim().to_string())
            .filter(|branch| !branch.is_empty() && branch != "HEAD");
        let already_registered = registered.contains(&path);
        discovered.push(DiscoveredRepo {
            name,
            path,
            repository_url,
            default_branch,
            already_registered,
        });
    }
    Ok(Json(discovered))
}
