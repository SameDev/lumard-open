use lumard_language::trf;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;

use crate::github::{parse_repo, GithubClient};
use crate::proactive::alert;
use crate::server::SharedState;
use crate::util::now;

const POLL: Duration = Duration::from_secs(10 * 60);
const SETTINGS_KEY: &str = "github.watch";
const MAX_TITLE_CHARS: usize = 80;

#[derive(Debug, Clone, PartialEq)]
struct Target {
    label: String,
    owner: String,
    repo: String,
    branch: Option<String>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
struct Seen {
    prs: Vec<u64>,
    ci_failed_sha: Option<String>,
}

/// Every GitHub repo the projects point at: each registered repo with a URL,
/// or the project's own URL when it has no repos registered.
fn targets(state: &SharedState) -> Vec<Target> {
    let Ok(conn) = state.db.lock() else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let Ok(mut projects) =
        conn.prepare("SELECT id, name, repository_url, default_branch FROM projects")
    else {
        return found;
    };
    let rows: Vec<(String, String, Option<String>, Option<String>)> = projects
        .query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default();
    for (id, name, url, branch) in rows {
        let repos: Vec<(String, Option<String>, Option<String>)> = conn
            .prepare("SELECT name, repository_url, default_branch FROM project_repos WHERE project_id = ?1")
            .and_then(|mut stmt| stmt.query_map(params![id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))).map(|rows| rows.flatten().collect()))
            .unwrap_or_default();
        if repos.is_empty() {
            if let Some((owner, repo)) = url.as_deref().and_then(parse_repo) {
                found.push(Target {
                    label: name,
                    owner,
                    repo,
                    branch,
                });
            }
            continue;
        }
        for (repo_name, repo_url, repo_branch) in repos {
            if let Some((owner, repo)) = repo_url.as_deref().and_then(parse_repo) {
                found.push(Target {
                    label: format!("{name}/{repo_name}"),
                    owner,
                    repo,
                    branch: repo_branch,
                });
            }
        }
    }
    found
}

fn clean_title(title: &str) -> String {
    let flat: String = title.chars().filter(|c| !c.is_control()).collect();
    let flat = flat.trim();
    if flat.chars().count() > MAX_TITLE_CHARS {
        format!(
            "{}…",
            flat.chars().take(MAX_TITLE_CHARS - 1).collect::<String>()
        )
    } else {
        flat.to_string()
    }
}

/// Open, non-draft PRs not announced before, as `(number, title)`.
fn new_pull_requests(seen: &[u64], prs: &[Value]) -> Vec<(u64, String)> {
    let seen: HashSet<u64> = seen.iter().copied().collect();
    prs.iter()
        .filter(|pr| !pr.get("draft").and_then(Value::as_bool).unwrap_or(false))
        .filter_map(|pr| {
            let number = pr.get("number")?.as_u64()?;
            (!seen.contains(&number)).then(|| {
                (
                    number,
                    clean_title(pr.get("title").and_then(Value::as_str).unwrap_or("")),
                )
            })
        })
        .collect()
}

/// A failed commit status or a failed check run (what GitHub Actions reports).
fn ci_failed(status: &Value, runs: &Value) -> bool {
    let legacy = matches!(
        status.get("state").and_then(Value::as_str),
        Some("failure" | "error")
    );
    let checks = runs
        .get("check_runs")
        .and_then(Value::as_array)
        .is_some_and(|items| {
            items.iter().any(|run| {
                matches!(
                    run.get("conclusion").and_then(Value::as_str),
                    Some("failure" | "timed_out")
                )
            })
        });
    legacy || checks
}

