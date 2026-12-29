use lumard_language::{tr, trf};
use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::Serialize;

use crate::local::terminal::agent_env;
use crate::security::redaction::redact_sensitive_text;
use crate::tools::code::is_sensitive;

const MAX_FILES: usize = 2_000;
const MAX_DIFF_BYTES: usize = 200_000;
const MAX_UNTRACKED_BYTES: u64 = 1_000_000;
const MAX_MESSAGE_CHARS: usize = 5_000;
const READ_TIMEOUT: Duration = Duration::from_secs(15);
const COMMIT_TIMEOUT: Duration = Duration::from_secs(180);
const NETWORK_TIMEOUT: Duration = Duration::from_secs(180);
const MAX_LOG_PAGE: usize = 100;
const TREE_MAX_ENTRIES: usize = 500;
const PREVIEW_MAX_BYTES: usize = 200_000;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitFile {
    pub path: String,
    pub original_path: Option<String>,
    pub index: String,
    pub worktree: String,
    pub staged: bool,
    pub unstaged: bool,
    pub untracked: bool,
    pub conflicted: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStatus {
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub detached: bool,
    pub operation: Option<String>,
    pub files: Vec<GitFile>,
    pub truncated: bool,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GitDiff {
    pub path: String,
    pub diff: String,
    pub truncated: bool,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GitCommit {
    pub hash: String,
    pub summary: String,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GitStageResult {
    pub ok: bool,
    pub skipped: Vec<String>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GitLogEntry {
    pub hash: String,
    pub short_hash: String,
    pub author: String,
    pub date: String,
    pub subject: String,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GitLog {
    pub entries: Vec<GitLogEntry>,
    pub has_more: bool,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitFile {
    pub status: String,
    pub path: String,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitFiles {
    pub hash: String,
    pub files: Vec<GitCommitFile>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GitBranch {
    pub name: String,
    pub current: bool,
    pub upstream: Option<String>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GitSyncResult {
    pub output: String,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GitTreeEntry {
    pub name: String,
    pub path: String,
    pub kind: String,
    pub status: String,
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GitTree {
    pub path: String,
    pub entries: Vec<GitTreeEntry>,
    pub truncated: bool,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GitPreview {
    pub path: String,
    pub content: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GitConflictHunk {
    pub index: usize,
    pub ours: String,
    pub theirs: String,
    pub base: Option<String>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GitConflictFile {
    pub path: String,
    pub hunks: Vec<GitConflictHunk>,
}

struct ConflictRegion {
    start: usize,
    end: usize,
    hunk: GitConflictHunk,
}

fn parse_conflict_regions(content: &str) -> Vec<ConflictRegion> {
    let lines: Vec<&str> = content.split_inclusive('\n').collect();
    let mut regions = Vec::new();
    let mut start = None;
    let mut ours = String::new();
    let mut theirs = String::new();
    let mut base = String::new();
    let mut side = 0u8;
    for (index, line) in lines.iter().enumerate() {
        let marker = line.trim_start();
        if marker.starts_with("<<<<<<< ") {
            start = Some(index);
            ours.clear();
            theirs.clear();
            base.clear();
            side = 1;
        } else if start.is_some() && marker.starts_with("||||||| ") {
            side = 3;
        } else if start.is_some() && marker.starts_with("=======") {
            side = 2;
        } else if let Some(first) = start {
            if marker.starts_with(">>>>>>> ") {
                let index_out = regions.len();
                regions.push(ConflictRegion {
                    start: first,
                    end: index + 1,
                    hunk: GitConflictHunk {
                        index: index_out,
                        ours: ours.clone(),
                        theirs: theirs.clone(),
                        base: (!base.is_empty()).then(|| base.clone()),
                    },
                });
                start = None;
                side = 0;
            } else {
                match side {
                    1 => ours.push_str(line),
                    2 => theirs.push_str(line),
                    3 => base.push_str(line),
                    _ => {}
                }
            }
        }
    }
    regions
}

pub async fn conflict_hunks(repo: &str, path: &str) -> Result<GitConflictFile, String> {
    if !safe_conflict_path(path) {
        return Err(tr(
            "Caminho de conflito inválido ou sensível.",
            "Invalid or sensitive conflict path.",
        )
        .to_string());
    }
    let current = status(repo).await?;
    if !current
        .files
        .iter()
        .any(|file| file.path == path && file.conflicted)
    {
        return Err(tr(
            "Esse arquivo não está mais em conflito.",
            "That file is no longer in conflict.",
        )
        .to_string());
    }
    let target = conflict_target(repo, path)?;
    let content = fs::read_to_string(&target).map_err(|error| {
        trf!(
            "Não consegui ler o arquivo em conflito: {error}",
            "Could not read the conflicted file: {error}"
        )
    })?;
    let hunks = parse_conflict_regions(&content)
        .into_iter()
        .map(|mut region| {
            region.hunk.ours = redact_sensitive_text(&region.hunk.ours);
            region.hunk.theirs = redact_sensitive_text(&region.hunk.theirs);
            region.hunk.base = region.hunk.base.map(|value| redact_sensitive_text(&value));
            region.hunk
        })
        .collect();
    Ok(GitConflictFile {
        path: path.to_string(),
        hunks,
    })
}

pub async fn resolve_conflict_hunk(
    repo: &str,
    path: &str,
    index: usize,
    choice: &str,
    custom: Option<&str>,
) -> Result<GitSyncResult, String> {
    if !safe_conflict_path(path) {
        return Err(tr(
            "Caminho de conflito inválido ou sensível.",
            "Invalid or sensitive conflict path.",
        )
        .to_string());
    }
    if !matches!(choice, "ours" | "theirs" | "custom") {
        return Err(tr(
            "Escolha inválida; use ours, theirs ou custom.",
            "Invalid choice; use ours, theirs or custom.",
        )
        .to_string());
    }
    if choice == "custom" && custom.is_none_or(|text| text.len() > 50_000) {
        return Err(tr(
            "O texto do trecho precisa ter até 50 KB.",
            "The hunk text must be up to 50 KB.",
        )
        .to_string());
    }
    let current = status(repo).await?;
    if !current
        .files
        .iter()
        .any(|file| file.path == path && file.conflicted)
    {
        return Err(tr(
            "Esse arquivo não está mais em conflito.",
            "That file is no longer in conflict.",
        )
        .to_string());
    }
    let target = conflict_target(repo, path)?;
    let content = fs::read_to_string(&target).map_err(|error| {
        trf!(
            "Não consegui ler o arquivo em conflito: {error}",
            "Could not read the conflicted file: {error}"
        )
    })?;
    let regions = parse_conflict_regions(&content);
    let Some(region) = regions.get(index) else {
        return Err(tr(
            "Esse trecho de conflito mudou; atualize a lista.",
            "That conflict hunk changed; refresh the list.",
        )
        .to_string());
    };
    let lines: Vec<&str> = content.split_inclusive('\n').collect();
    let replacement = match choice {
        "ours" => &region.hunk.ours,
        "theirs" => &region.hunk.theirs,
        _ => custom.unwrap_or_default(),
    };
    let mut updated = String::new();
    updated.push_str(&lines[..region.start].concat());
    updated.push_str(replacement);
    updated.push_str(&lines[region.end..].concat());

    let backup = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("lumard")
        .join("discarded")
        .join(format!("conflict-{}", uuid::Uuid::new_v4()));
    let backup_file = backup.join(path);
    if let Some(parent) = backup_file.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    fs::copy(&target, &backup_file).map_err(|error| error.to_string())?;
    fs::write(&target, &updated).map_err(|error| error.to_string())?;
    let remaining = parse_conflict_regions(&updated).len();
    let staged = if remaining == 0 {
        git(repo, &["add", "--", path], COMMIT_TIMEOUT).await?;
        true
    } else {
        false
    };
    Ok(GitSyncResult {
        output: trf!(
            "Trecho {} resolvido escolhendo {}. {}{}",
            "Hunk {} resolved by picking {}. {}{}",
            index + 1,
            if choice == "ours" {
                tr("nosso lado", "our side")
            } else {
                tr("lado deles", "their side")
            },
            if staged {
                tr("Arquivo resolvido e staged. ", "File resolved and staged. ")
            } else {
                tr(
                    "Ainda há conflitos neste arquivo. ",
                    "There are still conflicts in this file. ",
                )
            },
            format_args!("Backup: {}", backup.display())
        ),
    })
}

async fn git(repo: &str, args: &[&str], timeout: Duration) -> Result<String, String> {
    let mut command = tokio::process::Command::new("git");
    command
        .arg("-C")
        .arg(repo)
        .args(args)
        .env_clear()
        .envs(agent_env())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LITERAL_PATHSPECS", "1")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(timeout, command.output())
        .await
        .map_err(|_| "GIT_TIMEOUT".to_string())?
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let detail = if stderr.trim().is_empty() {
            stdout
        } else {
            stderr
        };
        return Err(redact_sensitive_text(detail.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn is_safe_relative(path: &str) -> bool {
    let path = Path::new(path);
    !path.as_os_str().is_empty()
        && path.to_string_lossy().len() <= 1_000
        && !path.to_string_lossy().contains('\0')
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

fn check_paths(paths: &[String]) -> Result<(), String> {
    for path in paths {
        if !is_safe_relative(path) {
            return Err(tr("Caminho inválido.", "Invalid path.").to_string());
        }
    }
    Ok(())
}

fn check_not_sensitive(paths: &[String]) -> Result<(), String> {
    if paths.iter().any(|path| is_sensitive(Path::new(path))) {
        return Err(tr(
            "Esse arquivo guarda segredos ou metadados do Git e não pode ser adicionado por aqui.",
            "That file holds secrets or Git metadata and cannot be added from here.",
        )
        .to_string());
    }
    Ok(())
}

pub fn safe_conflict_path(path: &str) -> bool {
    is_safe_relative(path) && !is_sensitive(Path::new(path))
}

fn conflict_target(repo: &str, path: &str) -> Result<PathBuf, String> {
    let root = fs::canonicalize(repo).map_err(|error| error.to_string())?;
    let target = root.join(path);
    let metadata = fs::symlink_metadata(&target).map_err(|error| {
        trf!(
            "Não consegui acessar o arquivo em conflito: {error}",
            "Could not access the conflicted file: {error}"
        )
    })?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(tr(
            "O caminho de conflito precisa ser um arquivo regular, sem symlink.",
            "The conflict path must be a regular file, not a symlink.",
        )
        .to_string());
    }
    let canonical = fs::canonicalize(&target).map_err(|error| error.to_string())?;
    if !canonical.starts_with(&root) {
        return Err(tr(
            "O arquivo de conflito saiu da raiz do repositório.",
            "The conflicted file left the repository root.",
        )
        .to_string());
    }
    Ok(canonical)
}

fn parse_branch_header(header: &str, status: &mut GitStatus) {
    let header = header.trim_start_matches("## ");
    if header.starts_with("No commits yet on ") {
        status.branch = Some(header.trim_start_matches("No commits yet on ").to_string());
        return;
    }
    if header.starts_with("HEAD (no branch)") {
        status.detached = true;
        return;
    }
    let (names, counters) = match header.split_once(" [") {
        Some((names, rest)) => (names, Some(rest.trim_end_matches(']'))),
        None => (header, None),
    };
    match names.split_once("...") {
        Some((branch, upstream)) => {
            status.branch = Some(branch.to_string());
            status.upstream = Some(upstream.to_string());
        }
        None => status.branch = Some(names.to_string()),
    }
    for part in counters.unwrap_or("").split(", ") {
        if let Some(value) = part.strip_prefix("ahead ") {
            status.ahead = value.parse().unwrap_or(0);
        } else if let Some(value) = part.strip_prefix("behind ") {
            status.behind = value.parse().unwrap_or(0);
        }
    }
}

/// Parses `git status --porcelain=v2 -z --branch -uall`. A rename/copy entry
/// has its original path in the next NUL-separated token.
pub fn parse_status(raw: &str) -> GitStatus {
    let mut status = GitStatus::default();
    let mut tokens = raw.split('\0');
    while let Some(token) = tokens.next() {
        if token.starts_with("## ") {
            parse_branch_header(token, &mut status);
            continue;
        }
        if let Some(branch) = token.strip_prefix("# branch.head ") {
            if branch != "(detached)" {
                status.branch = Some(branch.to_string());
            } else {
                status.detached = true;
            }
            continue;
        }
        if let Some(upstream) = token.strip_prefix("# branch.upstream ") {
            status.upstream = Some(upstream.to_string());
            continue;
        }
        if let Some(ab) = token.strip_prefix("# branch.ab ") {
            for part in ab.split_whitespace() {
                if let Some(value) = part.strip_prefix('+') {
                    status.ahead = value.parse().unwrap_or(0);
                }
                if let Some(value) = part.strip_prefix('-') {
                    status.behind = value.parse().unwrap_or(0);
                }
            }
            continue;
        }
        // Keep the parser tolerant of older fixtures and Git porcelain v1 output.
        if token.len() >= 4
            && token.as_bytes().get(2) == Some(&b' ')
            && !token.starts_with("1 ")
            && !token.starts_with("2 ")
            && !token.starts_with("u ")
        {
            let mut chars = token.chars();
            let index = chars.next().unwrap_or(' ');
            let worktree = chars.next().unwrap_or(' ');
            if index == '!' {
                continue;
            }
            let path = token[3..].to_string();
            let original_path = if matches!(index, 'R' | 'C') || matches!(worktree, 'R' | 'C') {
                tokens.next().map(str::to_string)
            } else {
                None
            };
            let conflicted = matches!(
                (index, worktree),
                ('U', _) | (_, 'U') | ('A', 'A') | ('D', 'D')
            );
            let untracked = index == '?' && worktree == '?';
            status.files.push(GitFile {
                path,
                original_path,
                index: index.to_string(),
                worktree: worktree.to_string(),
                staged: !untracked && index != ' ' && !conflicted,
                unstaged: !untracked && worktree != ' ' && !conflicted,
                untracked,
                conflicted,
            });
            continue;
        }
        let (index, worktree, path, original_path, untracked) =
            if let Some(path) = token.strip_prefix("? ") {
                ('?', ' ', path.to_string(), None, true)
            } else if let Some(record) = token.strip_prefix("1 ") {
                let fields: Vec<&str> = record.splitn(8, ' ').collect();
                if fields.len() != 8 {
                    continue;
                }
                let mut xy = fields[0].chars();
                (
                    xy.next().unwrap_or(' '),
                    xy.next().unwrap_or(' '),
                    fields[7].to_string(),
                    None,
                    false,
                )
            } else if let Some(record) = token.strip_prefix("2 ") {
                let fields: Vec<&str> = record.splitn(9, ' ').collect();
                if fields.len() != 9 {
                    continue;
                }
                let mut xy = fields[0].chars();
                (
                    xy.next().unwrap_or(' '),
                    xy.next().unwrap_or(' '),
                    fields[8].to_string(),
                    tokens.next().map(str::to_string),
                    false,
                )
            } else if let Some(record) = token.strip_prefix("u ") {
                let fields: Vec<&str> = record.splitn(10, ' ').collect();
                if fields.len() != 10 {
                    continue;
                }
                let mut xy = fields[0].chars();
                (
                    xy.next().unwrap_or('U'),
                    xy.next().unwrap_or('U'),
                    fields[9].to_string(),
                    None,
                    false,
                )
            } else {
                continue;
            };
        if status.files.len() >= MAX_FILES {
            status.truncated = true;
            break;
        }
        let conflicted = matches!(
            (index, worktree),
            ('U', _) | (_, 'U') | ('A', 'A') | ('D', 'D')
        );
        status.files.push(GitFile {
            path,
            original_path,
            index: index.to_string(),
            worktree: worktree.to_string(),
            staged: !untracked && !conflicted && index != ' ',
            unstaged: !untracked && !conflicted && worktree != ' ',
            untracked,
            conflicted,
        });
    }
    status
}

pub async fn status(repo: &str) -> Result<GitStatus, String> {
    let inside = git(repo, &["rev-parse", "--is-inside-work-tree"], READ_TIMEOUT)
        .await
        .map(|out| out.trim() == "true")
        .unwrap_or(false);
    if !inside {
        return Err("NOT_A_GIT_REPO".to_string());
    }
    let raw = git(
        repo,
        &["status", "--porcelain=v2", "-z", "--branch", "-uall"],
        READ_TIMEOUT,
    )
    .await?;
    let mut status = parse_status(&raw);
    for (marker, name) in [
        ("MERGE_HEAD", "merge"),
        ("rebase-merge", "rebase"),
        ("rebase-apply", "rebase"),
        ("CHERRY_PICK_HEAD", "cherry-pick"),
        ("REVERT_HEAD", "revert"),
    ] {
        let path = git(repo, &["rev-parse", "--git-path", marker], READ_TIMEOUT).await?;
        let path = Path::new(repo).join(path.trim());
        if path.exists() {
            status.operation = Some(name.to_string());
            break;
        }
    }
    Ok(status)
}

fn resolve_tree_path(repo: &Path, relative: &str, allow_root: bool) -> Result<PathBuf, String> {
    let relative = relative.trim();
    if relative.is_empty() && allow_root {
        return fs::canonicalize(repo).map_err(|_| {
            tr(
                "Caminho de repositório inválido.",
                "Invalid repository path.",
            )
            .to_string()
        });
    }
    if relative.len() > 1_000 || relative.contains('\0') {
        return Err(tr("Caminho inválido.", "Invalid path.").to_string());
    }
    let relative_path = Path::new(relative);
    if !is_safe_relative(relative) || is_sensitive(relative_path) {
        return Err(tr(
            "Esse caminho é inválido ou guarda segredos.",
            "That path is invalid or holds secrets.",
        )
        .to_string());
    }
    let root = fs::canonicalize(repo).map_err(|_| {
        tr(
            "Caminho de repositório inválido.",
            "Invalid repository path.",
        )
        .to_string()
    })?;
    let mut current = root.clone();
    for component in relative_path.components() {
        let Component::Normal(name) = component else {
            return Err(tr("Caminho inválido.", "Invalid path.").to_string());
        };
        current.push(name);
        let metadata = fs::symlink_metadata(&current).map_err(|_| {
            tr(
                "Caminho inexistente ou inacessível.",
                "Path missing or not accessible.",
            )
            .to_string()
        })?;
        if metadata.file_type().is_symlink() {
            return Err(tr(
                "Links simbólicos não podem ser abertos pela árvore.",
                "Symbolic links cannot be opened from the tree.",
            )
            .to_string());
        }
    }
    let resolved = fs::canonicalize(root.join(relative_path)).map_err(|_| {
        tr(
            "Caminho inexistente ou inacessível.",
            "Path missing or not accessible.",
        )
        .to_string()
    })?;
    if !resolved.starts_with(&root) {
        return Err(tr(
            "O caminho sai da pasta do repositório.",
            "The path leaves the repository folder.",
        )
        .to_string());
    }
    let inside = resolved.strip_prefix(&root).unwrap_or(&resolved);
    if is_sensitive(inside) {
        return Err(tr(
            "Esse caminho guarda segredos e fica fora do alcance.",
            "That path holds secrets and is out of reach.",
        )
        .to_string());
    }
    Ok(resolved)
}

/// Lists one directory at a time. Symlinks are shown but never traversed, and
/// every returned path stays under the selected repository.
pub async fn tree(repo: &str, relative: &str) -> Result<GitTree, String> {
    let root = fs::canonicalize(repo).map_err(|_| {
        tr(
            "Caminho de repositório inválido.",
            "Invalid repository path.",
        )
        .to_string()
    })?;
    let dir = resolve_tree_path(&root, relative, true)?;
    if !dir.is_dir() {
        return Err(tr("O caminho não é uma pasta.", "The path is not a folder.").to_string());
    }
    let inside = dir.strip_prefix(&root).unwrap_or(Path::new(""));
    let dir_name = if inside.as_os_str().is_empty() {
        "."
    } else {
        inside
            .to_str()
            .ok_or(tr("Caminho inválido.", "Invalid path."))?
    };

    let status = status(repo).await?;
    let mut statuses: HashMap<String, String> = status
        .files
        .into_iter()
        .map(|file| {
            let value = if file.untracked { "new" } else { "modified" };
            (file.path, value.to_string())
        })
        .collect();
    let ignored = git(
        repo,
        &[
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "-z",
            "--",
            dir_name,
        ],
        READ_TIMEOUT,
    )
    .await?;
    for path in ignored.split('\0').filter(|path| !path.is_empty()) {
        statuses
            .entry(path.to_string())
            .or_insert_with(|| "ignored".to_string());
    }

    let mut entries = Vec::new();
    let mut truncated = false;
    for item in fs::read_dir(&dir).map_err(|_| {
        tr(
            "Não foi possível listar esta pasta.",
            "Could not list this folder.",
        )
        .to_string()
    })? {
        let item = item.map_err(|_| {
            tr(
                "Não foi possível ler esta pasta.",
                "Could not read this folder.",
            )
            .to_string()
        })?;
        let name = item.file_name().to_string_lossy().into_owned();
        let relative_path = if inside.as_os_str().is_empty() {
            name.clone()
        } else {
            format!("{}/{name}", inside.to_string_lossy())
        };
        let path = Path::new(&relative_path);
        if is_sensitive(path) {
            continue;
        }
        let metadata = item.file_type().map_err(|_| {
            tr(
                "Não foi possível ler esta pasta.",
                "Could not read this folder.",
            )
            .to_string()
        })?;
        let kind = if metadata.is_dir() {
            "directory"
        } else if metadata.is_file() {
            "file"
        } else if metadata.is_symlink() {
            "link"
        } else {
            continue;
        };
        let size_bytes = if kind == "file" {
            item.metadata().ok().map(|metadata| metadata.len())
        } else {
            None
        };
        let status = statuses.get(&relative_path).cloned().unwrap_or_else(|| {
            statuses
                .iter()
                .find_map(|(path, status)| {
                    path.strip_prefix(&format!("{relative_path}/"))
                        .map(|_| status.clone())
                })
                .unwrap_or_else(|| "clean".to_string())
        });
        entries.push(GitTreeEntry {
            name,
            path: relative_path,
            kind: kind.to_string(),
            status,
            size_bytes,
        });
    }
    entries.sort_by(|a, b| {
        (a.kind != "directory")
            .cmp(&(b.kind != "directory"))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    if entries.len() > TREE_MAX_ENTRIES {
        entries.truncate(TREE_MAX_ENTRIES);
        truncated = true;
    }
    Ok(GitTree {
        path: inside.to_string_lossy().into_owned(),
        entries,
        truncated,
    })
}

/// Reads a small UTF-8 file after path and secret checks, redacting sensitive
/// values before returning it to the desktop or CLI.
pub async fn preview(repo: &str, relative: &str) -> Result<GitPreview, String> {
    let root = fs::canonicalize(repo).map_err(|_| {
        tr(
            "Caminho de repositório inválido.",
            "Invalid repository path.",
        )
        .to_string()
    })?;
    let path = resolve_tree_path(&root, relative, false)?;
    let metadata = fs::metadata(&path).map_err(|_| {
        tr(
            "Arquivo inexistente ou inacessível.",
            "File missing or not accessible.",
        )
        .to_string()
    })?;
    if !metadata.is_file() || metadata.len() > PREVIEW_MAX_BYTES as u64 {
        return Err(tr(
            "O preview aceita apenas arquivos de até 200 KB.",
            "The preview only takes files up to 200 KB.",
        )
        .to_string());
    }
    let raw = fs::read(&path).map_err(|_| {
        tr(
            "Não foi possível ler este arquivo.",
            "Could not read this file.",
        )
        .to_string()
    })?;
    if raw.contains(&0) {
        return Err(tr(
            "Não é possível pré-visualizar um arquivo binário.",
            "A binary file cannot be previewed.",
        )
        .to_string());
    }
    let text = String::from_utf8(raw).map_err(|_| {
        tr(
            "O arquivo não é texto UTF-8.",
            "The file is not UTF-8 text.",
        )
        .to_string()
    })?;
    let redacted = redact_sensitive_text(&text);
    let truncated = redacted.len() > PREVIEW_MAX_BYTES;
    let mut end = redacted.len().min(PREVIEW_MAX_BYTES);
    while !redacted.is_char_boundary(end) {
        end -= 1;
    }
    Ok(GitPreview {
        path: path
            .strip_prefix(&root)
            .unwrap_or(&path)
            .to_string_lossy()
            .into_owned(),
        content: redacted[..end].to_string(),
        truncated,
    })
}

fn clip(text: String) -> (String, bool) {
    if text.len() <= MAX_DIFF_BYTES {
        return (text, false);
    }
    let mut cut = MAX_DIFF_BYTES;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    (text[..cut].to_string(), true)
}

fn as_added_lines(content: &str) -> String {
    let lines: Vec<&str> = content.lines().collect();
    let mut diff = trf!(
        "novo arquivo ({} linhas)\n",
        "new file ({} lines)\n",
        lines.len()
    );
    for line in lines {
        diff.push('+');
        diff.push_str(line);
        diff.push('\n');
    }
    diff
}

pub async fn diff(repo: &str, path: &str, staged: bool) -> Result<GitDiff, String> {
    check_paths(&[path.to_string()])?;
    if is_sensitive(Path::new(path)) {
        return Err(tr(
            "Esse arquivo guarda segredos e fica fora do alcance.",
            "That file holds secrets and is out of reach.",
        )
        .to_string());
    }
    let current = status(repo).await?;
    let Some(file) = current.files.iter().find(|file| file.path == path) else {
        return Err(tr(
            "Este arquivo não tem mudanças.",
            "This file has no changes.",
        )
        .to_string());
    };
    let raw = if file.untracked {
        let root = std::fs::canonicalize(repo).map_err(|error| error.to_string())?;
        let target = std::fs::canonicalize(root.join(path)).map_err(|_| {
            tr("O arquivo não existe mais.", "The file no longer exists.").to_string()
        })?;
        if !target.starts_with(&root) {
            return Err(tr("Caminho inválido.", "Invalid path.").to_string());
        }
        let metadata = std::fs::metadata(&target).map_err(|error| error.to_string())?;
        if metadata.len() > MAX_UNTRACKED_BYTES {
            tr(
                "arquivo grande demais para o preview",
                "file too large for the preview",
            )
            .to_string()
        } else {
            match String::from_utf8(std::fs::read(&target).map_err(|error| error.to_string())?) {
                Ok(text) => as_added_lines(&text),
                Err(_) => tr("arquivo binário", "binary file").to_string(),
            }
        }
    } else if staged {
        git(repo, &["diff", "--cached", "--", path], READ_TIMEOUT).await?
    } else {
        git(repo, &["diff", "--", path], READ_TIMEOUT).await?
    };
    let (diff, truncated) = clip(redact_sensitive_text(&raw));
    Ok(GitDiff {
        path: path.to_string(),
        diff,
        truncated,
    })
}

/// Empty `paths` means everything.
pub async fn stage(repo: &str, paths: &[String]) -> Result<GitStageResult, String> {
    check_paths(paths)?;
    check_not_sensitive(paths)?;
    if paths.is_empty() {
        let current = status(repo).await?;
        let blocked: Vec<String> = current
            .files
            .iter()
            .filter(|file| (file.unstaged || file.untracked) && is_sensitive(Path::new(&file.path)))
            .map(|file| file.path.clone())
            .collect();
        let targets: Vec<String> = current
            .files
            .iter()
            .filter(|file| (file.unstaged || file.untracked) && !blocked.contains(&file.path))
            .map(|file| file.path.clone())
            .collect();
        if targets.is_empty() {
            return Ok(GitStageResult {
                ok: true,
                skipped: blocked,
            });
        }
        run_pathspec(repo, &["add", "-A", "--"], &targets).await?;
        return Ok(GitStageResult {
            ok: true,
            skipped: blocked,
        });
    }
    run_pathspec(repo, &["add", "-A", "--"], paths).await?;
    Ok(GitStageResult {
        ok: true,
        skipped: Vec::new(),
    })
}

pub async fn unstage(repo: &str, paths: &[String]) -> Result<(), String> {
    check_paths(paths)?;
    if paths.is_empty() {
        git(repo, &["reset", "-q"], READ_TIMEOUT).await?;
        return Ok(());
    }
    run_pathspec(repo, &["reset", "-q", "--"], paths).await
}

async fn run_pathspec(repo: &str, base: &[&str], paths: &[String]) -> Result<(), String> {
    let mut args: Vec<&str> = base.to_vec();
    args.extend(paths.iter().map(String::as_str));
    git(repo, &args, READ_TIMEOUT).await.map(|_| ())
}

fn validate_message(message: &str) -> Result<String, String> {
    let message = message.trim();
    if message.is_empty() || message.chars().count() > MAX_MESSAGE_CHARS || message.contains('\0') {
        return Err(trf!(
            "A mensagem deve ter entre 1 e {MAX_MESSAGE_CHARS} caracteres.",
            "The message must have between 1 and {MAX_MESSAGE_CHARS} characters."
        ));
    }
    Ok(message.to_string())
}

/// Runs the repository's own hooks (no `--no-verify`) and refuses to create an
/// empty commit.
pub async fn commit(repo: &str, message: &str) -> Result<GitCommit, String> {
    let message = validate_message(message)?;
    let current = status(repo).await?;
    if current.files.iter().any(|file| file.conflicted) {
        return Err(tr(
            "Há conflitos sem resolver neste repositório.",
            "There are unresolved conflicts in this repository.",
        )
        .to_string());
    }
    if !current.files.iter().any(|file| file.staged) {
        return Err(tr(
            "Nada na área de stage para commitar.",
            "Nothing staged to commit.",
        )
        .to_string());
    }
    git(repo, &["commit", "-m", &message], COMMIT_TIMEOUT).await?;
    let summary = git(repo, &["log", "-1", "--format=%h%x00%s"], READ_TIMEOUT).await?;
    let (hash, subject) = summary.trim().split_once('\0').unwrap_or(("", ""));
    Ok(GitCommit {
        hash: hash.to_string(),
        summary: subject.to_string(),
    })
}

fn is_commit_hash(value: &str) -> bool {
    (7..=40).contains(&value.len()) && value.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn parse_log(raw: &str, limit: usize) -> GitLog {
    let mut entries: Vec<GitLogEntry> = raw
        .split('\u{1e}')
        .filter_map(|record| {
            let mut fields = record.trim_start_matches('\n').split('\u{1f}');
            let hash = fields.next()?.to_string();
            if hash.is_empty() {
                return None;
            }
            Some(GitLogEntry {
                hash,
                short_hash: fields.next()?.to_string(),
                author: fields.next()?.to_string(),
                date: fields.next()?.to_string(),
                subject: fields.next()?.to_string(),
            })
        })
        .collect();
    let has_more = entries.len() > limit;
    entries.truncate(limit);
    GitLog { entries, has_more }
}

pub async fn log(repo: &str, skip: usize, limit: usize) -> Result<GitLog, String> {
    let limit = limit.clamp(1, MAX_LOG_PAGE);
    let fetch_count = (limit + 1).to_string();
    let skip = skip.min(1_000_000).to_string();
    let raw = git(
        repo,
        &[
            "log",
            "--format=%H%x1f%h%x1f%an%x1f%aI%x1f%s%x1e",
            "-n",
            &fetch_count,
            "--skip",
            &skip,
        ],
        READ_TIMEOUT,
    )
    .await;
    match raw {
        Ok(raw) => Ok(parse_log(&raw, limit)),
        Err(message) if message.contains("does not have any commits") => Ok(GitLog {
            entries: Vec::new(),
            has_more: false,
        }),
        Err(message) => Err(message),
    }
}

pub fn parse_name_status(raw: &str) -> Vec<GitCommitFile> {
    let mut files = Vec::new();
    let mut tokens = raw.split('\0');
    while let Some(status) = tokens.next() {
        if status.is_empty() {
            continue;
        }
        let Some(path) = tokens.next() else { break };
        if status.starts_with('R') || status.starts_with('C') {
            let Some(renamed) = tokens.next() else { break };
            files.push(GitCommitFile {
                status: status.chars().take(1).collect(),
                path: renamed.to_string(),
            });
            continue;
        }
        files.push(GitCommitFile {
            status: status.chars().take(1).collect(),
            path: path.to_string(),
        });
    }
    files.truncate(MAX_FILES);
    files
}

pub async fn commit_files(repo: &str, hash: &str) -> Result<GitCommitFiles, String> {
    if !is_commit_hash(hash) {
        return Err(tr("Hash de commit inválido.", "Invalid commit hash.").to_string());
    }
    let raw = git(
        repo,
        &[
            "show",
            "--format=",
            "--name-status",
            "-z",
            "--no-color",
            hash,
        ],
        READ_TIMEOUT,
    )
    .await?;
    Ok(GitCommitFiles {
        hash: hash.to_string(),
        files: parse_name_status(&raw),
    })
}

pub async fn commit_diff(repo: &str, hash: &str, path: &str) -> Result<GitDiff, String> {
    if !is_commit_hash(hash) {
        return Err(tr("Hash de commit inválido.", "Invalid commit hash.").to_string());
    }
    check_paths(&[path.to_string()])?;
    if is_sensitive(Path::new(path)) {
        return Err(tr(
            "Esse arquivo guarda segredos e fica fora do alcance.",
            "That file holds secrets and is out of reach.",
        )
        .to_string());
    }
    let raw = git(
        repo,
        &["show", "--format=", "--no-color", hash, "--", path],
        READ_TIMEOUT,
    )
    .await?;
    let (diff, truncated) = clip(redact_sensitive_text(&raw));
    Ok(GitDiff {
        path: path.to_string(),
        diff,
        truncated,
    })
}

async fn valid_branch_name(repo: &str, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 200 || name.contains('\0') || name.starts_with('-') {
        return Err(tr("Nome de branch inválido.", "Invalid branch name.").to_string());
    }
    git(repo, &["check-ref-format", "--branch", name], READ_TIMEOUT)
        .await
        .map(|_| ())
        .map_err(|_| tr("Nome de branch inválido.", "Invalid branch name.").to_string())
}

pub async fn branches(repo: &str) -> Result<Vec<GitBranch>, String> {
    let raw = git(
        repo,
        &[
            "for-each-ref",
            "--format=%(refname:short)%1f%(HEAD)%1f%(upstream:short)",
            "refs/heads",
        ],
        READ_TIMEOUT,
    )
    .await?;
    Ok(raw
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\u{1f}');
            let name = fields.next()?.to_string();
            let current = fields.next()? == "*";
            let upstream = fields
                .next()
                .map(str::to_string)
                .filter(|value| !value.is_empty());
            Some(GitBranch {
                name,
                current,
                upstream,
            })
        })
        .collect())
}

pub async fn switch_branch(repo: &str, name: &str) -> Result<(), String> {
    valid_branch_name(repo, name).await?;
    let name = name.trim();
    if !branches(repo)
        .await?
        .iter()
        .any(|branch| branch.name == name)
    {
        return Err(tr(
            "Essa branch não existe neste repositório.",
            "That branch does not exist in this repository.",
        )
        .to_string());
    }
    git(repo, &["switch", name], READ_TIMEOUT).await.map(|_| ())
}

pub async fn create_branch(repo: &str, name: &str) -> Result<(), String> {
    valid_branch_name(repo, name).await?;
    git(repo, &["switch", "-c", name.trim()], READ_TIMEOUT)
        .await
        .map(|_| ())
}

pub async fn fetch(repo: &str) -> Result<GitSyncResult, String> {
    git(repo, &["fetch", "--prune"], NETWORK_TIMEOUT)
        .await
        .map(|output| GitSyncResult {
            output: redact_sensitive_text(output.trim()),
        })
}

/// Fast-forward only: it never creates a merge commit or rewrites anything.
pub async fn pull(repo: &str) -> Result<GitSyncResult, String> {
    let current = status(repo).await?;
    if current.detached || current.branch.is_none() {
        return Err(tr(
            "Não há branch atual para atualizar.",
            "There is no current branch to update.",
        )
        .to_string());
    }
    if current.upstream.is_none() {
        return Err(tr(
            "A branch atual não tem upstream configurado.",
            "The current branch has no upstream configured.",
        )
        .to_string());
    }
    git(repo, &["pull", "--ff-only"], NETWORK_TIMEOUT)
        .await
        .map(|output| GitSyncResult {
            output: redact_sensitive_text(output.trim()),
        })
}

/// A plain `git push`, never forced. A branch without upstream is published
/// to `origin` and tracked.
pub async fn push(repo: &str) -> Result<GitSyncResult, String> {
    let current = status(repo).await?;
    let Some(branch) = current.branch.clone().filter(|_| !current.detached) else {
        return Err(tr(
            "Não há branch atual para enviar.",
            "There is no current branch to push.",
        )
        .to_string());
    };
    let output = if current.upstream.is_some() {
        git(repo, &["push"], NETWORK_TIMEOUT).await?
    } else {
        git(repo, &["remote", "get-url", "origin"], READ_TIMEOUT)
            .await
            .map_err(|_| {
                tr(
                    "Não há remote origin para publicar a branch.",
                    "There is no origin remote to publish the branch.",
                )
                .to_string()
            })?;
        git(
            repo,
            &["push", "--set-upstream", "origin", &branch],
            NETWORK_TIMEOUT,
        )
        .await?
    };
    Ok(GitSyncResult {
        output: redact_sensitive_text(output.trim()),
    })
}

pub async fn operation_action(repo: &str, action: &str) -> Result<GitSyncResult, String> {
    let current = status(repo).await?;
    let Some(operation) = current.operation.as_deref() else {
        return Err(tr(
            "Não há merge ou rebase em andamento.",
            "There is no merge or rebase in progress.",
        )
        .into());
    };
    let args: &[&str] = match (action, operation) {
        ("continue", "merge") => &["-c", "core.editor=true", "merge", "--continue"],
        ("continue", "rebase") => &["-c", "core.editor=true", "rebase", "--continue"],
        ("continue", "cherry-pick") => &["-c", "core.editor=true", "cherry-pick", "--continue"],
        ("continue", "revert") => &["-c", "core.editor=true", "revert", "--continue"],
        ("abort", "merge") => &["merge", "--abort"],
        ("abort", "rebase") => &["rebase", "--abort"],
        ("abort", "cherry-pick") => &["cherry-pick", "--abort"],
        ("abort", "revert") => &["revert", "--abort"],
        _ => {
            return Err(tr(
                "Ação inválida para a operação Git atual.",
                "Invalid action for the current Git operation.",
            )
            .into())
        }
    };
    git(repo, args, COMMIT_TIMEOUT)
        .await
        .map(|output| GitSyncResult {
            output: redact_sensitive_text(output.trim()),
        })
}

pub async fn stash(repo: &str) -> Result<GitSyncResult, String> {
    git(
        repo,
        &[
            "stash",
            "push",
            "--include-untracked",
            "-m",
            "lumard: stash manual",
        ],
        COMMIT_TIMEOUT,
    )
    .await
    .map(|output| GitSyncResult {
        output: redact_sensitive_text(output.trim()),
    })
}

fn backup_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("lumard")
        .join("discarded")
}

fn copy_backup_file(repo: &Path, backup: &Path, relative: &str) -> Result<(), String> {
    let relative_path = Path::new(relative);
    if !is_safe_relative(relative) || is_sensitive(relative_path) {
        return Err(tr(
            "O descarte inclui caminho inválido ou sensível; nada foi apagado.",
            "The discard includes an invalid or sensitive path; nothing was deleted.",
        )
        .into());
    }
    let source = repo.join(relative_path);
    let metadata = fs::symlink_metadata(&source).map_err(|error| error.to_string())?;
    if metadata.file_type().is_symlink() {
        return Err(tr(
            "O descarte inclui link simbólico; nada foi apagado.",
            "The discard includes a symbolic link; nothing was deleted.",
        )
        .into());
    }
    if metadata.is_file() {
        let target = backup.join("files").join(relative_path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        fs::copy(source, target).map_err(|error| error.to_string())?;
    } else if metadata.is_dir() {
        for entry in fs::read_dir(&source).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let child = Path::new(relative).join(entry.file_name());
            copy_backup_file(repo, backup, &child.to_string_lossy())?;
        }
    }
    Ok(())
}

/// Saves a binary-capable tracked patch and copies untracked files before reset/clean.
pub async fn discard(repo: &str) -> Result<GitSyncResult, String> {
    let current = status(repo).await?;
    if current.operation.is_some() {
        return Err(tr(
            "Finalize ou aborte o merge/rebase antes de descartar.",
            "Finish or abort the merge/rebase before discarding.",
        )
        .into());
    }
    if current.files.is_empty() {
        return Ok(GitSyncResult {
            output: tr(
                "Não havia mudanças para descartar.",
                "There were no changes to discard.",
            )
            .into(),
        });
    }
    let root = fs::canonicalize(repo).map_err(|error| error.to_string())?;
    let backup = backup_dir().join(crate::util::new_id());
    fs::create_dir_all(&backup).map_err(|error| error.to_string())?;
    let patch = git(repo, &["diff", "--binary", "HEAD"], READ_TIMEOUT).await?;
    fs::write(backup.join("changes.patch"), patch).map_err(|error| error.to_string())?;
    let untracked: Vec<String> = current
        .files
        .iter()
        .filter(|file| file.untracked)
        .map(|file| file.path.clone())
        .collect();
    for path in &untracked {
        copy_backup_file(&root, &backup, path)?;
    }
    git(repo, &["reset", "--hard", "HEAD"], COMMIT_TIMEOUT).await?;
    git(repo, &["clean", "-fd"], COMMIT_TIMEOUT).await?;
    Ok(GitSyncResult {
        output: trf!(
            "Mudanças descartadas. Backup recuperável em {}",
            "Changes discarded. Recoverable backup in {}",
            backup.display()
        ),
    })
}

pub fn conflict_context(repo: &str, status: &GitStatus) -> String {
    let root = Path::new(repo);
    let mut context = String::from(tr(
        "Arquivos em conflito e conteúdo com marcadores atuais:\n",
        "Conflicted files and content with the current markers:\n",
    ));
    for file in status.files.iter().filter(|file| file.conflicted) {
        if is_sensitive(Path::new(&file.path)) || !is_safe_relative(&file.path) {
            continue;
        }
        let Ok(content) = fs::read_to_string(root.join(&file.path)) else {
            continue;
        };
        let remaining = 1_800usize.saturating_sub(context.len());
        if remaining == 0 {
            break;
        }
        context.push_str(&format!("\n--- {} ---\n", file.path));
        context.push_str(&content.chars().take(remaining).collect::<String>());
    }
    redact_sensitive_text(&context)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_branch_counters_and_files() {
        let raw = "## main...origin/main [ahead 2, behind 1]\0 M src/a.rs\0A  src/b.rs\0?? new.txt\0MM both.rs\0";
        let parsed = parse_status(raw);
        assert_eq!(parsed.branch.as_deref(), Some("main"));
        assert_eq!(parsed.upstream.as_deref(), Some("origin/main"));
        assert_eq!((parsed.ahead, parsed.behind), (2, 1));
        assert_eq!(parsed.files.len(), 4);
        assert!(parsed.files[0].unstaged && !parsed.files[0].staged);
        assert!(parsed.files[1].staged && !parsed.files[1].unstaged);
        assert!(parsed.files[2].untracked && !parsed.files[2].staged);
        assert!(parsed.files[3].staged && parsed.files[3].unstaged);
    }

    #[test]
    fn rename_consumes_original_path() {
        let parsed = parse_status("## main\0R  new.rs\0old.rs\0 M other.rs\0");
        assert_eq!(parsed.files.len(), 2);
        assert_eq!(parsed.files[0].original_path.as_deref(), Some("old.rs"));
        assert_eq!(parsed.files[1].path, "other.rs");
    }

    #[test]
    fn conflicts_are_neither_staged_nor_unstaged() {
        let parsed = parse_status("## main\0UU clash.rs\0AA both.rs\0");
        assert!(parsed.files.iter().all(|file| file.conflicted));
        assert!(parsed
            .files
            .iter()
            .all(|file| !file.staged && !file.unstaged));
    }

    #[test]
    fn handles_unborn_and_detached_heads() {
        let unborn = parse_status("## No commits yet on trunk\0?? a\0");
        assert_eq!(unborn.branch.as_deref(), Some("trunk"));
        let detached = parse_status("## HEAD (no branch)\0");
        assert!(detached.detached && detached.branch.is_none());
    }

    #[test]
    fn rejects_unsafe_paths_and_messages() {
        assert!(check_paths(&["../x".to_string()]).is_err());
        assert!(check_paths(&["/etc/passwd".to_string()]).is_err());
        assert!(check_paths(&["a/b.rs".to_string()]).is_ok());
        assert!(check_not_sensitive(&[".env".to_string()]).is_err());
        assert!(check_not_sensitive(&[".env.example".to_string()]).is_ok());
        assert!(check_not_sensitive(&["sub/.git/config".to_string()]).is_err());
        assert!(validate_message("   ").is_err());
        assert_eq!(validate_message(" feat: x ").unwrap(), "feat: x");
    }

    async fn scratch_repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap().to_string();
        for args in [
            vec!["init", "-q", "-b", "main"],
            vec!["config", "user.email", "t@t.dev"],
            vec!["config", "user.name", "t"],
            vec!["config", "commit.gpgsign", "false"],
        ] {
            git(&path, &args, READ_TIMEOUT).await.unwrap();
        }
        dir
    }

    #[tokio::test]
    async fn stage_commit_and_unstage_round_trip() {
        let dir = scratch_repo().await;
        let repo = dir.path().to_str().unwrap();
        std::fs::write(dir.path().join("a.txt"), "one\n").unwrap();
        std::fs::write(dir.path().join(".env"), "SECRET=1\n").unwrap();

        assert!(commit(repo, "feat: empty").await.is_err());
        let staged_result = stage(repo, &[]).await.unwrap();
        assert_eq!(staged_result.skipped, vec![".env"]);
        let staged = status(repo).await.unwrap();
        let a = staged.files.iter().find(|f| f.path == "a.txt").unwrap();
        let env = staged.files.iter().find(|f| f.path == ".env").unwrap();
        assert!(a.staged && env.untracked);
        assert!(stage(repo, &[".env".to_string()]).await.is_err());
        assert!(stage(repo, &["*".to_string()]).await.is_err());
        assert!(stage(repo, &[":(top)*".to_string()]).await.is_err());
        let after = status(repo).await.unwrap();
        assert!(
            after
                .files
                .iter()
                .find(|f| f.path == ".env")
                .unwrap()
                .untracked
        );

        unstage(repo, &["a.txt".to_string()]).await.unwrap();
        assert!(commit(repo, "feat: nothing staged").await.is_err());
        stage(repo, &["a.txt".to_string()]).await.unwrap();
        let made = commit(repo, "feat: add a").await.unwrap();
        assert_eq!(made.summary, "feat: add a");

        std::fs::write(dir.path().join("a.txt"), "two\n").unwrap();
        let shown = diff(repo, "a.txt", false).await.unwrap();
        assert!(shown.diff.contains("+two"));
        assert!(diff(repo, ".env", false).await.is_err());
        let untracked = {
            std::fs::write(dir.path().join("b.txt"), "x\n").unwrap();
            diff(repo, "b.txt", false).await.unwrap()
        };
        assert!(untracked.diff.contains("+x"));
    }
    #[test]
    fn parses_log_pages_and_name_status() {
        let raw = "aaaaaaa1111\u{1f}aaaaaaa\u{1f}Ana\u{1f}2026-10-21T10:00:00-03:00\u{1f}feat: x\u{1e}\nbbbbbbb2222\u{1f}bbbbbbb\u{1f}Bia\u{1f}2026-10-20T10:00:00-03:00\u{1f}fix: y\u{1e}";
        let page = parse_log(raw, 1);
        assert_eq!(page.entries.len(), 1);
        assert!(page.has_more);
        assert_eq!(page.entries[0].subject, "feat: x");
        let all = parse_log(raw, 5);
        assert!(!all.has_more && all.entries.len() == 2);

        let files = parse_name_status("M\0a.rs\0R100\0old.rs\0new.rs\0A\0b.rs\0");
        let seen: Vec<(&str, &str)> = files
            .iter()
            .map(|f| (f.status.as_str(), f.path.as_str()))
            .collect();
        assert_eq!(seen, vec![("M", "a.rs"), ("R", "new.rs"), ("A", "b.rs")]);
        assert!(is_commit_hash("abcdef1"));
        assert!(!is_commit_hash("--output=x"));
        assert!(!is_commit_hash("abc"));
    }

    #[tokio::test]
    async fn history_branches_and_sync_guards() {
        let dir = scratch_repo().await;
        let repo = dir.path().to_str().unwrap();
        assert!(log(repo, 0, 10).await.unwrap().entries.is_empty());
        std::fs::write(dir.path().join("a.txt"), "one\n").unwrap();
        std::fs::write(dir.path().join(".env"), "SECRET=1\n").unwrap();
        stage(repo, &["a.txt".to_string()]).await.unwrap();
        let first = commit(repo, "feat: first").await.unwrap();

        let page = log(repo, 0, 10).await.unwrap();
        assert_eq!(page.entries[0].subject, "feat: first");
        let files = commit_files(repo, &first.hash).await.unwrap();
        assert_eq!(files.files[0].path, "a.txt");
        let shown = commit_diff(repo, &first.hash, "a.txt").await.unwrap();
        assert!(shown.diff.contains("+one"));
        assert!(commit_diff(repo, &first.hash, ".env").await.is_err());
        assert!(commit_files(repo, "--output=/tmp/x").await.is_err());

        create_branch(repo, "feat/x").await.unwrap();
        assert!(create_branch(repo, "-bad").await.is_err());
        assert!(create_branch(repo, "bad name").await.is_err());
        let listed = branches(repo).await.unwrap();
        assert!(listed.iter().any(|b| b.name == "feat/x" && b.current));
        switch_branch(repo, "main").await.unwrap();
        assert!(switch_branch(repo, "nope").await.is_err());
        assert!(switch_branch(repo, "--detach").await.is_err());

        assert!(pull(repo).await.unwrap_err().contains("upstream"));
        assert!(push(repo).await.unwrap_err().contains("origin"));
    }

    #[tokio::test]
    async fn fetch_pull_and_push_against_a_local_remote() {
        let remote = tempfile::tempdir().unwrap();
        let remote_path = remote.path().to_str().unwrap();
        git(
            remote_path,
            &["init", "-q", "--bare", "-b", "main"],
            READ_TIMEOUT,
        )
        .await
        .unwrap();
        let dir = scratch_repo().await;
        let repo = dir.path().to_str().unwrap();
        git(
            repo,
            &["remote", "add", "origin", remote_path],
            READ_TIMEOUT,
        )
        .await
        .unwrap();
        std::fs::write(dir.path().join("a.txt"), "one\n").unwrap();
        stage(repo, &["a.txt".to_string()]).await.unwrap();
        commit(repo, "feat: one").await.unwrap();

        push(repo).await.unwrap();
        let after_push = status(repo).await.unwrap();
        assert_eq!(after_push.upstream.as_deref(), Some("origin/main"));
        assert_eq!((after_push.ahead, after_push.behind), (0, 0));

        let other = tempfile::tempdir().unwrap();
        let other_path = other.path().to_str().unwrap();
        git(other_path, &["clone", "-q", remote_path, "."], READ_TIMEOUT)
            .await
            .unwrap();
        for args in [
            vec!["config", "user.email", "o@o.dev"],
            vec!["config", "user.name", "o"],
            vec!["config", "commit.gpgsign", "false"],
        ] {
            git(other_path, &args, READ_TIMEOUT).await.unwrap();
        }
        std::fs::write(other.path().join("b.txt"), "two\n").unwrap();
        stage(other_path, &["b.txt".to_string()]).await.unwrap();
        commit(other_path, "feat: two").await.unwrap();
        push(other_path).await.unwrap();

        fetch(repo).await.unwrap();
        assert_eq!(status(repo).await.unwrap().behind, 1);
        pull(repo).await.unwrap();
        let synced = status(repo).await.unwrap();
        assert_eq!((synced.ahead, synced.behind), (0, 0));
        assert!(dir.path().join("b.txt").exists());

        std::fs::write(dir.path().join("a.txt"), "local\n").unwrap();
        stage(repo, &["a.txt".to_string()]).await.unwrap();
        commit(repo, "feat: local").await.unwrap();
        std::fs::write(other.path().join("b.txt"), "remote\n").unwrap();
        stage(other_path, &["b.txt".to_string()]).await.unwrap();
        commit(other_path, "feat: remote").await.unwrap();
        push(other_path).await.unwrap();
        fetch(repo).await.unwrap();
        assert!(
            push(repo).await.is_err(),
            "a diverged push must be rejected, never forced"
        );
        assert!(pull(repo).await.is_err(), "a diverged pull must not merge");
    }
}
