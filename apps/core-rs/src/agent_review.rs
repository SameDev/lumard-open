use lumard_language::{tr, trf};
use std::path::{Component, Path, PathBuf};

use serde::Serialize;

use crate::agent_runs::{self, GitSnapshot, RunRecord};
use crate::security::redaction::redact_sensitive_text;
use crate::tools::run_git;
use crate::util::now;

const MAX_DIFF_BYTES: usize = 200_000;

fn data_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("lumard")
}

fn worktrees_dir() -> PathBuf {
    data_dir().join("worktrees")
}

fn backups_dir() -> PathBuf {
    data_dir().join("discarded")
}

/// A relative path out of `git status`: never absolute, never leaving the tree.
fn is_safe_relative(path: &str) -> bool {
    let path = Path::new(path);
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

pub struct Worktree {
    pub path: String,
    pub branch: String,
}

/// Gives a run its own checkout on a new branch, so several agents can work
/// on one repository without touching each other or the user's working tree.
pub async fn create_worktree(repo: &str, run_id: &str) -> Result<Worktree, String> {
    let short: String = run_id.chars().take(8).collect();
    let branch = format!("lumard/run-{short}");
    let path = worktrees_dir().join(&short);
    std::fs::create_dir_all(worktrees_dir()).map_err(|error| error.to_string())?;
    let path_text = path.to_string_lossy().into_owned();
    run_git(
        repo,
        &["worktree", "add", "-b", &branch, &path_text, "HEAD"],
    )
    .await?;
    Ok(Worktree {
        path: path_text,
        branch,
    })
}

/// Points the worktree's `node_modules` at the repository's, so the agent can
/// run the project's tools without a fresh install. Writes through the link
/// land in the repository's copy — hence opt-in.
pub fn link_dependencies(source: &str, worktree: &str) -> bool {
    let from = Path::new(source).join("node_modules");
    let to = Path::new(worktree).join("node_modules");
    from.is_dir() && !to.exists() && std::os::unix::fs::symlink(from, to).is_ok()
}

pub async fn remove_worktree(source: &str, path: &str, branch: &str) {
    let _ = run_git(source, &["worktree", "remove", "--force", path]).await;
    let _ = run_git(source, &["branch", "-D", branch]).await;
}

#[derive(Debug, Serialize, PartialEq)]
pub struct FileDiff {
    pub path: String,
    pub diff: String,
    pub truncated: bool,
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

/// What one file of the run looks like against the starting point. Only a
/// path the run's Git evidence lists can be asked for, so this never becomes
/// a way to read arbitrary files.
pub async fn file_diff(run: &RunRecord, path: &str) -> Result<FileDiff, String> {
    diff_since(&run.project_path, &run.baseline, path).await
}

pub async fn diff_since(
    project_path: &str,
    baseline: &GitSnapshot,
    path: &str,
) -> Result<FileDiff, String> {
    if !is_safe_relative(path) {
        return Err(tr("Caminho inválido.", "Invalid path.").to_string());
    }
    let evidence = agent_runs::evidence_since(project_path, baseline).await;
    if !agent_runs::changed_paths(&evidence).contains(path) {
        return Err(tr(
            "Este arquivo não está entre as mudanças desta sessão.",
            "This file is not among the changes of this session.",
        )
        .to_string());
    }
    let tracked = run_git(project_path, &["ls-files", "--error-unmatch", "--", path])
        .await
        .is_ok();
    let raw = if tracked {
        run_git(project_path, &["diff", &baseline.head, "--", path]).await?
    } else {
        let root = std::fs::canonicalize(project_path).map_err(|error| error.to_string())?;
        let file = std::fs::canonicalize(root.join(path)).map_err(|_| {
            tr("O arquivo não existe mais.", "The file no longer exists.").to_string()
        })?;
        if !file.starts_with(&root) {
            return Err(tr("Caminho inválido.", "Invalid path.").to_string());
        }
        let bytes = std::fs::read(&file).map_err(|error| error.to_string())?;
        match String::from_utf8(bytes) {
            Ok(text) => as_added_lines(&text),
            Err(_) => tr("arquivo binário", "binary file").to_string(),
        }
    };
    let (diff, truncated) = clip(redact_sensitive_text(&raw));
    Ok(FileDiff {
        path: path.to_string(),
        diff,
        truncated,
    })
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OrphanWorktree {
    pub path: String,
    pub branch: Option<String>,
    pub size_bytes: u64,
}

fn dir_size(path: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => dir_size(&entry.path()),
            Ok(kind) if kind.is_file() => entry.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

/// Worktree folders under Lumard's own directory that no run record points at.
pub async fn orphan_worktrees(known_paths: &[String]) -> Vec<OrphanWorktree> {
    let Ok(entries) = std::fs::read_dir(worktrees_dir()) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let text = path.to_string_lossy().into_owned();
        if !path.is_dir() || known_paths.contains(&text) {
            continue;
        }
        let branch = run_git(&text, &["rev-parse", "--abbrev-ref", "HEAD"])
            .await
            .ok()
            .map(|out| out.trim().to_string())
            .filter(|name| name.starts_with("lumard/run-"));
        found.push(OrphanWorktree {
            size_bytes: dir_size(&path),
            path: text,
            branch,
        });
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

/// Removes one orphan worktree: its diff is saved first, then the checkout
/// and its `lumard/run-*` branch go. Anything outside Lumard's worktree
/// directory, or still owned by a run, is refused.
pub async fn clean_orphan_worktree(
    path: &str,
    known_paths: &[String],
) -> Result<Discarded, String> {
    let root = std::fs::canonicalize(worktrees_dir())
        .map_err(|_| tr("Sem worktrees.", "No worktrees.").to_string())?;
    let target = std::fs::canonicalize(path).map_err(|_| {
        tr("Esse worktree não existe.", "That worktree does not exist.").to_string()
    })?;
    if target.parent() != Some(root.as_path()) {
        return Err(tr(
            "Só worktrees criados pelo Lumard podem ser limpos aqui.",
            "Only worktrees created by Lumard can be cleaned up here.",
        )
        .to_string());
    }
    let text = target.to_string_lossy().into_owned();
    if known_paths
        .iter()
        .any(|known| *known == text || *known == path)
    {
        return Err(tr(
            "Esse worktree ainda pertence a uma sessão.",
            "That worktree still belongs to a session.",
        )
        .to_string());
    }
    let mut outcome = Discarded::default();
    let backup = backups_dir().join(format!(
        "orfao-{}-{}",
        target.file_name().and_then(|n| n.to_str()).unwrap_or("wt"),
        now().replace([':', '.'], "-")
    ));
    let _ = run_git(&text, &["add", "-A"]).await;
    if let Ok(patch) = run_git(&text, &["diff", "--cached", "HEAD"]).await {
        if !patch.trim().is_empty() {
            std::fs::create_dir_all(&backup).map_err(|error| error.to_string())?;
            std::fs::write(backup.join("run.patch"), patch).map_err(|error| error.to_string())?;
            outcome.backup_dir = Some(backup.to_string_lossy().into_owned());
        }
    }
    let branch = run_git(&text, &["rev-parse", "--abbrev-ref", "HEAD"])
        .await
        .ok()
        .map(|out| out.trim().to_string())
        .filter(|name| name.starts_with("lumard/run-"));
    let common = run_git(&text, &["rev-parse", "--git-common-dir"])
        .await
        .ok()
        .map(|out| PathBuf::from(out.trim()))
        .map(|dir| {
            if dir.is_absolute() {
                dir
            } else {
                target.join(dir)
            }
        });
    let removed = match &common {
        Some(common) => {
            let repo = common.parent().map(|p| p.to_string_lossy().into_owned());
            match repo {
                Some(repo) => {
                    let ok = run_git(&repo, &["worktree", "remove", "--force", &text])
                        .await
                        .is_ok();
                    if let Some(branch) = &branch {
                        let _ = run_git(&repo, &["branch", "-D", branch]).await;
                    }
                    ok
                }
                None => false,
            }
        }
        None => false,
    };
    if !removed {
        std::fs::remove_dir_all(&target).map_err(|error| error.to_string())?;
    }
    outcome.restored.push(text);
    Ok(outcome)
}

/// Splits a unified diff of one file into its header and its hunks.
fn split_hunks(diff: &str) -> (String, Vec<String>) {
    let mut header = String::new();
    let mut hunks: Vec<String> = Vec::new();
    for line in diff.split_inclusive('\n') {
        if line.starts_with("@@") {
            hunks.push(String::new());
        }
        match hunks.last_mut() {
            Some(current) => current.push_str(line),
            None => header.push_str(line),
        }
    }
    (header, hunks)
}

async fn git_apply_reverse(dir: &str, patch: &str) -> Result<(), String> {
    use tokio::io::AsyncWriteExt;
    let mut child = tokio::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["apply", "-R", "--recount", "--whitespace=nowarn", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(patch.as_bytes())
            .await
            .map_err(|error| error.to_string())?;
    }
    let output = child
        .wait_with_output()
        .await
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

/// Throws away one hunk of one file, leaving the agent's other changes. Only
/// files that were clean when the run began, and tracked, qualify: anywhere
/// else the hunk cannot be told apart from the user's own edits. The whole file
/// is copied to the backup folder first.
pub async fn discard_hunk(run: &RunRecord, path: &str, index: usize) -> Result<Discarded, String> {
    if !is_safe_relative(path) {
        return Err(tr("Caminho inválido.", "Invalid path.").to_string());
    }
    let evidence = agent_runs::collect_evidence(run).await;
    if evidence.diff.head_moved || evidence.diff.branch_changed {
        return Err(tr(
            "O agente criou commits ou trocou de branch; desfaça isso no Git, não aqui.",
            "The agent created commits or switched branches; undo that in Git, not here.",
        )
        .to_string());
    }
    if !evidence.diff.changed.iter().any(|changed| changed == path) {
        return Err(tr(
            "Só dá para descartar trechos de arquivos que estavam limpos quando o run começou.",
            "You can only discard hunks of files that were clean when the run started.",
        )
        .to_string());
    }
    let tracked = run_git(
        &run.project_path,
        &["ls-files", "--error-unmatch", "--", path],
    )
    .await
    .is_ok();
    if !tracked {
        return Err(tr(
            "Arquivo novo não tem trechos; descarte o run ou apague o arquivo.",
            "A new file has no hunks; discard the run or delete the file.",
        )
        .to_string());
    }
    let diff = run_git(&run.project_path, &["diff", "HEAD", "--", path]).await?;
    let (header, hunks) = split_hunks(&diff);
    let Some(hunk) = hunks.get(index) else {
        return Err(tr(
            "Esse trecho não existe mais; recarregue o diff.",
            "That hunk no longer exists; reload the diff.",
        )
        .to_string());
    };
    let root = backup_root(run);
    copy_into(&root, path, &Path::new(&run.project_path).join(path));
    git_apply_reverse(&run.project_path, &format!("{header}{hunk}")).await?;
    Ok(Discarded {
        restored: vec![trf!("{path} (trecho {})", "{path} (hunk {})", index + 1)],
        skipped: Vec::new(),
        backup_dir: Some(root.to_string_lossy().into_owned()),
    })
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppliedConflictResolution {
    pub files: Vec<String>,
    pub backup_dir: String,
}

/// Copies reviewed conflict resolutions from an isolated run back into the
/// original merge/rebase tree, backs up every original file, and stages only
/// those paths so Git can continue the pending operation.
pub async fn apply_conflict_resolution(
    run: &RunRecord,
) -> Result<AppliedConflictResolution, String> {
    let source = run.conflict_source_path.as_deref().ok_or_else(|| {
        tr(
            "Esta sessão não é uma resolução isolada de conflitos.",
            "This session is not an isolated conflict resolution.",
        )
        .to_string()
    })?;
    if run.review.as_ref().map(|review| review.decision.as_str()) != Some("accepted") {
        return Err(tr(
            "Revise e aceite a resolução do agente antes de aplicá-la.",
            "Review and accept the agent's resolution before applying it.",
        )
        .to_string());
    }
    if run.conflict_paths.is_empty()
        || run
            .conflict_paths
            .iter()
            .any(|path| !crate::git_workspace::safe_conflict_path(path))
    {
        return Err(tr(
            "A lista de arquivos de conflito desta sessão é inválida.",
            "The list of conflicted files of this session is invalid.",
        )
        .to_string());
    }
    let status = crate::git_workspace::status(source).await?;
    if status.operation.is_none() {
        return Err(tr(
            "A operação de merge/rebase já não está em andamento.",
            "The merge/rebase operation is no longer in progress.",
        )
        .to_string());
    }
    if run.conflict_paths.iter().any(|path| {
        !status
            .files
            .iter()
            .any(|file| file.conflicted && file.path == *path)
    }) {
        return Err(tr(
            "Os conflitos mudaram desde que o agente começou; atualize e revise novamente.",
            "The conflicts changed since the agent started; refresh and review again.",
        )
        .to_string());
    }
    let source_root = std::fs::canonicalize(source).map_err(|error| error.to_string())?;
    let run_root = std::fs::canonicalize(&run.project_path).map_err(|error| error.to_string())?;
    let mut resolved = Vec::new();
    for relative in &run.conflict_paths {
        let source_candidate = source_root.join(relative);
        let run_candidate = run_root.join(relative);
        let source_meta = std::fs::symlink_metadata(&source_candidate).map_err(|_| {
            trf!(
                "O arquivo {relative} não existe mais na árvore original.",
                "The file {relative} no longer exists in the original tree."
            )
        })?;
        let run_meta = std::fs::symlink_metadata(&run_candidate).map_err(|_| {
            trf!(
                "O agente removeu o arquivo {relative}.",
                "The agent removed the file {relative}."
            )
        })?;
        if source_meta.file_type().is_symlink()
            || run_meta.file_type().is_symlink()
            || !source_meta.is_file()
            || !run_meta.is_file()
        {
            return Err(trf!(
                "O arquivo {relative} precisa ser regular, sem symlink.",
                "The file {relative} must be a regular file, not a symlink."
            ));
        }
        let target = std::fs::canonicalize(source_candidate).map_err(|_| {
            trf!(
                "O arquivo {relative} não existe mais na árvore original.",
                "The file {relative} no longer exists in the original tree."
            )
        })?;
        let candidate = std::fs::canonicalize(run_candidate).map_err(|_| {
            trf!(
                "O agente removeu o arquivo {relative}.",
                "The agent removed the file {relative}."
            )
        })?;
        if !target.starts_with(&source_root) || !candidate.starts_with(&run_root) {
            return Err(tr(
                "Um caminho de conflito saiu da raiz do repositório.",
                "A conflict path left the repository root.",
            )
            .to_string());
        }
        let bytes = std::fs::read(&candidate).map_err(|error| error.to_string())?;
        if bytes.len() > 20_000_000 {
            return Err(trf!(
                "O arquivo {relative} excede o limite de 20 MB.",
                "The file {relative} is over the 20 MB limit."
            ));
        }
        let content = String::from_utf8(bytes).map_err(|_| {
            trf!(
                "O arquivo {relative} não é texto UTF-8.",
                "The file {relative} is not UTF-8 text."
            )
        })?;
        if has_conflict_markers(&content) {
            return Err(trf!(
                "O agente ainda deixou marcadores de conflito em {relative}.",
                "The agent still left conflict markers in {relative}."
            ));
        }
        resolved.push((relative.clone(), target, content));
    }
    let backup = backup_root(run);
    for (relative, target, _) in &resolved {
        let backup_file = backup.join(relative);
        if let Some(parent) = backup_file.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::copy(target, &backup_file).map_err(|error| error.to_string())?;
    }
    for (_, target, content) in &resolved {
        std::fs::write(target, content).map_err(|error| error.to_string())?;
    }
    let mut args = vec!["add", "--"];
    args.extend(run.conflict_paths.iter().map(String::as_str));
    run_git(source, &args).await?;
    Ok(AppliedConflictResolution {
        files: run.conflict_paths.clone(),
        backup_dir: backup.to_string_lossy().into_owned(),
    })
}

fn has_conflict_markers(text: &str) -> bool {
    text.lines().any(|line| {
        let trimmed = line.trim_start();
        ["<<<<<<< ", "=======", ">>>>>>> ", "||||||| "]
            .iter()
            .any(|marker| trimmed.starts_with(marker))
    })
}

#[derive(Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Discarded {
    pub restored: Vec<String>,
    pub skipped: Vec<String>,
    pub backup_dir: Option<String>,
}

fn backup_root(run: &RunRecord) -> PathBuf {
    let short: String = run.id.chars().take(8).collect();
    backups_dir().join(format!("{short}-{}", now().replace([':', '.'], "-")))
}

fn copy_into(root: &Path, relative: &str, from: &Path) {
    let target = root.join(relative);
    if let Some(parent) = target.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::copy(from, target);
}

/// Throws away what the agent did to files that were clean when it started.
/// Files that were already dirty are left alone (their earlier edits cannot
/// be told apart), and everything removed is copied to a backup folder first.
pub async fn discard_changes(run: &RunRecord) -> Result<Discarded, String> {
    let evidence = agent_runs::collect_evidence(run).await;
    if !evidence.diff.is_git {
        return Err(tr(
            "O projeto não é um repositório Git; não há como desfazer com segurança.",
            "The project is not a Git repository; there is no safe way to undo.",
        )
        .to_string());
    }
    if evidence.diff.head_moved || evidence.diff.branch_changed {
        return Err(tr(
            "O agente criou commits ou trocou de branch; desfaça isso no Git, não aqui.",
            "The agent created commits or switched branches; undo that in Git, not here.",
        )
        .to_string());
    }
    let root = backup_root(run);
    let mut outcome = Discarded {
        skipped: evidence.diff.touched_preexisting.clone(),
        ..Discarded::default()
    };
    for path in &evidence.diff.changed {
        if !is_safe_relative(path) {
            outcome.skipped.push(path.clone());
            continue;
        }
        let full = Path::new(&run.project_path).join(path);
        if full.is_file() {
            copy_into(&root, path, &full);
        }
        let tracked = run_git(
            &run.project_path,
            &["ls-files", "--error-unmatch", "--", path],
        )
        .await
        .is_ok();
        let restored = if tracked {
            run_git(
                &run.project_path,
                &[
                    "restore",
                    "--source=HEAD",
                    "--staged",
                    "--worktree",
                    "--",
                    path,
                ],
            )
            .await
            .is_ok()
        } else {
            std::fs::remove_file(&full).is_ok()
        };
        if restored {
            outcome.restored.push(path.clone());
        } else {
            outcome.skipped.push(path.clone());
        }
    }
    if root.exists() {
        outcome.backup_dir = Some(root.to_string_lossy().into_owned());
    }
    Ok(outcome)
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Committed {
    pub commit: String,
    pub branch: String,
    pub merge_command: String,
}

/// Saves the agent's work on the run's own branch with the user's message. It
/// never merges: the command that would is handed back to be run by hand.
pub async fn commit_worktree(run: &RunRecord, message: &str) -> Result<Committed, String> {
    let (Some(source), Some(branch)) = (run.source_path.as_deref(), run.branch.as_deref()) else {
        return Err(tr(
            "Só um run isolado tem uma branch própria para receber o commit.",
            "Only an isolated run has its own branch to receive the commit.",
        )
        .to_string());
    };
    let message = message.trim();
    if message.is_empty() || message.chars().count() > 300 {
        return Err(tr(
            "A mensagem do commit deve ter de 1 a 300 caracteres.",
            "The commit message must have 1 to 300 characters.",
        )
        .to_string());
    }
    run_git(&run.project_path, &["add", "-A"]).await?;
    let staged = run_git(&run.project_path, &["diff", "--cached", "--name-only"]).await?;
    if staged.trim().is_empty() {
        return Err(tr(
            "Não há mudanças para commitar neste worktree.",
            "There are no changes to commit in this worktree.",
        )
        .to_string());
    }
    run_git(&run.project_path, &["commit", "-q", "-m", message]).await?;
    let commit = run_git(&run.project_path, &["rev-parse", "--short", "HEAD"])
        .await?
        .trim()
        .to_string();
    Ok(Committed {
        commit,
        branch: branch.to_string(),
        merge_command: format!("git -C {source} merge --no-ff {branch}"),
    })
}

/// Merges an isolated run's branch into whatever the repository has checked
/// out. Only reached after the user's GO. A refused or conflicting merge is
/// aborted, leaving the repository as it was.
pub async fn merge_branch(run: &RunRecord) -> Result<String, String> {
    let (Some(source), Some(branch)) = (run.source_path.as_deref(), run.branch.as_deref()) else {
        return Err(tr(
            "Só um run isolado tem uma branch para mesclar.",
            "Only an isolated run has a branch to merge.",
        )
        .to_string());
    };
    let pending = run_git(&run.project_path, &["status", "--porcelain"])
        .await
        .unwrap_or_default();
    if !pending.trim().is_empty() {
        return Err(tr(
            "O worktree tem mudanças não commitadas; aceite com uma mensagem de commit antes.",
            "The worktree has uncommitted changes; accept with a commit message first.",
        )
        .to_string());
    }
    let ahead = run_git(source, &["rev-list", "--count", &format!("HEAD..{branch}")]).await?;
    if ahead.trim() == "0" {
        return Err(tr(
            "A branch não tem nada novo para mesclar.",
            "The branch has nothing new to merge.",
        )
        .to_string());
    }
    let message = format!("Merge {branch}");
    match run_git(source, &["merge", "--no-ff", "-m", &message, branch]).await {
        Ok(_) => Ok(format!("{branch} mesclada")),
        Err(error) => {
            let _ = run_git(source, &["merge", "--abort"]).await;
            let detail = error.trim();
            Err(trf!("O Git recusou o merge (conflito ou mudanças locais no caminho); nada foi alterado.{}", "Git refused the merge (conflict or local changes in the way); nothing was changed.{}",
                if detail.is_empty() { String::new() } else { format!(" {detail}") }
            ))
        }
    }
}

/// Removes the worktree directory but keeps its branch, once nothing in it
/// would be lost.
pub async fn release_worktree(run: &RunRecord) -> Result<(), String> {
    let Some(source) = run.source_path.as_deref() else {
        return Err(tr(
            "Esta sessão não usa um worktree próprio.",
            "This session does not use its own worktree.",
        )
        .to_string());
    };
    let pending = run_git(&run.project_path, &["status", "--porcelain"])
        .await
        .unwrap_or_default();
    if !pending.trim().is_empty() {
        return Err(tr(
            "O worktree tem mudanças não commitadas; faça o commit ou descarte antes de liberar.",
            "The worktree has uncommitted changes; commit or discard them before releasing it.",
        )
        .to_string());
    }
    run_git(source, &["worktree", "remove", &run.project_path]).await?;
    Ok(())
}

/// Throws away an isolated run: the worktree and its branch. The whole diff
/// is saved as a patch first.
pub async fn discard_worktree(run: &RunRecord) -> Result<Discarded, String> {
    let (Some(source), Some(branch)) = (run.source_path.as_deref(), run.branch.as_deref()) else {
        return Err(tr(
            "Esta sessão não usa um worktree próprio.",
            "This session does not use its own worktree.",
        )
        .to_string());
    };
    let root = backup_root(run);
    let mut outcome = Discarded::default();
    let _ = run_git(&run.project_path, &["add", "-A"]).await;
    if let Ok(patch) = run_git(&run.project_path, &["diff", "--cached", "HEAD"]).await {
        if !patch.trim().is_empty() {
            std::fs::create_dir_all(&root).map_err(|error| error.to_string())?;
            std::fs::write(root.join("run.patch"), patch).map_err(|error| error.to_string())?;
            outcome.backup_dir = Some(root.to_string_lossy().into_owned());
        }
    }
    remove_worktree(source, &run.project_path, branch).await;
    outcome.restored.push(run.project_path.clone());
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_runs::{snapshot, RunRecord};

    fn git(path: &Path, args: &[&str]) {
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(path)
            .args(args)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .status()
            .expect("git");
        assert!(status.success(), "git {args:?}");
    }

    async fn repo() -> (tempfile::TempDir, RunRecord) {
        static DATA: std::sync::Once = std::sync::Once::new();
        DATA.call_once(|| {
            let data = tempfile::tempdir().expect("data dir").keep();
            std::env::set_var("XDG_DATA_HOME", data);
        });
        let dir = tempfile::tempdir().expect("tempdir");
        git(dir.path(), &["init", "-q", "-b", "main"]);
        std::fs::write(dir.path().join("keep.txt"), "um\n").unwrap();
        std::fs::write(dir.path().join("dirty.txt"), "antes\n").unwrap();
        git(dir.path(), &["add", "."]);
        git(dir.path(), &["commit", "-q", "-m", "base"]);
        std::fs::write(dir.path().join("dirty.txt"), "ja sujo\n").unwrap();
        let path = dir.path().to_string_lossy().into_owned();
        let baseline = snapshot(&path).await;
        let run = RunRecord {
            id: "abcdef1234567890".into(),
            project_path: path,
            baseline,
            ..RunRecord::default()
        };
        (dir, run)
    }

    #[test]
    fn accepts_only_plain_relative_paths() {
        assert!(is_safe_relative("src/a.rs"));
        assert!(!is_safe_relative("../x"));
        assert!(!is_safe_relative("/etc/passwd"));
        assert!(!is_safe_relative("a/../../b"));
        assert!(!is_safe_relative(""));
    }

    #[tokio::test]
    async fn shows_the_diff_of_a_session_file_and_refuses_any_other() {
        let (dir, run) = repo().await;
        std::fs::write(dir.path().join("keep.txt"), "um\ndois\n").unwrap();
        std::fs::write(dir.path().join("novo.txt"), "a\nb\n").unwrap();

        let changed = file_diff(&run, "keep.txt").await.unwrap();
        assert!(changed.diff.contains("+dois"));
        let created = file_diff(&run, "novo.txt").await.unwrap();
        assert!(created.diff.contains("+a") && created.diff.contains("novo arquivo"));
        assert!(file_diff(&run, "../etc/passwd").await.is_err());
        assert!(file_diff(&run, "outro.txt").await.is_err());
    }

    #[tokio::test]
    async fn discarding_restores_clean_files_but_leaves_the_already_dirty_one() {
        let (dir, run) = repo().await;
        std::fs::write(dir.path().join("keep.txt"), "mexido\n").unwrap();
        std::fs::write(dir.path().join("novo.txt"), "criado\n").unwrap();
        std::fs::write(dir.path().join("dirty.txt"), "agente mexeu\n").unwrap();

        let outcome = discard_changes(&run).await.unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.path().join("keep.txt")).unwrap(),
            "um\n"
        );
        assert!(!dir.path().join("novo.txt").exists());
        assert_eq!(
            std::fs::read_to_string(dir.path().join("dirty.txt")).unwrap(),
            "agente mexeu\n"
        );
        assert!(outcome.skipped.contains(&"dirty.txt".to_string()));
        let backup = PathBuf::from(outcome.backup_dir.expect("backup"));
        assert_eq!(
            std::fs::read_to_string(backup.join("novo.txt")).unwrap(),
            "criado\n"
        );
        std::fs::remove_dir_all(backup).ok();
    }

    #[tokio::test]
    async fn discarding_refuses_after_the_agent_committed() {
        let (dir, run) = repo().await;
        std::fs::write(dir.path().join("keep.txt"), "mexido\n").unwrap();
        git(dir.path(), &["commit", "-q", "-am", "agente commitou"]);
        let error = discard_changes(&run).await.unwrap_err();
        assert!(error.contains("commits"));
    }

    #[tokio::test]
    async fn committing_keeps_the_work_on_the_branch_and_releasing_needs_a_clean_tree() {
        let (dir, _) = repo().await;
        let source = dir.path().to_string_lossy().into_owned();
        let id = format!("{:x}c0ffee00", std::process::id());
        let worktree = create_worktree(&source, &id).await.unwrap();
        std::fs::write(Path::new(&worktree.path).join("feito.txt"), "pronto\n").unwrap();
        let run = RunRecord {
            id,
            project_path: worktree.path.clone(),
            source_path: Some(source.clone()),
            branch: Some(worktree.branch.clone()),
            ..RunRecord::default()
        };
        assert!(release_worktree(&run)
            .await
            .unwrap_err()
            .contains("não commitadas"));
        assert!(commit_worktree(&run, "  ").await.is_err());

        let committed = commit_worktree(&run, "feat: o que o agente fez")
            .await
            .unwrap();
        assert!(committed
            .merge_command
            .contains("merge --no-ff lumard/run-"));
        let log = run_git(&source, &["log", "--format=%s", &worktree.branch, "-1"])
            .await
            .unwrap();
        assert_eq!(log.trim(), "feat: o que o agente fez");
        assert!(commit_worktree(&run, "de novo")
            .await
            .unwrap_err()
            .contains("Não há mudanças"));

        release_worktree(&run).await.unwrap();
        assert!(!Path::new(&worktree.path).exists());
        let branches = run_git(&source, &["branch", "--list", &worktree.branch])
            .await
            .unwrap();
        assert!(branches.contains(&worktree.branch));
    }

    #[tokio::test]
    async fn discarding_one_hunk_keeps_the_agents_other_changes() {
        let (dir, _) = repo().await;
        let lines: Vec<String> = (1..=40).map(|n| format!("linha {n}")).collect();
        std::fs::write(dir.path().join("grande.txt"), lines.join("\n") + "\n").unwrap();
        git(dir.path(), &["add", "."]);
        git(dir.path(), &["commit", "-q", "-m", "arquivo grande"]);
        let path = dir.path().to_string_lossy().into_owned();
        let run = RunRecord {
            id: "hunk000000000001".into(),
            project_path: path.clone(),
            baseline: snapshot(&path).await,
            ..RunRecord::default()
        };
        let mut edited = lines.clone();
        edited[2] = "linha 3 MUDADA".into();
        edited[35] = "linha 36 MUDADA".into();
        std::fs::write(dir.path().join("grande.txt"), edited.join("\n") + "\n").unwrap();

        let outcome = discard_hunk(&run, "grande.txt", 0).await.unwrap();
        let now = std::fs::read_to_string(dir.path().join("grande.txt")).unwrap();
        assert!(now.contains("linha 3\n") && !now.contains("linha 3 MUDADA"));
        assert!(now.contains("linha 36 MUDADA"));
        let backup = PathBuf::from(outcome.backup_dir.expect("backup"));
        assert!(std::fs::read_to_string(backup.join("grande.txt"))
            .unwrap()
            .contains("linha 3 MUDADA"));
        std::fs::remove_dir_all(backup).ok();

        assert!(discard_hunk(&run, "grande.txt", 5)
            .await
            .unwrap_err()
            .contains("não existe mais"));
        assert!(discard_hunk(&run, "dirty.txt", 0)
            .await
            .unwrap_err()
            .contains("estavam limpos"));
        assert!(discard_hunk(&run, "../x", 0).await.is_err());
    }

    #[tokio::test]
    async fn merging_needs_committed_work_and_a_conflict_leaves_the_repository_untouched() {
        let (dir, _) = repo().await;
        let source = dir.path().to_string_lossy().into_owned();
        let id = format!("{:x}aaaaaaaa", std::process::id());
        let worktree = create_worktree(&source, &id).await.unwrap();
        let run = RunRecord {
            id,
            project_path: worktree.path.clone(),
            source_path: Some(source.clone()),
            branch: Some(worktree.branch.clone()),
            ..RunRecord::default()
        };
        std::fs::write(Path::new(&worktree.path).join("keep.txt"), "do agente\n").unwrap();
        assert!(merge_branch(&run)
            .await
            .unwrap_err()
            .contains("não commitadas"));
        commit_worktree(&run, "feat: do agente").await.unwrap();

        std::fs::write(dir.path().join("keep.txt"), "do usuario\n").unwrap();
        git(dir.path(), &["commit", "-q", "-am", "mudou aqui também"]);
        let before = run_git(&source, &["rev-parse", "HEAD"]).await.unwrap();
        let error = merge_branch(&run).await.unwrap_err();
        assert!(error.contains("recusou"), "{error}");
        assert_eq!(
            run_git(&source, &["rev-parse", "HEAD"]).await.unwrap(),
            before
        );
        assert!(!dir.path().join(".git/MERGE_HEAD").exists());
        assert_eq!(
            std::fs::read_to_string(dir.path().join("keep.txt")).unwrap(),
            "do usuario\n"
        );

        let other = format!("{:x}bbbbbbbb", std::process::id());
        let clean = create_worktree(&source, &other).await.unwrap();
        std::fs::write(Path::new(&clean.path).join("novo.txt"), "limpo\n").unwrap();
        let clean_run = RunRecord {
            id: other,
            project_path: clean.path.clone(),
            source_path: Some(source.clone()),
            branch: Some(clean.branch.clone()),
            ..RunRecord::default()
        };
        commit_worktree(&clean_run, "feat: limpo").await.unwrap();
        assert_eq!(
            merge_branch(&clean_run).await.unwrap(),
            format!("{} mesclada", clean.branch)
        );
        assert!(dir.path().join("novo.txt").exists());
        assert!(merge_branch(&clean_run)
            .await
            .unwrap_err()
            .contains("nada novo"));
    }

    #[tokio::test]
    async fn finds_and_cleans_a_worktree_no_run_owns_but_never_one_that_is_owned() {
        let (dir, _) = repo().await;
        let source = dir.path().to_string_lossy().into_owned();
        let id = format!("{:x}0rphan00", std::process::id());
        let worktree = create_worktree(&source, &id).await.unwrap();
        std::fs::write(Path::new(&worktree.path).join("sobra.txt"), "sobra\n").unwrap();

        let owned = vec![worktree.path.clone()];
        assert!(!orphan_worktrees(&owned)
            .await
            .iter()
            .any(|o| o.path == worktree.path));
        assert!(clean_orphan_worktree(&worktree.path, &owned)
            .await
            .unwrap_err()
            .contains("pertence"));

        let orphans = orphan_worktrees(&[]).await;
        let mine = orphans
            .iter()
            .find(|o| o.path == worktree.path)
            .expect("listed");
        assert_eq!(mine.branch.as_deref(), Some(worktree.branch.as_str()));
        assert!(mine.size_bytes > 0);

        let cleaned = clean_orphan_worktree(&worktree.path, &[]).await.unwrap();
        assert!(!Path::new(&worktree.path).exists());
        let branches = run_git(&source, &["branch", "--list", &worktree.branch])
            .await
            .unwrap();
        assert!(branches.trim().is_empty());
        let backup = PathBuf::from(cleaned.backup_dir.expect("patch"));
        assert!(std::fs::read_to_string(backup.join("run.patch"))
            .unwrap()
            .contains("+sobra"));
        std::fs::remove_dir_all(backup).ok();

        assert!(clean_orphan_worktree("/etc", &[]).await.is_err());
        assert!(clean_orphan_worktree(&source, &[])
            .await
            .unwrap_err()
            .contains("criados pelo Lumard"));
    }

    #[tokio::test]
    async fn an_isolated_run_lives_in_its_own_worktree_and_is_discarded_with_a_patch() {
        let (dir, _) = repo().await;
        let source = dir.path().to_string_lossy().into_owned();
        let id = format!("{:x}deadbeef", std::process::id());
        let worktree = create_worktree(&source, &id).await.unwrap();
        assert!(Path::new(&worktree.path).join("keep.txt").exists());
        assert_eq!(
            std::fs::read_to_string(Path::new(&worktree.path).join("dirty.txt")).unwrap(),
            "antes\n"
        );
        std::fs::write(Path::new(&worktree.path).join("novo.txt"), "no worktree\n").unwrap();
        let run = RunRecord {
            id,
            project_path: worktree.path.clone(),
            source_path: Some(source.clone()),
            branch: Some(worktree.branch.clone()),
            baseline: snapshot(&worktree.path).await,
            ..RunRecord::default()
        };
        let outcome = discard_worktree(&run).await.unwrap();
        assert!(!Path::new(&worktree.path).exists());
        let branches = run_git(&source, &["branch", "--list", &worktree.branch])
            .await
            .unwrap();
        assert!(branches.trim().is_empty());
        let backup = PathBuf::from(outcome.backup_dir.expect("patch"));
        assert!(std::fs::read_to_string(backup.join("run.patch"))
            .unwrap()
            .contains("+no worktree"));
        std::fs::remove_dir_all(backup).ok();
    }
}
