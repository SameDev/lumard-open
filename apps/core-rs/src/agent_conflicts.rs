use lumard_language::trf;
use std::collections::{BTreeSet, HashSet};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::agent_sessions;
use crate::agent_wait_watch::agent_label;
use crate::proactive::alert;
use crate::server::SharedState;

const TICK: Duration = Duration::from_secs(10);
const MAX_FILES: usize = 5;

/// Other sessions at work in the same folder as this one.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    pub agents: Vec<&'static str>,
    /// Files both sides edited in their current turns. Empty when they only
    /// share the folder.
    pub files: Vec<String>,
}

/// A session in the middle of a turn, with the files it was seen editing.
#[derive(Debug, Clone)]
pub struct ActiveSession {
    pub pid: u32,
    pub agent: &'static str,
    pub project: String,
    pub root: PathBuf,
    pub edited: BTreeSet<PathBuf>,
}

/// The top of the checkout. Two worktrees of one repository have different
/// roots, so they never conflict.
pub fn checkout_root(cwd: &str) -> PathBuf {
    let cwd = Path::new(cwd);
    cwd.ancestors()
        .find(|folder| folder.join(".git").exists())
        .unwrap_or(cwd)
        .to_path_buf()
}

fn resolve(cwd: &str, path: &str) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in Path::new(cwd).join(path).components() {
        match part {
            Component::ParentDir => {
                plain.pop();
            }
            Component::CurDir => {}
            part => plain.push(part),
        }
    }
    plain.canonicalize().unwrap_or(plain)
}

/// Lines of `<epoch seconds> <path as written in JSON>`, one per edit.
fn parse_edits(raw: &str, cwd: &str, since: SystemTime) -> BTreeSet<PathBuf> {
    let since = since
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    raw.lines()
        .filter_map(|line| {
            let (at, path) = line.split_once(' ')?;
            let path: String = serde_json::from_str(&format!("\"{path}\"")).ok()?;
            (at.parse::<u64>().ok()? >= since && !path.is_empty()).then(|| resolve(cwd, &path))
        })
        .collect()
}

pub fn edited_since(dir: &Path, pid: u32, cwd: &str, since: SystemTime) -> BTreeSet<PathBuf> {
    std::fs::read_to_string(dir.join(format!("{pid}.edited")))
        .map(|raw| parse_edits(&raw, cwd, since))
        .unwrap_or_default()
}

pub fn conflict_of(sessions: &[ActiveSession], pid: u32) -> Option<Conflict> {
    let own = sessions.iter().find(|session| session.pid == pid)?;
    let mut sharing: Vec<&'static str> = Vec::new();
    let mut clashing: Vec<&'static str> = Vec::new();
    let mut files = BTreeSet::new();
    for other in sessions.iter().filter(|other| other.pid != pid) {
        let common: Vec<&PathBuf> = own.edited.intersection(&other.edited).collect();
        if !common.is_empty() {
            clashing.push(other.agent);
            files.extend(common);
        } else if own.root == other.root {
            sharing.push(other.agent);
        }
    }
    let agents = if clashing.is_empty() {
        sharing
    } else {
        clashing
    };
    (!agents.is_empty()).then(|| Conflict {
        agents,
        files: files
            .into_iter()
            .take(MAX_FILES)
            .map(|path| {
                path.strip_prefix(&own.root)
                    .unwrap_or(path)
                    .to_string_lossy()
                    .into_owned()
            })
            .collect(),
    })
}

type Pair = (u32, u32);

fn clashes(sessions: &[ActiveSession]) -> Vec<(Pair, &ActiveSession, &ActiveSession)> {
    let mut found = Vec::new();
    for (index, one) in sessions.iter().enumerate() {
        for other in &sessions[index + 1..] {
            if !one.edited.is_disjoint(&other.edited) {
                let pair = (one.pid.min(other.pid), one.pid.max(other.pid));
                found.push((pair, one, other));
            }
        }
    }
    found
}

