use async_trait::async_trait;
use lumard_language::{tr, trf};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;

use std::sync::Arc;

use crate::github::{parse_pull_url, parse_repo, GithubClient};
use crate::security::redaction::redact_sensitive_text;
use crate::tool_sdk::{LumardTool, RiskLevel, ToolContext, ToolOutcome, ToolRegistry};

use super::{get_project, ToolServices};

pub fn register_github_tools(
    registry: &mut ToolRegistry,
    services: Arc<ToolServices>,
    client: Arc<GithubClient>,
) {
    registry.register(Arc::new(GithubListPullRequestsTool {
        services: services.clone(),
        client: client.clone(),
    }));
    registry.register(Arc::new(GithubInspectPullRequestTool {
        client: client.clone(),
    }));
    registry.register(Arc::new(GithubListIssuesTool {
        services: services.clone(),
        client: client.clone(),
    }));
    registry.register(Arc::new(GithubCiStatusTool { services, client }));
}

pub struct GithubInspectPullRequestTool {
    pub client: Arc<GithubClient>,
}

fn limited(text: &str, chars: usize) -> String {
    redact_sensitive_text(&text.chars().take(chars).collect::<String>())
}

fn run_id_from_url(raw: &str) -> Option<u64> {
    let url = url::Url::parse(raw).ok()?;
    if url.scheme() != "https" || url.host_str() != Some("github.com") {
        return None;
    }
    let parts: Vec<_> = url.path_segments()?.collect();
    parts
        .windows(2)
        .find(|pair| pair[0] == "runs")?
        .get(1)?
        .parse()
        .ok()
}

fn failure_excerpt(log: &str) -> String {
    let lines: Vec<_> = log
        .lines()
        .filter(|line| {
            let lower = line.to_ascii_lowercase();
            lower.contains("[error]")
                || lower.contains("##[error]")
                || lower.contains("build failure")
                || lower.contains("test failures")
                || lower.contains("compilation failure")
        })
        .take(18)
        .collect();
    limited(&lines.join("\n"), 6_000)
}

