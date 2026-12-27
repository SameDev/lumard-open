use std::path::{Path, PathBuf};

use super::project_path::validate_project_path;

const MAX_DEPTH: usize = 5;
const MAX_VISITED: usize = 60_000;
const MAX_CANDIDATES: usize = 5;
const SKIPPED_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    "vendor",
    "venv",
    "__pycache__",
    "snap",
];

fn fold(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// Looks for directories named like the project under `$HOME`, bounded in
/// depth and entries visited. Git repos rank first; `exclude` (the stale
/// registered path) is never returned. Every result passes
/// `validate_project_path`, so it is always a safe candidate to register.
pub fn find_project_candidates(name: &str, slug: &str, exclude: &str) -> Vec<String> {
    let Some(home) = dirs::home_dir() else {
        return vec![];
    };
    let targets: Vec<String> = [name, slug]
        .iter()
        .map(|value| fold(value))
        .filter(|value| !value.is_empty())
        .collect();
    if targets.is_empty() {
        return vec![];
    }
    let mut found: Vec<(bool, PathBuf)> = vec![];
    let mut visited = 0usize;
    let mut stack: Vec<(PathBuf, usize)> = vec![(home, 0)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > MAX_VISITED {
                stack.clear();
                break;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if !file_type.is_dir() {
                continue;
            }
            let file_name = entry.file_name().to_string_lossy().into_owned();
            if file_name.starts_with('.') || SKIPPED_DIRS.contains(&file_name.as_str()) {
                continue;
            }
            let path = entry.path();
            if targets.contains(&fold(&file_name)) && path != Path::new(exclude) {
                let is_repo = path.join(".git").exists();
                found.push((is_repo, path.clone()));
            }
            if depth + 1 < MAX_DEPTH {
                stack.push((path, depth + 1));
            }
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    found
        .into_iter()
        .filter_map(|(_, path)| validate_project_path(&path.to_string_lossy()).ok())
        .filter(|path| path != exclude)
        .take(MAX_CANDIDATES)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fold_ignores_case_and_separators() {
        assert_eq!(fold("Ana-Souza"), "anasouza");
        assert_eq!(fold("calc_php"), "calcphp");
    }

    #[test]
    fn returns_nothing_for_an_empty_name() {
        assert!(find_project_candidates("", "", "/nope").is_empty());
    }
}
