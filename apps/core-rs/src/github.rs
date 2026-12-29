use std::time::Duration;

use reqwest::Client;
use serde_json::Value;
use tokio::process::Command;

use crate::config::Config;

/// Read-only GitHub REST client. `configured` gates tool registration in
/// main.rs the same way clickup already does — unset `GITHUB_TOKEN`
/// means the tools below are never registered, rather than falling back to
/// an unauthenticated 60-requests/hour client that would fail confusingly
/// once the user actually used it.
const VIEWER_PULLS: &str = "query{viewer{pullRequests(states:OPEN,first:30,orderBy:{field:UPDATED_AT,direction:DESC}){nodes{number title url isDraft headRefName headRefOid mergeable reviewDecision updatedAt repository{nameWithOwner} headRepository{nameWithOwner} commits(last:1){nodes{commit{statusCheckRollup{state contexts(first:50){nodes{... on CheckRun{name conclusion} ... on StatusContext{context state}}}}}}}}}}}";

#[derive(Clone)]
pub struct GithubClient {
    client: Client,
    token: String,
    pub configured: bool,
}

impl GithubClient {
    pub fn from_config(config: &Config) -> Self {
        GithubClient {
            client: Client::builder()
                .timeout(Duration::from_secs(15))
                .build()
                .unwrap_or_else(|_| Client::new()),
            token: config.github_token.clone(),
            configured: !config.github_token.trim().is_empty(),
        }
    }

    async fn get(&self, path: &str) -> Result<Value, String> {
        let response = self
            .client
            .get(format!("https://api.github.com{path}"))
            .header("accept", "application/vnd.github+json")
            .header("x-github-api-version", "2022-11-28")
            .header("user-agent", "lumard-core")
            .bearer_auth(&self.token)
            .send()
            .await;
        match response {
            Ok(response) if response.status().is_success() => response
                .json::<Value>()
                .await
                .map_err(|error| error.to_string()),
            other => {
                let error = match other {
                    Ok(response) => format!("GITHUB_HTTP_{}", response.status().as_u16()),
                    Err(error) => error.to_string(),
                };
                self.gh_json(path).await.map_err(|_| error)
            }
        }
    }

    /// Uses the machine's own gh login when the configured token has expired
    /// or lacks access to a private repository. No provider keys reach gh.
    async fn gh_json(&self, path: &str) -> Result<Value, String> {
        let output = gh_command(&["api", path], Duration::from_secs(20)).await?;
        if output.len() > 2_000_000 {
            return Err("GITHUB_RESPONSE_TOO_LARGE".into());
        }
        serde_json::from_slice(&output).map_err(|_| "GITHUB_INVALID_RESPONSE".into())
    }

    /// Every open pull request of the logged in user, with CI and review, in
    /// one read. Same order as `get`: the token first, then the gh login.
    pub async fn viewer_pull_requests(&self) -> Result<Vec<Value>, String> {
        let nodes = |value: Value| {
            value
                .pointer("/data/viewer/pullRequests/nodes")
                .and_then(Value::as_array)
                .cloned()
        };
        if self.configured {
            let response = self
                .client
                .post("https://api.github.com/graphql")
                .header("user-agent", "lumard-core")
                .bearer_auth(&self.token)
                .json(&serde_json::json!({ "query": VIEWER_PULLS }))
                .send()
                .await;
            if let Ok(response) = response {
                if let Some(found) = response.json::<Value>().await.ok().and_then(nodes) {
                    return Ok(found);
                }
            }
        }
        let query = format!("query={VIEWER_PULLS}");
        let output = gh_command(&["api", "graphql", "-f", &query], Duration::from_secs(20)).await?;
        serde_json::from_slice(&output)
            .ok()
            .and_then(nodes)
            .ok_or_else(|| "GITHUB_INVALID_RESPONSE".into())
    }

    pub async fn pull_request(
        &self,
        owner: &str,
        repo: &str,
        number: u64,
    ) -> Result<Value, String> {
        self.get(&format!("/repos/{owner}/{repo}/pulls/{number}"))
            .await
    }

    pub async fn pull_files(&self, owner: &str, repo: &str, number: u64) -> Result<Value, String> {
        self.get(&format!(
            "/repos/{owner}/{repo}/pulls/{number}/files?per_page=100"
        ))
        .await
    }

    pub async fn failed_run_log(
        &self,
        owner: &str,
        repo: &str,
        run_id: u64,
    ) -> Result<String, String> {
        let repository = format!("{owner}/{repo}");
        let run = run_id.to_string();
        let output = gh_command(
            &["run", "view", &run, "--repo", &repository, "--log-failed"],
            Duration::from_secs(30),
        )
        .await?;
        let tail = &output[output.len().saturating_sub(1_000_000)..];
        Ok(String::from_utf8_lossy(tail).into_owned())
    }

    pub async fn list_pull_requests(&self, owner: &str, repo: &str) -> Result<Vec<Value>, String> {
        let value = self
            .get(&format!(
                "/repos/{owner}/{repo}/pulls?state=open&per_page=20"
            ))
            .await?;
        Ok(value.as_array().cloned().unwrap_or_default())
    }