#[async_trait]
impl LumardTool for GithubInspectPullRequestTool {
    fn name(&self) -> &'static str {
        "github.inspect_pull_request"
    }
    fn description(&self) -> &'static str {
        tr("Lê um PR pela URL HTTPS do GitHub, inclusive repositórios privados acessíveis pela autenticação local do gh. Traz descrição, arquivos, checks e linhas de erro dos jobs com falha. Use para diagnosticar por que um PR falhou; um 404 no navegador isolado não prova que o PR não existe.", "Reads a PR by its GitHub HTTPS URL, including private repositories reachable with the local gh authentication. Brings description, files, checks and error lines of the failed jobs. Use it to diagnose why a PR failed; a 404 in the isolated browser does not prove the PR does not exist.")
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }
    fn timeout_ms(&self) -> u64 {
        90_000
    }
    fn parameters(&self) -> Value {
        json!({"type":"object","properties":{"url":{"type":"string","description":tr("URL HTTPS do pull request em github.com/owner/repo/pull/numero", "HTTPS URL of the pull request at github.com/owner/repo/pull/number")}},"required":["url"],"additionalProperties":false})
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let Some(raw_url) = input.get("url").and_then(Value::as_str) else {
            return ToolOutcome::err(
                "INVALID_TOOL_INPUT",
                tr("url é obrigatória.", "url is required."),
                "URL ausente.",
            );
        };
        let Some((owner, repo, number)) = parse_pull_url(raw_url) else {
            return ToolOutcome::err(
                "INVALID_TOOL_INPUT",
                tr(
                    "Use uma URL HTTPS de PR no GitHub.",
                    "Use an HTTPS URL of a GitHub PR.",
                ),
                tr("URL de PR inválida.", "Invalid PR URL."),
            );
        };
        let pr = match self.client.pull_request(&owner, &repo, number).await {
            Ok(pr) => pr,
            Err(_) => return ToolOutcome::err(
                "GITHUB_ACCESS_FAILED",
                tr("Não consegui ler o PR com o token configurado nem com o login local do gh. Verifique a autenticação do GitHub; um 404 isolado não confirma que o repositório foi removido.", "Could not read the PR with the configured token nor with the local gh login. Check the GitHub authentication; a 404 alone does not confirm the repository was removed."),
                tr("Acesso autenticado ao PR indisponível.", "Authenticated access to the PR unavailable."),
            ),
        };
        let sha = pr
            .pointer("/head/sha")
            .and_then(Value::as_str)
            .unwrap_or("");
        let (files_result, checks_result) =
            tokio::join!(self.client.pull_files(&owner, &repo, number), async {
                if sha.is_empty() {
                    Err("MISSING_HEAD_SHA".into())
                } else {
                    self.client.check_runs(&owner, &repo, sha).await
                }
            });
        let mut patch_budget = 24_000usize;
        let files: Vec<Value> = files_result
            .as_ref()
            .ok()
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .take(60)
                    .map(|file| {
                        let patch = file.get("patch").and_then(Value::as_str).unwrap_or("");
                        let length = patch_budget.min(2_500);
                        let excerpt = limited(patch, length);
                        patch_budget = patch_budget.saturating_sub(excerpt.chars().count());
                        json!({
                            "filename": file.get("filename"),
                            "status": file.get("status"),
                            "additions": file.get("additions"),
                            "deletions": file.get("deletions"),
                            "patchExcerpt": excerpt,
                            "patchTruncated": patch.chars().count() > length,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let checks: Vec<Value> = checks_result.as_ref().ok()
            .and_then(|value| value.get("check_runs"))
            .and_then(Value::as_array)
            .map(|items| items.iter().take(50).map(|check| json!({
                "name": check.get("name"),
                "status": check.get("status"),
                "conclusion": check.get("conclusion"),
                "detailsUrl": check.get("details_url"),
                "summary": limited(check.pointer("/output/summary").and_then(Value::as_str).unwrap_or(""), 1_500),
            })).collect())
            .unwrap_or_default();
        let mut seen_runs = HashSet::new();
        let mut failed_run_logs = Vec::new();
        if let Some(items) = checks_result
            .as_ref()
            .ok()
            .and_then(|value| value.get("check_runs"))
            .and_then(Value::as_array)
        {
            for check in items {
                if check.get("conclusion").and_then(Value::as_str) != Some("failure") {
                    continue;
                }
                let Some(url) = check.get("details_url").and_then(Value::as_str) else {
                    continue;
                };
                let Some(run_id) = run_id_from_url(url) else {
                    continue;
                };
                if !seen_runs.insert(run_id) {
                    continue;
                }
                if let Ok(log) = self.client.failed_run_log(&owner, &repo, run_id).await {
                    let excerpt = failure_excerpt(&log);
                    if !excerpt.is_empty() {
                        failed_run_logs
                            .push(json!({"runId":run_id,"detailsUrl":url,"errorLines":excerpt}));
                    }
                }
                if seen_runs.len() >= 2 {
                    break;
                }
            }
        }
        let title = pr
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or(tr("PR sem título", "Untitled PR"));
        let check_count = checks.len();
        let log_count = failed_run_logs.len();
        ToolOutcome::ok(
            json!({
                "url": format!("https://github.com/{owner}/{repo}/pull/{number}"),
                "number": number,
                "title": limited(title, 300),
                "state": pr.get("state"),
                "mergeableState": pr.get("mergeable_state"),
                "body": limited(pr.get("body").and_then(Value::as_str).unwrap_or(""), 8_000),
                "headSha": sha,
                "files": files,
                "filesIncomplete": files_result.is_err() || files_result.as_ref().ok().and_then(Value::as_array).is_some_and(|items| items.len() >= 100),
                "checks": checks,
                "checksIncomplete": checks_result.is_err(),
                "failedRunLogs": failed_run_logs,
            }),
            trf!("PR #{number}: {title}; {check_count} check(s), {log_count} com erro documentado", "PR #{number}: {title}; {check_count} check(s), {log_count} with a documented error"
            ),
        )
    }
}

#[derive(Deserialize)]
struct ProjectInput {
    #[serde(rename = "projectId")]
    project_id: String,
}

/// Shared by all three tools below: resolves `projectId` to the
/// `(owner, repo)` its `repository_url` names, or a user-facing error if
/// the project doesn't exist, has no repository registered, or that
/// repository isn't a GitHub URL this client recognizes.
fn resolve_repo(
    services: &ToolServices,
    project_id: &str,
) -> Result<(String, String, String), ToolOutcome> {
    let Some(project) = get_project(services, project_id) else {
        return Err(ToolOutcome::err(
            "PROJECT_NOT_FOUND",
            tr("Projeto não encontrado.", "Project not found."),
            tr("Projeto não encontrado.", "Project not found."),
        ));
    };
    let Some(repository_url) = project.repository_url.filter(|url| !url.trim().is_empty()) else {
        return Err(ToolOutcome::err(
            "PROJECT_HAS_NO_REPOSITORY",
            tr(
                "Este projeto não tem um repositório do GitHub cadastrado.",
                "This project has no registered GitHub repository.",
            ),
            tr("Sem repositório cadastrado.", "No registered repository."),
        ));
    };
    let Some((owner, repo)) = parse_repo(&repository_url) else {
        return Err(ToolOutcome::err(
            "INVALID_REPOSITORY_URL",
            tr(
                "O repositório cadastrado não é uma URL do GitHub reconhecida.",
                "The registered repository is not a recognized GitHub URL.",
            ),
            tr("URL de repositório inválida.", "Invalid repository URL."),
        ));
    };
    Ok((project.name, owner, repo))
}

fn parse_project_input(input: Value) -> Result<ProjectInput, ToolOutcome> {
    serde_json::from_value(input).map_err(|_| {
        ToolOutcome::err(
            "INVALID_TOOL_INPUT",
            tr("projectId é obrigatório.", "projectId is required."),
            tr("Entrada inválida.", "Invalid input."),
        )
    })
}

fn project_parameters() -> Value {
    json!({ "type": "object", "properties": { "projectId": { "type": "string" } }, "required": ["projectId"], "additionalProperties": false })
}

pub struct GithubListPullRequestsTool {
    pub services: Arc<ToolServices>,
    pub client: Arc<GithubClient>,
}

#[async_trait]
impl LumardTool for GithubListPullRequestsTool {
    fn name(&self) -> &'static str {
        "github.list_pull_requests"
    }
    fn description(&self) -> &'static str {
        tr(
            "Lista pull requests abertos do repositório do GitHub vinculado ao projeto.",
            "Lists open pull requests of the GitHub repository linked to the project.",
        )
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }
    fn timeout_ms(&self) -> u64 {
        10_000
    }
    fn parameters(&self) -> Value {
        project_parameters()
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let input = match parse_project_input(input) {
            Ok(input) => input,
            Err(outcome) => return outcome,
        };
        let (project_name, owner, repo) = match resolve_repo(&self.services, &input.project_id) {
            Ok(value) => value,
            Err(outcome) => return outcome,
        };
        match self.client.list_pull_requests(&owner, &repo).await {
            Ok(items) => {
                let pulls: Vec<Value> = items
                    .into_iter()
                    .map(|pr| {
                        json!({
                            "number": pr.get("number"),
                            "title": pr.get("title"),
                            "author": pr.get("user").and_then(|user| user.get("login")),
                            "draft": pr.get("draft"),
                            "url": pr.get("html_url"),
                            "updatedAt": pr.get("updated_at"),
                        })
                    })
                    .collect();
                let summary = trf!(
                    "{}: {} PR(s) aberto(s)",
                    "{}: {} open PR(s)",
                    project_name,
                    pulls.len()
                );
                ToolOutcome::ok(json!({ "pullRequests": pulls }), summary)
            }
            Err(_) => ToolOutcome::err(
                "GITHUB_REQUEST_FAILED",
                tr(
                    "Não foi possível consultar os pull requests no GitHub.",
                    "Could not query the pull requests on GitHub.",
                ),
                tr("Falha ao consultar o GitHub.", "Failed to query GitHub."),
            ),
        }
    }
}

pub struct GithubListIssuesTool {
    pub services: Arc<ToolServices>,
    pub client: Arc<GithubClient>,
}

#[async_trait]
impl LumardTool for GithubListIssuesTool {
    fn name(&self) -> &'static str {
        "github.list_issues"
    }
    fn description(&self) -> &'static str {
        tr("Lista issues abertas do repositório do GitHub vinculado ao projeto (sem incluir pull requests).", "Lists open issues of the GitHub repository linked to the project (without pull requests).")
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }
    fn timeout_ms(&self) -> u64 {
        10_000
    }
    fn parameters(&self) -> Value {
        project_parameters()
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let input = match parse_project_input(input) {
            Ok(input) => input,
            Err(outcome) => return outcome,
        };
        let (project_name, owner, repo) = match resolve_repo(&self.services, &input.project_id) {
            Ok(value) => value,
            Err(outcome) => return outcome,
        };
        match self.client.list_issues(&owner, &repo).await {
            Ok(items) => {
                let issues: Vec<Value> = items
                    .into_iter()
                    .map(|issue| {
                        json!({
                            "number": issue.get("number"),
                            "title": issue.get("title"),
                            "author": issue.get("user").and_then(|user| user.get("login")),
                            "labels": issue.get("labels").and_then(Value::as_array).map(|labels| labels.iter().filter_map(|label| label.get("name").and_then(Value::as_str)).collect::<Vec<_>>()).unwrap_or_default(),
                            "url": issue.get("html_url"),
                            "updatedAt": issue.get("updated_at"),
                        })
                    })
                    .collect();
                let summary = format!("{}: {} issue(s) aberta(s)", project_name, issues.len());
                ToolOutcome::ok(json!({ "issues": issues }), summary)
            }
            Err(_) => ToolOutcome::err(
                "GITHUB_REQUEST_FAILED",
                tr(
                    "Não foi possível consultar as issues no GitHub.",
                    "Could not query the issues on GitHub.",
                ),
                tr("Falha ao consultar o GitHub.", "Failed to query GitHub."),
            ),
        }
    }
}