/// Goes to Telegram too, so it never carries a file name.
fn compose(one: &ActiveSession, other: &ActiveSession) -> (String, String) {
    let who = if one.agent == other.agent {
        trf!(
            "Duas sessões do {} mudaram",
            "Two {} sessions changed",
            agent_label(one.agent)
        )
    } else {
        trf!(
            "{} e {} mudaram",
            "{} and {} changed",
            agent_label(one.agent),
            agent_label(other.agent)
        )
    };
    (
        trf!(
            "Dois agentes no mesmo arquivo em {}",
            "Two agents in the same file in {}",
            one.project
        ),
        trf!(
            "{who} o mesmo arquivo ao mesmo tempo. Um pode apagar o trabalho do outro.",
            "{who} the same file at the same time. One may erase the other's work."
        ),
    )
}

/// Alerts once per pair of sessions while both are still in the turn in which
/// they edited the same file.
pub fn start(state: SharedState) {
    if !state.config.proactive_enabled {
        return;
    }
    tokio::spawn(async move {
        let mut announced: HashSet<Pair> = HashSet::new();
        loop {
            tokio::time::sleep(TICK).await;
            let sessions = agent_sessions::active(&state.db).await;
            let found = clashes(&sessions);
            announced.retain(|pair| found.iter().any(|(known, ..)| known == pair));
            for (pair, one, other) in found {
                if announced.contains(&pair) {
                    continue;
                }
                let (title, message) = compose(one, other);
                if alert(&state, &title, &message, "essential").await {
                    announced.insert(pair);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(pid: u32, agent: &'static str, root: &str, edited: &[&str]) -> ActiveSession {
        ActiveSession {
            pid,
            agent,
            project: "Horta".to_string(),
            root: PathBuf::from(root),
            edited: edited.iter().map(PathBuf::from).collect(),
        }
    }

    #[test]
    fn the_same_file_is_a_conflict_and_the_same_folder_a_note() {
        let sessions = [
            session(1, "claude", "/p/horta", &["/p/horta/src/a.ts"]),
            session(
                2,
                "codex",
                "/p/horta",
                &["/p/horta/src/a.ts", "/p/horta/b.ts"],
            ),
            session(3, "agy", "/p/horta", &[]),
            session(4, "claude", "/p/horta-outra", &["/p/horta-outra/src/a.ts"]),
        ];
        let conflict = |pid| conflict_of(&sessions, pid);
        assert_eq!(
            conflict(1),
            Some(Conflict {
                agents: vec!["codex"],
                files: vec!["src/a.ts".to_string()]
            })
        );
        assert_eq!(
            conflict(3),
            Some(Conflict {
                agents: vec!["claude", "codex"],
                files: vec![]
            })
        );
        assert_eq!(conflict(4), None);
        let pairs: Vec<Pair> = clashes(&sessions).iter().map(|(pair, ..)| *pair).collect();
        assert_eq!(pairs, [(1, 2)]);
    }

    #[test]
    fn only_edits_of_the_current_turn_count() {
        let raw = "99 velho.ts\n100 ../src/a.ts\n101 /p/com \\\"aspas\\\".ts\nlixo\n102 \n";
        let edits = parse_edits(raw, "/p/horta/web", UNIX_EPOCH + Duration::from_secs(100));
        assert_eq!(
            edits.into_iter().collect::<Vec<_>>(),
            [
                PathBuf::from("/p/com \"aspas\".ts"),
                PathBuf::from("/p/horta/src/a.ts")
            ]
        );
    }

    #[test]
    fn the_alert_names_the_agents_and_never_the_file() {
        let one = session(1, "claude", "/p/horta", &["/p/horta/a.ts"]);
        let other = session(2, "codex", "/p/horta", &["/p/horta/a.ts"]);
        let (title, message) = compose(&one, &other);
        assert_eq!(title, "Dois agentes no mesmo arquivo em Horta");
        assert!(message.starts_with("Claude Code e Codex mudaram"));
        assert!(!message.contains("a.ts"));
        assert!(compose(&one, &one)
            .1
            .starts_with("Duas sessões do Claude Code"));
    }
}
