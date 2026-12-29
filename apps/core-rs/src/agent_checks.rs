use lumard_language::{tr, trf};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;

use crate::local::terminal::agent_env;
use crate::security::redaction::redact_sensitive_text;

const TIMEOUT: Duration = Duration::from_secs(300);
const OUTPUT_TAIL_CHARS: usize = 8_000;
const SUBDIRS: [&str; 2] = ["apps", "packages"];
const SCRIPTS: [&str; 4] = ["lint", "typecheck", "test", "build"];

/// A verification command the project itself defines. Only these can be run
/// from a run's review, never free text.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub id: String,
    pub label: String,
    #[serde(skip)]
    pub dir: PathBuf,
    #[serde(skip)]
    pub program: String,
    #[serde(skip)]
    pub args: Vec<String>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CheckResult {
    pub id: String,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub duration_ms: u64,
    pub output: String,
}

fn package_runner(dir: &Path) -> &'static str {
    if dir.join("pnpm-lock.yaml").exists() {
        "pnpm"
    } else if dir.join("yarn.lock").exists() {
        "yarn"
    } else {
        "npm"
    }
}

fn push(checks: &mut Vec<Check>, root: &Path, dir: &Path, program: &str, args: &[&str]) {
    let place = dir
        .strip_prefix(root)
        .ok()
        .filter(|relative| !relative.as_os_str().is_empty())
        .map(|relative| format!(" ({})", relative.display()))
        .unwrap_or_default();
    let command = format!("{program} {}", args.join(" "));
    checks.push(Check {
        id: format!("{}::{command}", dir.display()),
        label: format!("{command}{place}"),
        dir: dir.to_path_buf(),
        program: program.to_string(),
        args: args.iter().map(|arg| arg.to_string()).collect(),
    });
}

fn detect_in(root: &Path, dir: &Path, checks: &mut Vec<Check>) {
    if let Some(scripts) = std::fs::read(dir.join("package.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|manifest| manifest.get("scripts").cloned())
    {
        let runner = package_runner(root);
        for script in SCRIPTS {
            if scripts.get(script).is_some() {
                push(checks, root, dir, runner, &["run", script]);
            }
        }
    }
    if dir.join("Cargo.toml").exists() {
        push(checks, root, dir, "cargo", &["test"]);
        push(checks, root, dir, "cargo", &["clippy", "--all-targets"]);
        push(checks, root, dir, "cargo", &["fmt", "--check"]);
    }
    if dir.join("go.mod").exists() {
        push(checks, root, dir, "go", &["test", "./..."]);
        push(checks, root, dir, "go", &["vet", "./..."]);
    }
}

/// Checks the project declares, at its root and one level down in `apps/*` and
/// `packages/*`.
pub fn detect(root: &Path) -> Vec<Check> {
    let mut checks = Vec::new();
    detect_in(root, root, &mut checks);
    for group in SUBDIRS {
        let Ok(entries) = std::fs::read_dir(root.join(group)) else {
            continue;
        };
        let mut dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        dirs.sort();
        for dir in dirs {
            detect_in(root, &dir, &mut checks);
        }
    }
    checks
}

fn tail(text: &str) -> String {
    let skip = text.chars().count().saturating_sub(OUTPUT_TAIL_CHARS);
    redact_sensitive_text(&text.chars().skip(skip).collect::<String>())
}

pub async fn run(check: &Check) -> CheckResult {
    run_command(&check.id, &check.dir, &check.program, &check.args, TIMEOUT).await
}

async fn run_command(
    id: &str,
    dir: &Path,
    program: &str,
    args: &[String],
    timeout: Duration,
) -> CheckResult {
    let started = Instant::now();
    let mut command = tokio::process::Command::new(program);
    command
        .args(args)
        .current_dir(dir)
        .env_clear()
        .stdin(Stdio::null())
        .kill_on_drop(true);
    for (key, value) in agent_env() {
        command.env(key, value);
    }
    let finished = tokio::time::timeout(timeout, command.output()).await;
    let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    match finished {
        Err(_) => CheckResult {
            id: id.to_string(),
            exit_code: None,
            timed_out: true,
            duration_ms: elapsed,
            output: tr("tempo esgotado", "timed out").to_string(),
        },
        Ok(Err(error)) => CheckResult {
            id: id.to_string(),
            exit_code: None,
            timed_out: false,
            duration_ms: elapsed,
            output: trf!("não consegui executar: {error}", "could not run: {error}"),
        },
        Ok(Ok(output)) => {
            let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&output.stderr));
            CheckResult {
                id: id.to_string(),
                exit_code: output.status.code(),
                timed_out: false,
                duration_ms: elapsed,
                output: tail(&text),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_the_scripts_and_toolchains_a_project_declares() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("pnpm-lock.yaml"), "").unwrap();
        std::fs::write(
            root.join("package.json"),
            r#"{"scripts":{"lint":"x","dev":"y","test":"z"}}"#,
        )
        .unwrap();
        std::fs::create_dir_all(root.join("apps/core")).unwrap();
        std::fs::write(root.join("apps/core/Cargo.toml"), "[package]").unwrap();

        let labels: Vec<String> = detect(root).into_iter().map(|c| c.label).collect();
        assert_eq!(
            labels,
            vec![
                "pnpm run lint",
                "pnpm run test",
                "cargo test (apps/core)",
                "cargo clippy --all-targets (apps/core)",
                "cargo fmt --check (apps/core)",
            ]
        );
    }

    #[test]
    fn a_folder_with_nothing_declared_offers_nothing() {
        assert!(detect(tempfile::tempdir().unwrap().path()).is_empty());
    }

    #[tokio::test]
    async fn reports_the_exit_code_and_a_redacted_tail() {
        let dir = tempfile::tempdir().unwrap();
        let args = vec![
            "-c".to_string(),
            "echo ola; echo OPENAI_API_KEY=sk-abcdefghijklmnopqrstuvwxyz0123456789 >&2; exit 3"
                .to_string(),
        ];
        let result = run_command("x", dir.path(), "sh", &args, Duration::from_secs(5)).await;
        assert_eq!(result.exit_code, Some(3));
        assert!(result.output.contains("ola"));
        assert!(!result
            .output
            .contains("sk-abcdefghijklmnopqrstuvwxyz0123456789"));
    }

    #[tokio::test]
    async fn gives_up_on_a_check_that_never_ends() {
        let dir = tempfile::tempdir().unwrap();
        let args = vec!["5".to_string()];
        let result = run_command("x", dir.path(), "sleep", &args, Duration::from_millis(200)).await;
        assert!(result.timed_out);
        assert_eq!(result.exit_code, None);
    }
}