pub struct GithubCiStatusTool {
    pub services: Arc<ToolServices>,
    pub client: Arc<GithubClient>,
}

#[derive(Deserialize)]
struct CiStatusInput {
    #[serde(rename = "projectId")]
    project_id: String,
    #[serde(rename = "ref")]
    reference: Option<String>,
}

#[async_trait]
impl LumardTool for GithubCiStatusTool {
    fn name(&self) -> &'static str {
        "github.get_ci_status"
    }
    fn description(&self) -> &'static str {
        tr("Consulta o status combinado de CI (checks/status) de um commit, branch ou tag do repositório do GitHub vinculado ao projeto. Sem `ref`, usa o branch padrão do projeto ou \"HEAD\".", "Checks the combined CI status (checks/status) of a commit, branch or tag of the GitHub repository linked to the project. Without `ref`, uses the project's default branch or \"HEAD\".")
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }
    fn timeout_ms(&self) -> u64 {
        10_000
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "projectId": { "type": "string" }, "ref": { "type": "string", "description": tr("Commit SHA, branch ou tag; padrão: branch padrão do projeto.", "Commit SHA, branch or tag; default: the project's default branch.") } }, "required": ["projectId"], "additionalProperties": false })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let Ok(input) = serde_json::from_value::<CiStatusInput>(input) else {
            return ToolOutcome::err(
                "INVALID_TOOL_INPUT",
                tr("projectId é obrigatório.", "projectId is required."),
                tr("Entrada inválida.", "Invalid input."),
            );
        };
        let Some(project) = get_project(&self.services, &input.project_id) else {
            return ToolOutcome::err(
                "PROJECT_NOT_FOUND",
                tr("Projeto não encontrado.", "Project not found."),
                tr("Projeto não encontrado.", "Project not found."),
            );
        };
        let Some(repository_url) = project
            .repository_url
            .clone()
            .filter(|url| !url.trim().is_empty())
        else {
            return ToolOutcome::err(
                "PROJECT_HAS_NO_REPOSITORY",
                tr(
                    "Este projeto não tem um repositório do GitHub cadastrado.",
                    "This project has no registered GitHub repository.",
                ),
                tr("Sem repositório cadastrado.", "No registered repository."),
            );
        };
        let Some((owner, repo)) = parse_repo(&repository_url) else {
            return ToolOutcome::err(
                "INVALID_REPOSITORY_URL",
                tr(
                    "O repositório cadastrado não é uma URL do GitHub reconhecida.",
                    "The registered repository is not a recognized GitHub URL.",
                ),
                tr("URL de repositório inválida.", "Invalid repository URL."),
            );
        };
        let reference = input
            .reference
            .filter(|value| !value.trim().is_empty())
            .or_else(|| project.default_branch.clone())
            .unwrap_or_else(|| "HEAD".to_string());

        match self.client.combined_status(&owner, &repo, &reference).await {
            Ok(status) => {
                let state = status
                    .get("state")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                let summary = trf!(
                    "{}: CI {} em {}",
                    "{}: CI {} on {}",
                    project.name,
                    state,
                    reference
                );
                ToolOutcome::ok(
                    json!({ "state": state, "ref": reference, "statuses": status.get("statuses"), "totalCount": status.get("total_count") }),
                    summary,
                )
            }
            Err(_) => ToolOutcome::err(
                "GITHUB_REQUEST_FAILED",
                tr(
                    "Não foi possível consultar o status de CI no GitHub.",
                    "Could not query the CI status on GitHub.",
                ),
                tr("Falha ao consultar o GitHub.", "Failed to query GitHub."),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;
    use std::sync::Mutex;

    #[test]
    fn extracts_the_checkstyle_failure_without_runner_noise() {
        let log = "Runner startup\n[WARNING] Maven repository returned 401\n[ERROR] CommandEmbeds.java:18: Trailing whitespace is not allowed\n[ERROR] BUILD FAILURE\nPost job cleanup";
        let excerpt = failure_excerpt(log);
        assert!(excerpt.contains("CommandEmbeds.java:18"));
        assert!(excerpt.contains("BUILD FAILURE"));
        assert!(!excerpt.contains("Runner startup"));
        assert!(!excerpt.contains("repository returned 401"));
    }

    #[test]
    fn extracts_run_id_only_from_github_urls() {
        assert_eq!(
            run_id_from_url("https://github.com/example/lumard/actions/runs/39601740892/job/1"),
            Some(39601740892)
        );
        assert_eq!(
            run_id_from_url("https://evil.test/actions/runs/39601740892"),
            None
        );
    }

    fn services() -> Arc<ToolServices> {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("lumard.db");
        std::mem::forget(dir);
        let conn = crate::db::open(&db_path).expect("open db");
        Arc::new(ToolServices {
            db: Arc::new(Mutex::new(conn)),
            data_dir: std::path::PathBuf::new(),
        })
    }

    fn insert_project(services: &ToolServices, id: &str, repository_url: Option<&str>) {
        let timestamp = crate::util::now();
        services
            .db
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO projects (id, slug, name, path, repository_url, created_at, updated_at) VALUES (?1, ?1, 'Projeto', '/tmp', ?2, ?3, ?3)",
                params![id, repository_url, timestamp],
            )
            .expect("insert project");
    }

    #[test]
    fn resolve_repo_rejects_an_unknown_project() {
        let services = services();
        let outcome = resolve_repo(&services, "missing");
        let Err(ToolOutcome::Err { code, .. }) = outcome else {
            panic!("expected an error outcome");
        };
        assert_eq!(code, "PROJECT_NOT_FOUND");
    }

    #[test]
    fn resolve_repo_rejects_a_project_with_no_repository() {
        let services = services();
        insert_project(&services, "p1", None);
        let outcome = resolve_repo(&services, "p1");
        let Err(ToolOutcome::Err { code, .. }) = outcome else {
            panic!("expected an error outcome");
        };
        assert_eq!(code, "PROJECT_HAS_NO_REPOSITORY");
    }

    #[test]
    fn resolve_repo_rejects_a_non_github_repository_url() {
        let services = services();
        insert_project(&services, "p1", Some("https://gitlab.com/example/lumard"));
        let outcome = resolve_repo(&services, "p1");
        let Err(ToolOutcome::Err { code, .. }) = outcome else {
            panic!("expected an error outcome");
        };
        assert_eq!(code, "INVALID_REPOSITORY_URL");
    }

    #[test]
    fn resolve_repo_returns_the_owner_and_repo_for_a_valid_github_url() {
        let services = services();
        insert_project(&services, "p1", Some("https://github.com/example/lumard"));
        let (project_name, owner, repo) =
            resolve_repo(&services, "p1").unwrap_or_else(|_| panic!("expected a resolved repo"));
        assert_eq!(project_name, "Projeto");
        assert_eq!(owner, "example");
        assert_eq!(repo, "lumard");
    }
}