fn load(state: &SharedState) -> HashMap<String, Seen> {
    state
        .db
        .lock()
        .ok()
        .and_then(|conn| {
            conn.query_row(
                "SELECT value_json FROM settings WHERE key = ?1",
                params![SETTINGS_KEY],
                |row| row.get::<_, String>(0),
            )
            .ok()
        })
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save(state: &SharedState, seen: &HashMap<String, Seen>) {
    if let (Ok(conn), Ok(raw)) = (state.db.lock(), serde_json::to_string(seen)) {
        let _ = conn.execute(
            "INSERT INTO settings (key, value_json, sensitivity, updated_at) VALUES (?1, ?2, 'normal', ?3) ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json, updated_at=excluded.updated_at",
            params![SETTINGS_KEY, raw, now()],
        );
    }
}

async fn check(
    state: &SharedState,
    github: &GithubClient,
    target: &Target,
    seen: &mut Seen,
    first_run: bool,
) {
    if let Ok(prs) = github.list_pull_requests(&target.owner, &target.repo).await {
        let fresh = new_pull_requests(&seen.prs, &prs);
        if !first_run {
            for (number, title) in &fresh {
                alert(
                    state,
                    "Pull request",
                    &trf!(
                        "Novo PR {number} em {}: {title}.",
                        "New PR {number} in {}: {title}.",
                        target.label
                    ),
                    "digest",
                )
                .await;
            }
        }
        seen.prs.extend(fresh.into_iter().map(|(number, _)| number));
        let open: HashSet<u64> = prs
            .iter()
            .filter_map(|pr| pr.get("number")?.as_u64())
            .collect();
        seen.prs.retain(|number| open.contains(number));
    }
    let reference = target.branch.as_deref().unwrap_or("HEAD");
    let (status, runs) = tokio::join!(
        github.combined_status(&target.owner, &target.repo, reference),
        github.check_runs(&target.owner, &target.repo, reference)
    );
    let (status, runs) = (status.unwrap_or(Value::Null), runs.unwrap_or(Value::Null));
    let sha = status
        .get("sha")
        .and_then(Value::as_str)
        .map(str::to_string);
    if ci_failed(&status, &runs) && sha.is_some() && sha != seen.ci_failed_sha {
        if !first_run {
            alert(
                state,
                "CI",
                &trf!(
                    "O CI de {} falhou no branch {reference}.",
                    "The CI of {} failed on branch {reference}.",
                    target.label
                ),
                "digest",
            )
            .await;
        }
        seen.ci_failed_sha = sha;
    }
}

/// Watches the GitHub repos behind each project for new pull requests and
/// failed CI, announcing each once. The first look at a repo only records
/// what is already there, so turning this on doesn't read out old PRs.
pub fn start(state: SharedState, github: Arc<GithubClient>) {
    if !state.config.proactive_enabled {
        return;
    }
    tokio::spawn(async move {
        loop {
            let mut book = load(&state);
            for target in targets(&state) {
                let first_run = !book.contains_key(&target.label);
                let mut seen = book.remove(&target.label).unwrap_or_default();
                check(&state, &github, &target, &mut seen, first_run).await;
                book.insert(target.label.clone(), seen);
            }
            save(&state, &book);
            tokio::time::sleep(POLL).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn announces_only_new_non_draft_prs_with_clean_titles() {
        let prs = vec![
            json!({ "number": 1, "title": "velho" }),
            json!({ "number": 2, "title": "novo\nPR com\u{7} controle" }),
            json!({ "number": 3, "title": "rascunho", "draft": true }),
        ];
        assert_eq!(
            new_pull_requests(&[1], &prs),
            vec![(2, "novoPR com controle".to_string())]
        );
        assert!(new_pull_requests(&[1, 2], &prs).is_empty());
        let long = vec![json!({ "number": 9, "title": "x".repeat(200) })];
        assert_eq!(
            new_pull_requests(&[], &long)[0].1.chars().count(),
            MAX_TITLE_CHARS
        );
    }

    #[test]
    fn ci_fails_on_legacy_status_or_check_runs_but_not_on_pending() {
        let ok = json!({ "state": "success" });
        assert!(!ci_failed(
            &ok,
            &json!({ "check_runs": [{ "conclusion": "success" }, { "conclusion": null }] })
        ));
        assert!(!ci_failed(&json!({ "state": "pending" }), &Value::Null));
        assert!(ci_failed(&json!({ "state": "failure" }), &Value::Null));
        assert!(ci_failed(
            &ok,
            &json!({ "check_runs": [{ "conclusion": "success" }, { "conclusion": "failure" }] })
        ));
        assert!(ci_failed(
            &ok,
            &json!({ "check_runs": [{ "conclusion": "timed_out" }] })
        ));
    }
}
