use std::ffi::OsString;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// A project path must be absolute, resolve to a real directory, not "/" or
/// the home dir itself, and be owned by the process's own user.
pub fn validate_project_path(input_path: &str) -> Result<String, &'static str> {
    let path = Path::new(input_path);
    if !path.is_absolute() {
        return Err("PROJECT_PATH_NOT_ALLOWED");
    }

    let resolved: PathBuf = std::fs::canonicalize(path).map_err(|_| "PROJECT_PATH_NOT_ALLOWED")?;
    let metadata = std::fs::metadata(&resolved).map_err(|_| "PROJECT_PATH_NOT_ALLOWED")?;
    let home = dirs::home_dir()
        .and_then(|h| std::fs::canonicalize(h).ok())
        .ok_or("PROJECT_PATH_NOT_ALLOWED")?;

    if !metadata.is_dir() || resolved == Path::new("/") || resolved == home {
        return Err("PROJECT_PATH_NOT_ALLOWED");
    }

    let uid = unsafe { libc::getuid() };
    if metadata.uid() != uid {
        return Err("PROJECT_PATH_NOT_OWNED");
    }

    Ok(resolved.to_string_lossy().into_owned())
}

pub struct GitTarget {
    pub id: String,
    pub label: String,
    pub path: String,
}

/// Where git should look for a project: each registered repo, or the project
/// root itself when none are registered (legacy single-repo projects).
pub fn git_targets(
    conn: &rusqlite::Connection,
    project_id: &str,
    project_name: &str,
    root_path: &str,
) -> Vec<GitTarget> {
    let repos: Vec<GitTarget> = conn
        .prepare("SELECT id, name, path FROM project_repos WHERE project_id = ?1 ORDER BY position, name")
        .and_then(|mut stmt| {
            let rows = stmt
                .query_map(rusqlite::params![project_id], |row| {
                    Ok(GitTarget {
                        id: row.get(0)?,
                        label: format!("{project_name}/{}", row.get::<_, String>(1)?),
                        path: row.get(2)?,
                    })
                })?
                .filter_map(Result::ok)
                .collect();
            Ok(rows)
        })
        .unwrap_or_default();
    if repos.is_empty() {
        vec![GitTarget {
            id: project_id.to_string(),
            label: project_name.to_string(),
            path: root_path.to_string(),
        }]
    } else {
        repos
    }
}

/// Narrows `git_targets` to one repo (matched by id or name) when `repo` is
/// given. Returns the targets plus whether the project has registered repos;
/// `None` if `repo` names something the project doesn't have.
pub fn select_git_targets(
    conn: &rusqlite::Connection,
    project_id: &str,
    project_name: &str,
    root_path: &str,
    repo: Option<&str>,
) -> Option<(Vec<GitTarget>, bool)> {
    let targets = git_targets(conn, project_id, project_name, root_path);
    let has_repos = targets.iter().any(|target| target.id != project_id);
    let Some(reference) = repo.map(str::trim).filter(|r| !r.is_empty()) else {
        return Some((targets, has_repos));
    };
    if !has_repos {
        return None;
    }
    targets
        .into_iter()
        .find(|target| {
            target.id == reference
                || target
                    .label
                    .rsplit('/')
                    .next()
                    .is_some_and(|name| name.eq_ignore_ascii_case(reference))
        })
        .map(|target| (vec![target], true))
}

/// A repo registered under `project_id`, matched by id or name (case-insensitive).
/// Returns `(name, validated_path)`; `None` if unknown or its path is no longer safe.
pub fn find_project_repo(
    conn: &rusqlite::Connection,
    project_id: &str,
    reference: &str,
) -> Option<(String, String)> {
    use rusqlite::OptionalExtension;
    let (name, path): (String, String) = conn
        .query_row(
            "SELECT name, path FROM project_repos WHERE project_id = ?1 AND (id = ?2 OR name = ?2 COLLATE NOCASE)",
            rusqlite::params![project_id, reference],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .ok()
        .flatten()?;
    validate_project_path(&path).ok().map(|valid| (name, valid))
}

/// Resolves symlinks and `..` in the deepest existing ancestor of `path`,
/// re-appending any not-yet-created trailing components (a write target
/// inside an allowed directory that doesn't exist yet). Returns `None` if
/// no ancestor exists at all (e.g. the filesystem root is unreadable).
fn resolve_as_far_as_possible(path: &Path) -> Option<PathBuf> {
    let mut current = path.to_path_buf();
    let mut trailing: Vec<OsString> = Vec::new();
    loop {
        if let Ok(canonical) = std::fs::canonicalize(&current) {
            let mut resolved = canonical;
            for part in trailing.into_iter().rev() {
                resolved.push(part);
            }
            return Some(resolved);
        }
        let name = current.file_name()?.to_os_string();
        trailing.push(name);
        if !current.pop() {
            return None;
        }
    }
}

/// `filesystem.read_file`/`filesystem.write_file` are gated by `localControl`
/// but, unlike `agent.open_project`, take an arbitrary path with no project
/// record behind it — so the only boundary left is an explicit allowlist of
/// roots (`Config::filesystem_allowed_paths`, from `FILESYSTEM_ALLOWED_PATHS`).
/// Resolves symlinks/`..` before comparing so a symlink inside an allowed
/// root can't point an operation outside of it.
pub fn validate_allowed_path(
    input_path: &Path,
    allowed_roots: &[PathBuf],
) -> Result<PathBuf, &'static str> {
    if !input_path.is_absolute() {
        return Err("FILE_PATH_NOT_ALLOWED");
    }
    let resolved = resolve_as_far_as_possible(input_path).ok_or("FILE_PATH_NOT_ALLOWED")?;
    if allowed_roots.iter().any(|root| resolved.starts_with(root)) {
        Ok(resolved)
    } else {
        Err("FILE_PATH_NOT_ALLOWED")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_a_path_inside_an_allowed_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let target = root.join("notes.md");
        std::fs::write(&target, "ok").unwrap();

        let resolved = validate_allowed_path(&target, std::slice::from_ref(&root)).unwrap();
        assert_eq!(resolved, target);
    }

    #[test]
    fn allows_a_not_yet_created_file_inside_an_allowed_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let target = root.join("subdir").join("new.md");

        let resolved = validate_allowed_path(&target, std::slice::from_ref(&root)).unwrap();
        assert_eq!(resolved, target);
    }

    #[test]
    fn rejects_a_path_outside_every_allowed_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let outside = tempfile::tempdir().unwrap();
        let outside_root = std::fs::canonicalize(outside.path()).unwrap();
        let target = outside_root.join("secret.env");
        std::fs::write(&target, "SECRET=1").unwrap();

        assert_eq!(
            validate_allowed_path(&target, &[root]),
            Err("FILE_PATH_NOT_ALLOWED")
        );
    }

    #[test]
    fn rejects_a_relative_path() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        assert_eq!(
            validate_allowed_path(Path::new("relative.txt"), &[root]),
            Err("FILE_PATH_NOT_ALLOWED")
        );
    }

    #[test]
    fn rejects_a_symlink_that_escapes_the_allowed_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let outside = tempfile::tempdir().unwrap();
        let outside_root = std::fs::canonicalize(outside.path()).unwrap();
        let secret = outside_root.join("secret.env");
        std::fs::write(&secret, "SECRET=1").unwrap();

        let link = root.join("escape");
        std::os::unix::fs::symlink(&secret, &link).unwrap();

        assert_eq!(
            validate_allowed_path(&link, &[root]),
            Err("FILE_PATH_NOT_ALLOWED")
        );
    }
}