    /// GitHub's `/issues` endpoint also returns pull requests (a PR is a
    /// superset of an issue there) — filtered out so this tool's results
    /// are only genuine issues; use `list_pull_requests` for the other half.
    pub async fn list_issues(&self, owner: &str, repo: &str) -> Result<Vec<Value>, String> {
        let value = self
            .get(&format!(
                "/repos/{owner}/{repo}/issues?state=open&per_page=20"
            ))
            .await?;
        Ok(value
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|item| item.get("pull_request").is_none())
            .collect())
    }

    /// Actions and other check-based CI reports here, not in `combined_status`
    /// (which only covers legacy commit statuses).
    pub async fn check_runs(
        &self,
        owner: &str,
        repo: &str,
        reference: &str,
    ) -> Result<Value, String> {
        self.get(&format!(
            "/repos/{owner}/{repo}/commits/{reference}/check-runs?per_page=50"
        ))
        .await
    }

    pub async fn combined_status(
        &self,
        owner: &str,
        repo: &str,
        reference: &str,
    ) -> Result<Value, String> {
        self.get(&format!("/repos/{owner}/{repo}/commits/{reference}/status"))
            .await
    }
}

async fn gh_command(args: &[&str], timeout: Duration) -> Result<Vec<u8>, String> {
    let mut command = Command::new("gh");
    command
        .args(args)
        .env_clear()
        .env("HOME", std::env::var_os("HOME").unwrap_or_default())
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        command.env("XDG_CONFIG_HOME", xdg);
    }
    let output = tokio::time::timeout(timeout, command.output())
        .await
        .map_err(|_| "GH_TIMEOUT".to_string())?
        .map_err(|_| "GH_UNAVAILABLE".to_string())?;
    if !output.status.success() {
        return Err("GH_REQUEST_FAILED".into());
    }
    Ok(output.stdout)
}

/// A pasted PR URL is an identifier, never an arbitrary endpoint for the API client.
pub fn parse_pull_url(raw: &str) -> Option<(String, String, u64)> {
    let url = url::Url::parse(raw.trim()).ok()?;
    if url.scheme() != "https"
        || url.host_str() != Some("github.com")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let parts: Vec<_> = url
        .path_segments()?
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() != 4 || parts[2] != "pull" {
        return None;
    }
    if ![parts[0], parts[1]].iter().all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
    }) {
        return None;
    }
    let number = parts[3].parse::<u64>().ok().filter(|number| *number > 0)?;
    Some((parts[0].to_string(), parts[1].to_string(), number))
}

/// Accepts `https://github.com/owner/repo` (with or without a trailing
/// `.git`/slash), `git@github.com:owner/repo.git`, or a bare `owner/repo`.
pub fn parse_repo(repository_url: &str) -> Option<(String, String)> {
    let trimmed = repository_url.trim().trim_end_matches('/');
    let path = trimmed
        .strip_prefix("https://github.com/")
        .or_else(|| trimmed.strip_prefix("http://github.com/"))
        .or_else(|| trimmed.strip_prefix("git@github.com:"))
        .or_else(|| trimmed.strip_prefix("ssh://git@github.com/"))
        .unwrap_or(trimmed);
    let path = path.strip_suffix(".git").unwrap_or(path);
    let mut parts = path.splitn(2, '/');
    let owner = parts.next()?.trim();
    let repo = parts.next()?.trim();
    if owner.is_empty() || repo.is_empty() || repo.contains('/') {
        None
    } else {
        Some((owner.to_string(), repo.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_pull_url, parse_repo};

    #[test]
    fn accepts_only_github_pull_urls() {
        assert_eq!(
            parse_pull_url("https://github.com/example/lumard/pull/26"),
            Some(("example".into(), "lumard".into(), 26))
        );
        assert!(parse_pull_url("https://github.com.evil.test/example/lumard/pull/26").is_none());
        assert!(parse_pull_url("http://github.com/example/lumard/pull/26").is_none());
        assert!(parse_pull_url("https://github.com/example/lumard/issues/26").is_none());
        assert!(parse_pull_url("https://github.com/example/lumard/pull/0").is_none());
    }

    #[test]
    fn parses_an_https_url() {
        assert_eq!(
            parse_repo("https://github.com/example/lumard"),
            Some(("example".to_string(), "lumard".to_string()))
        );
    }

    #[test]
    fn parses_an_https_url_with_a_trailing_git_and_slash() {
        assert_eq!(
            parse_repo("https://github.com/example/lumard.git/"),
            Some(("example".to_string(), "lumard".to_string()))
        );
    }

    #[test]
    fn parses_an_ssh_url() {
        assert_eq!(
            parse_repo("git@github.com:example/lumard.git"),
            Some(("example".to_string(), "lumard".to_string()))
        );
    }

    #[test]
    fn parses_an_ssh_scheme_url() {
        assert_eq!(
            parse_repo("ssh://git@github.com/example/lumard.git"),
            Some(("example".to_string(), "lumard".to_string()))
        );
    }

    #[test]
    fn parses_a_bare_owner_slash_repo() {
        assert_eq!(
            parse_repo("example/lumard"),
            Some(("example".to_string(), "lumard".to_string()))
        );
    }

    #[test]
    fn rejects_a_non_github_https_url() {
        assert_eq!(parse_repo("https://gitlab.com/example/lumard"), None);
    }

    #[test]
    fn rejects_an_incomplete_path() {
        assert_eq!(parse_repo("https://github.com/example"), None);
    }

    #[test]
    fn rejects_an_empty_string() {
        assert_eq!(parse_repo(""), None);
    }
}
