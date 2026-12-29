use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::{GitSnapshot, RunRecord};
use crate::tools::run_git;

const MAX_HASH_BYTES: u64 = 20_000_000;
const MAX_DIRTY: usize = 2_000;

/// Paths from `git status --porcelain=v1 -z`. A rename or copy entry is
/// followed by its original path, which is skipped.
pub fn parse_status_z(raw: &str) -> Vec<String> {
    let mut paths = Vec::new();
    let mut tokens = raw.split('\0');
    while let Some(token) = tokens.next() {
        if token.len() < 4 {
            continue;
        }
        let (status, path) = token.split_at(3);
        if status.contains('R') || status.contains('C') {
            tokens.next();
        }
        if status.starts_with('!') {
            continue;
        }
        paths.push(path.to_string());
    }
    paths
}

pub(super) fn fingerprint(path: &Path) -> String {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return "deleted".to_string();
    };
    if !metadata.is_file() {
        return "dir".to_string();
    }
    if metadata.len() > MAX_HASH_BYTES {
        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |elapsed| elapsed.as_secs());
        return format!("large:{}:{modified}", metadata.len());
    }
    match std::fs::read(path) {
        Ok(bytes) => {
            let digest = Sha256::digest(&bytes);
            format!("sha256:{}", &hex::encode(digest)[..16])
        }
        Err(_) => "unreadable".to_string(),
    }
}

pub async fn snapshot(project_path: &str) -> GitSnapshot {
    let inside = run_git(project_path, &["rev-parse", "--is-inside-work-tree"])
        .await
        .map(|out| out.trim() == "true")
        .unwrap_or(false);
    if !inside {
        return GitSnapshot::default();
    }
    let branch = run_git(project_path, &["rev-parse", "--abbrev-ref", "HEAD"])
        .await
        .map(|out| out.trim().to_string())
        .unwrap_or_default();
    let head = run_git(project_path, &["rev-parse", "HEAD"])
        .await
        .map(|out| out.trim().to_string())
        .unwrap_or_default();
    let status = run_git(project_path, &["status", "--porcelain=v1", "-z", "-uall"])
        .await
        .unwrap_or_default();
    let root = project_path.to_string();
    let dirty = tokio::task::spawn_blocking(move || {
        parse_status_z(&status)
            .into_iter()
            .take(MAX_DIRTY)
            .map(|path| {
                let print = fingerprint(&Path::new(&root).join(&path));
                (path, print)
            })
            .collect::<BTreeMap<_, _>>()
    })
    .await
    .unwrap_or_default();
    GitSnapshot {
        is_git: true,
        branch,
        head,
        dirty,
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionDiff {
    pub is_git: bool,
    pub branch_changed: bool,
    pub head_moved: bool,
    /// Clean when the run began, dirty now: the agent's own changes.
    pub changed: Vec<String>,
    /// Already dirty when the run began, with different content now.
    pub touched_preexisting: Vec<String>,
    /// Already dirty and unchanged: not the agent's doing.
    pub untouched_preexisting: Vec<String>,
    /// Dirty when the run began, clean now: committed or reverted.
    pub no_longer_dirty: Vec<String>,
}

pub fn compare(baseline: &GitSnapshot, current: &GitSnapshot) -> SessionDiff {
    let mut diff = SessionDiff {
        is_git: baseline.is_git && current.is_git,
        branch_changed: baseline.branch != current.branch,
        head_moved: !baseline.head.is_empty() && baseline.head != current.head,
        ..SessionDiff::default()
    };
    for (path, print) in &current.dirty {
        match baseline.dirty.get(path) {
            None => diff.changed.push(path.clone()),
            Some(before) if before != print => diff.touched_preexisting.push(path.clone()),
            Some(_) => diff.untouched_preexisting.push(path.clone()),
        }
    }
    for path in baseline.dirty.keys() {
        if !current.dirty.contains_key(path) {
            diff.no_longer_dirty.push(path.clone());
        }
    }
    diff
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileStat {
    pub path: String,
    pub added: Option<u64>,
    pub deleted: Option<u64>,
}

pub fn parse_numstat(raw: &str) -> Vec<FileStat> {
    raw.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let (added, deleted, path) = (parts.next()?, parts.next()?, parts.next()?);
            Some(FileStat {
                path: path.to_string(),
                added: added.parse().ok(),
                deleted: deleted.parse().ok(),
            })
        })
        .collect()
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitEvidence {
    pub diff: SessionDiff,
    pub commits: Vec<String>,
    pub committed_files: Vec<String>,
    pub stats: Vec<FileStat>,
    pub branch: String,
    pub baseline_branch: String,
}

pub async fn collect_evidence(run: &RunRecord) -> GitEvidence {
    evidence_since(&run.project_path, &run.baseline).await
}

pub async fn evidence_since(project_path: &str, baseline: &GitSnapshot) -> GitEvidence {
    let now_snapshot = snapshot(project_path).await;
    let diff = compare(baseline, &now_snapshot);
    let mut evidence = GitEvidence {
        branch: now_snapshot.branch.clone(),
        baseline_branch: baseline.branch.clone(),
        diff,
        ..GitEvidence::default()
    };
    if !evidence.diff.is_git {
        return evidence;
    }
    if evidence.diff.head_moved {
        let range = format!("{}..HEAD", baseline.head);
        evidence.commits = run_git(project_path, &["log", "--format=%h %s", "-n", "20", &range])
            .await
            .map(|out| out.lines().map(str::to_string).collect())
            .unwrap_or_default();
        evidence.committed_files = run_git(project_path, &["diff", "--name-only", &range])
            .await
            .map(|out| out.lines().take(200).map(str::to_string).collect())
            .unwrap_or_default();
    }
    let mut touched: Vec<&String> = evidence
        .diff
        .changed
        .iter()
        .chain(&evidence.diff.touched_preexisting)
        .collect();
    touched.truncate(60);
    if !touched.is_empty() {
        let mut args: Vec<&str> = vec!["diff", "--numstat", "HEAD", "--"];
        args.extend(touched.iter().map(|path| path.as_str()));
        evidence.stats = run_git(project_path, &args)
            .await
            .map(|out| parse_numstat(&out))
            .unwrap_or_default();
    }
    evidence
}

pub fn changed_paths(evidence: &GitEvidence) -> BTreeSet<String> {
    evidence
        .diff
        .changed
        .iter()
        .chain(&evidence.diff.touched_preexisting)
        .chain(&evidence.committed_files)
        .cloned()
        .collect()
}
