use lumard_language::tr;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Workspace for ad hoc agent terminals. It is never a registered project.
pub fn directory(data_dir: &Path) -> Result<PathBuf, String> {
    let path = data_dir.join("scratchpad");
    fs::create_dir_all(&path).map_err(|error| error.to_string())?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700))
        .map_err(|error| error.to_string())?;
    fs::canonicalize(path).map_err(|error| error.to_string())
}

/// Each delegated task gets its own Git baseline, so its review can show
/// exactly which files that agent created or changed.
pub async fn task_directory(data_dir: &Path, run_id: &str) -> Result<PathBuf, String> {
    if run_id.is_empty()
        || !run_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return Err(tr(
            "Identificador da tarefa inválido.",
            "Invalid task identifier.",
        )
        .to_string());
    }
    let root = directory(data_dir)?;
    let path = root.join("tasks").join(run_id);
    fs::create_dir_all(&path).map_err(|error| error.to_string())?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700))
        .map_err(|error| error.to_string())?;
    let path = fs::canonicalize(path).map_err(|error| error.to_string())?;
    let text = path.to_string_lossy();
    crate::tools::run_git(&text, &["init", "-q", "-b", "main"]).await?;
    crate::tools::run_git(
        &text,
        &[
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "user.name=Lumard",
            "-c",
            "user.email=lumard@localhost",
            "commit",
            "--allow-empty",
            "-q",
            "-m",
            "Initialize scratchpad task",
        ],
    )
    .await?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn tasks_get_separate_git_baselines_under_private_scratchpad() {
        let root = tempfile::tempdir().expect("tempdir");
        let first = task_directory(root.path(), "run-1").await.expect("first");
        let second = task_directory(root.path(), "run-2").await.expect("second");
        assert_ne!(first, second);
        assert!(
            crate::agent_runs::snapshot(&first.to_string_lossy())
                .await
                .is_git
        );
        assert!(
            crate::agent_runs::snapshot(&second.to_string_lossy())
                .await
                .is_git
        );
        assert_eq!(
            fs::metadata(root.path().join("scratchpad"))
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        assert!(task_directory(root.path(), "../escape").await.is_err());
    }
}
