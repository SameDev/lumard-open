use lumard_language::tr;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;
use thiserror::Error;

use crate::config::Config;
use crate::undo::{UndoError, UndoStore};

#[derive(Debug, Error)]
pub enum ObsidianError {
    #[error("OBSIDIAN_NOT_CONFIGURED")]
    NotConfigured,
    #[error("{}", tr("nota não encontrada", "note not found"))]
    NotFound,
    #[error("{}", tr("caminho de nota inválido", "invalid note path"))]
    InvalidPath,
    #[error(transparent)]
    Write(#[from] UndoError),
    #[error(
        "{}",
        tr(
            "não foi possível acessar o vault do Obsidian",
            "could not access the Obsidian vault"
        )
    )]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsidianNote {
    pub path: String,
    pub title: String,
    pub size_bytes: u64,
    pub modified_at: String,
}

#[derive(Debug, Clone)]
pub struct ObsidianClient {
    pub configured: bool,
    vault: PathBuf,
}

impl ObsidianClient {
    pub fn from_config(config: &Config) -> Self {
        let vault = PathBuf::from(&config.obsidian_vault_path);
        Self {
            configured: !config.obsidian_vault_path.is_empty() && vault.is_dir(),
            vault,
        }
    }

    pub fn vault_path(&self) -> Option<&Path> {
        self.configured.then_some(self.vault.as_path())
    }

    fn root(&self) -> Result<&Path, ObsidianError> {
        if self.configured {
            Ok(&self.vault)
        } else {
            Err(ObsidianError::NotConfigured)
        }
    }

    fn safe_path(&self, value: &str) -> Result<PathBuf, ObsidianError> {
        let root = self.root()?;
        let path = Path::new(value.trim());
        if value.is_empty()
            || path.is_absolute()
            || path.components().any(|component| {
                matches!(
                    component,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
            || !value.to_ascii_lowercase().ends_with(".md")
            || value.len() > 500
        {
            return Err(ObsidianError::InvalidPath);
        }
        Ok(root.join(path))
    }

    pub async fn list_notes(&self) -> Result<Vec<ObsidianNote>, ObsidianError> {
        self.list_notes_limited(usize::MAX).await
    }

    pub async fn list_notes_limited(
        &self,
        limit: usize,
    ) -> Result<Vec<ObsidianNote>, ObsidianError> {
        let root = self.root()?.to_path_buf();
        let mut notes = Vec::new();
        let mut stack = vec![root.clone()];
        while let Some(directory) = stack.pop() {
            if notes.len() >= limit {
                break;
            }
            let mut entries = tokio::fs::read_dir(&directory).await?;
            while let Some(entry) = entries.next_entry().await? {
                if notes.len() >= limit {
                    break;
                }
                let path = entry.path();
                if path
                    .file_name()
                    .and_then(|v| v.to_str())
                    .is_some_and(|name| name.starts_with('.'))
                {
                    continue;
                }
                if entry.file_type().await?.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path
                    .extension()
                    .and_then(|v| v.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
                {
                    let metadata = entry.metadata().await?;
                    let relative = path
                        .strip_prefix(&root)
                        .map_err(|_| ObsidianError::InvalidPath)?
                        .to_string_lossy()
                        .replace(std::path::MAIN_SEPARATOR, "/");
                    let title = path
                        .file_stem()
                        .and_then(|v| v.to_str())
                        .unwrap_or("Nota")
                        .to_string();
                    notes.push(ObsidianNote {
                        path: relative,
                        title,
                        size_bytes: metadata.len(),
                        modified_at: metadata
                            .modified()
                            .map(chrono::DateTime::<chrono::Utc>::from)
                            .map(|date| date.to_rfc3339())
                            .unwrap_or_default(),
                    });
                }
            }
        }
        notes.sort_by(|left, right| left.path.cmp(&right.path));
        Ok(notes)
    }

    pub async fn read_note(&self, path: &str) -> Result<String, ObsidianError> {
        let target = self.safe_path(path)?;
        let canonical = tokio::fs::canonicalize(&target).await.map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                ObsidianError::NotFound
            } else {
                ObsidianError::Io(error)
            }
        })?;
        if !canonical.starts_with(self.root()?) {
            return Err(ObsidianError::InvalidPath);
        }
        let metadata = tokio::fs::metadata(&canonical).await?;
        if !metadata.is_file() || metadata.len() > 2_000_000 {
            return Err(ObsidianError::InvalidPath);
        }
        Ok(tokio::fs::read_to_string(canonical).await?)
    }

    pub async fn search(&self, query: &str) -> Result<Vec<ObsidianNote>, ObsidianError> {
        let needle = query.trim().to_ascii_lowercase();
        if needle.len() < 2 || needle.len() > 200 {
            return Err(ObsidianError::InvalidPath);
        }
        let notes = self.list_notes().await?;
        let mut matches = Vec::new();
        for note in notes.into_iter().take(500) {
            if note.title.to_ascii_lowercase().contains(&needle)
                || self
                    .read_note(&note.path)
                    .await
                    .map(|content| content.to_ascii_lowercase().contains(&needle))
                    .unwrap_or(false)
            {
                matches.push(note);
            }
            if matches.len() >= 50 {
                break;
            }
        }
        Ok(matches)
    }

    pub async fn write_note(
        &self,
        undo: &UndoStore,
        tool: &'static str,
        path: &str,
        content: &str,
    ) -> Result<ObsidianNote, ObsidianError> {
        let target = self.safe_path(path)?;
        let root = self.root()?.to_path_buf();
        tokio::fs::create_dir_all(target.parent().ok_or(ObsidianError::InvalidPath)?).await?;
        let parent =
            tokio::fs::canonicalize(target.parent().ok_or(ObsidianError::InvalidPath)?).await?;
        if !parent.starts_with(&root) {
            return Err(ObsidianError::InvalidPath);
        }
        if content.len() > 2_000_000 {
            return Err(ObsidianError::InvalidPath);
        }
        if let Ok(resolved) = tokio::fs::canonicalize(&target).await {
            if !resolved.starts_with(&root) {
                return Err(ObsidianError::InvalidPath);
            }
        }
        undo.write(tool, &target, content).await?;
        let metadata = tokio::fs::metadata(&target).await?;
        Ok(ObsidianNote {
            path: path.replace(std::path::MAIN_SEPARATOR, "/"),
            title: target
                .file_stem()
                .and_then(|v| v.to_str())
                .unwrap_or("Nota")
                .to_string(),
            size_bytes: metadata.len(),
            modified_at: metadata
                .modified()
                .map(chrono::DateTime::<chrono::Utc>::from)
                .map(|date| date.to_rfc3339())
                .unwrap_or_default(),
        })
    }
}
