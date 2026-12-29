use lumard_language::{tr, trf};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Value};
use tokio::io::AsyncReadExt;

use crate::local::project_path::{validate_allowed_path, validate_project_path};
use crate::security::redaction::redact_sensitive_text;
use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};
use crate::undo::UndoStore;

use super::local::local_gate;

type Db = Arc<Mutex<Connection>>;
type Enabled = Arc<dyn Fn() -> bool + Send + Sync>;

const READ_DEFAULT_LINES: usize = 400;
const READ_MAX_LINES: usize = 1_500;
const READ_MAX_FILE_BYTES: u64 = 2_000_000;
const EDIT_MAX_FILE_BYTES: u64 = 2_000_000;
const EDIT_MAX_TEXT_CHARS: usize = 60_000;
const SEARCH_MAX_MATCHES: usize = 80;
const OUTPUT_MAX_CHARS: usize = 12_000;
const RUN_DEFAULT_SECONDS: u64 = 180;
const RUN_MAX_SECONDS: u64 = 540;
const RUN_MAX_ARGS: usize = 12;
const RUN_MAX_ARG_CHARS: usize = 200;
fn project_param() -> &'static str {
    tr(
        "id, slug ou nome do projeto cadastrado",
        "id, slug or name of the registered project",
    )
}

pub struct CodeReadTool {
    pub db: Db,
    pub enabled: Enabled,
}

pub struct CodeSearchTool {
    pub db: Db,
    pub enabled: Enabled,
}

pub struct CodeEditTool {
    pub undo: UndoStore,
    pub db: Db,
    pub enabled: Enabled,
}

pub struct CodeRunTool {
    pub db: Db,
    pub enabled: Enabled,
}

fn failure(code: &'static str, message: impl Into<String>) -> ToolOutcome {
    let message = message.into();
    ToolOutcome::err(code, message.clone(), message)
}

fn text<'a>(input: &'a Value, key: &str) -> &'a str {
    input.get(key).and_then(Value::as_str).unwrap_or("")
}

fn project_root(db: &Db, project: &str) -> Result<PathBuf, ToolOutcome> {
    let path: Option<String> = db.lock().ok().and_then(|conn| {
        conn.query_row(
            "SELECT path FROM projects WHERE id=?1 OR slug=?1 OR name=?1 COLLATE NOCASE",
            [project],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten()
    });
    let Some(path) = path else {
        return Err(failure(
            "PROJECT_NOT_FOUND",
            tr(
                "Projeto não cadastrado. Peça o nome de um projeto existente.",
                "Project not registered. Ask for the name of an existing project.",
            ),
        ));
    };
    validate_project_path(&path)
        .map(PathBuf::from)
        .map_err(|_| {
            failure(
                "PROJECT_PATH_NOT_ALLOWED",
                tr(
                    "O caminho do projeto não é válido.",
                    "The project path is not valid.",
                ),
            )
        })
}

pub(crate) fn is_sensitive(relative: &Path) -> bool {
    relative.components().any(|component| {
        let Component::Normal(name) = component else {
            return false;
        };
        let name = name.to_string_lossy().to_lowercase();
        name == ".git"
            || name.starts_with(".env") && name != ".env.example"
            || name == ".npmrc"
            || name == ".netrc"
            || name == "remote.token"
            || name == "auth.token"
            || name.starts_with("id_")
            || name.ends_with(".pem")
            || name.ends_with(".key")
            || name.ends_with(".token")
            || name.starts_with("credentials")
    })
}

/// A path relative to the project, resolved (symlinks, `..`) and kept
/// inside the project root; never a secret-looking file.
fn resolve_in_project(root: &Path, relative: &str) -> Result<PathBuf, ToolOutcome> {
    let relative = relative.trim();
    if relative.is_empty() || relative.len() > 1_000 || relative.contains('\0') {
        return Err(failure(
            "CODE_PATH_INVALID",
            tr(
                "Informe um caminho relativo ao projeto.",
                "Give a path relative to the project.",
            ),
        ));
    }
    let relative_path = Path::new(relative);
    if relative_path.is_absolute() {
        return Err(failure(
            "CODE_PATH_INVALID",
            tr(
                "Use caminho relativo ao projeto.",
                "Use a path relative to the project.",
            ),
        ));
    }
    if is_sensitive(relative_path) {
        return Err(failure(
            "CODE_PATH_SENSITIVE",
            tr(
                "Esse arquivo guarda segredos ou metadados do Git e fica fora do alcance.",
                "That file holds secrets or Git metadata and is out of reach.",
            ),
        ));
    }
    let resolved = validate_allowed_path(&root.join(relative_path), &[root.to_path_buf()])
        .map_err(|_| {
            failure(
                "CODE_PATH_OUTSIDE_PROJECT",
                tr(
                    "O caminho sai da pasta do projeto.",
                    "The path leaves the project folder.",
                ),
            )
        })?;
    let inside = resolved.strip_prefix(root).unwrap_or(&resolved);
    if is_sensitive(inside) {
        return Err(failure(
            "CODE_PATH_SENSITIVE",
            tr(
                "Esse arquivo guarda segredos ou metadados do Git e fica fora do alcance.",
                "That file holds secrets or Git metadata and is out of reach.",
            ),
        ));
    }
    Ok(resolved)
}

fn clip(value: &str, max: usize) -> (String, bool) {
    let redacted = redact_sensitive_text(value);
    if redacted.chars().count() <= max {
        (redacted, false)
    } else {
        (redacted.chars().take(max).collect(), true)
    }
}

async fn run_capture(
    program: &str,
    args: &[String],
    cwd: &Path,
    seconds: u64,
) -> Result<(Option<i32>, String, bool), String> {
    let mut command = tokio::process::Command::new(program);
    command
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .env("HOME", std::env::var("HOME").unwrap_or_default())
        .env("LANG", "C.UTF-8")
        .env("NO_COLOR", "1")
        .env("CI", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    let mut stdout = child.stdout.take().ok_or(tr("sem stdout", "no stdout"))?;
    let mut stderr = child.stderr.take().ok_or(tr("sem stderr", "no stderr"))?;
    let read_out = tokio::spawn(async move {
        let mut buffer = Vec::new();
        let _ = (&mut stdout).take(2_000_000).read_to_end(&mut buffer).await;
        buffer
    });
    let read_err = tokio::spawn(async move {
        let mut buffer = Vec::new();
        let _ = (&mut stderr).take(2_000_000).read_to_end(&mut buffer).await;
        buffer
    });
    let waited = tokio::time::timeout(Duration::from_secs(seconds), child.wait()).await;
    let (status, timed_out) = match waited {
        Ok(Ok(status)) => (status.code(), false),
        Ok(Err(error)) => return Err(error.to_string()),
        Err(_) => {
            let _ = child.kill().await;
            (None, true)
        }
    };
    let out = read_out.await.unwrap_or_default();
    let err = read_err.await.unwrap_or_default();
    let mut combined = String::from_utf8_lossy(&out).into_owned();
    if !err.is_empty() {
        if !combined.is_empty() {
            combined.push('\n');
        }
        combined.push_str(&String::from_utf8_lossy(&err));
    }
    Ok((status, combined, timed_out))
}

fn tail(value: &str, max: usize) -> (String, bool) {
    let (redacted, _) = clip(value, usize::MAX);
    let count = redacted.chars().count();
    if count <= max {
        return (redacted, false);
    }
    (redacted.chars().skip(count - max).collect(), true)
}

#[async_trait]
impl LumardTool for CodeReadTool {
    fn name(&self) -> &'static str {
        "code.read"
    }

    fn description(&self) -> &'static str {
        tr("Lê um arquivo de código de um projeto cadastrado, com números de linha. Caminho relativo ao projeto; offset/limit escolhem o trecho. Arquivos de segredo (.env, chaves, .git) ficam fora do alcance.", "Reads a code file of a registered project, with line numbers. Path relative to the project; offset/limit pick the excerpt. Secret files (.env, keys, .git) are out of reach.")
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }

    fn requires_local_control(&self) -> bool {
        true
    }

    fn timeout_ms(&self) -> u64 {
        10_000
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "project": { "type": "string", "description": project_param() },
                "path": { "type": "string", "maxLength": 1000 },
                "offset": { "type": "integer", "minimum": 1, "description": tr("primeira linha (padrão 1)", "first line (default 1)") },
                "limit": { "type": "integer", "minimum": 1, "maximum": READ_MAX_LINES }
            },
            "required": ["project", "path"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, ctx: &ToolContext, input: Value) -> ToolOutcome {
        if let Some(outcome) = local_gate(ctx, &*self.enabled) {
            return outcome;
        }
        let root = match project_root(&self.db, text(&input, "project")) {
            Ok(root) => root,
            Err(outcome) => return outcome,
        };
        let path = match resolve_in_project(&root, text(&input, "path")) {
            Ok(path) => path,
            Err(outcome) => return outcome,
        };
        match tokio::fs::metadata(&path).await {
            Ok(metadata) if metadata.is_file() && metadata.len() <= READ_MAX_FILE_BYTES => {}
            _ => {
                return failure(
                    "CODE_READ_FAILED",
                    tr(
                        "Arquivo inexistente, grande demais ou inválido.",
                        "File missing, too large or invalid.",
                    ),
                )
            }
        }
        let Ok(raw) = tokio::fs::read_to_string(&path).await else {
            return failure(
                "CODE_READ_FAILED",
                tr(
                    "Não é um arquivo de texto legível.",
                    "Not a readable text file.",
                ),
            );
        };
        let offset = input
            .get("offset")
            .and_then(Value::as_u64)
            .unwrap_or(1)
            .max(1) as usize;
        let limit = input
            .get("limit")
            .and_then(Value::as_u64)
            .map(|value| value as usize)
            .unwrap_or(READ_DEFAULT_LINES)
            .clamp(1, READ_MAX_LINES);
        let total = raw.lines().count();
        let numbered: Vec<String> = raw
            .lines()
            .enumerate()
            .skip(offset - 1)
            .take(limit)
            .map(|(index, line)| format!("{}\t{}", index + 1, line))
            .collect();
        let shown = numbered.len();
        let (content, clipped) = clip(&numbered.join("\n"), OUTPUT_MAX_CHARS * 3);
        let relative = path.strip_prefix(&root).unwrap_or(&path).to_path_buf();
        ToolOutcome::ok(
            json!({
                "path": relative,
                "content": content,
                "totalLines": total,
                "from": offset,
                "linesShown": shown,
                "truncated": clipped || offset - 1 + shown < total,
            }),
            trf!(
                "Lido {} ({} linhas)",
                "Read {} ({} lines)",
                relative.display(),
                shown
            ),
        )
    }
}

#[async_trait]
impl LumardTool for CodeSearchTool {
    fn name(&self) -> &'static str {
        "code.search"
    }

    fn description(&self) -> &'static str {
        tr("Procura um texto (regex) nos arquivos versionados de um projeto cadastrado, ou lista arquivos por nome. Respeita o .gitignore; nunca entra em arquivos de segredo.", "Searches a text (regex) in the versioned files of a registered project, or lists files by name. Respects .gitignore; never goes into secret files.")
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }

    fn requires_local_control(&self) -> bool {
        true
    }

    fn timeout_ms(&self) -> u64 {
        20_000
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "project": { "type": "string", "description": project_param() },
                "pattern": { "type": "string", "maxLength": 300, "description": tr("regex a procurar no conteúdo", "regex to look for in the content") },
                "files": { "type": "string", "maxLength": 200, "description": tr("em vez de conteúdo, lista arquivos cujo caminho contém este trecho", "instead of content, lists files whose path contains this text") },
                "glob": { "type": "string", "maxLength": 100, "description": tr("restringe o conteúdo a um padrão de caminho, ex.: *.rs", "restricts the content to a path pattern, e.g. *.rs") }
            },
            "required": ["project"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, ctx: &ToolContext, input: Value) -> ToolOutcome {
        if let Some(outcome) = local_gate(ctx, &*self.enabled) {
            return outcome;
        }
        let root = match project_root(&self.db, text(&input, "project")) {
            Ok(root) => root,
            Err(outcome) => return outcome,
        };
        let pattern = text(&input, "pattern").trim();
        let files = text(&input, "files").trim();
        let exclusions = [
            ":(exclude).env*",
            ":(exclude)**/.env*",
            ":(exclude)*.pem",
            ":(exclude)*.key",
            ":(exclude)**/credentials*",
            ":(exclude)**/id_rsa*",
            ":(exclude)**/id_ed25519*",
        ];
        let mut args: Vec<String> = Vec::new();
        if !files.is_empty() {
            args.extend([
                "ls-files".into(),
                "--cached".into(),
                "--others".into(),
                "--exclude-standard".into(),
                "--".into(),
            ]);
            args.push(format!(":(icase,glob)**{files}**"));
        } else if !pattern.is_empty() {
            args.extend([
                "grep".into(),
                "-nI".into(),
                "--no-color".into(),
                "-E".into(),
                "-e".into(),
                pattern.to_string(),
                "--".into(),
            ]);
            let glob = text(&input, "glob").trim();
            if !glob.is_empty() {
                args.push(format!(":(glob)**/{glob}"));
            } else {
                args.push(".".into());
            }
        } else {
            return failure(
                "INVALID_TOOL_INPUT",
                tr("Informe pattern ou files.", "Give pattern or files."),
            );
        }
        args.extend(exclusions.iter().map(|value| value.to_string()));
        let mut full = vec!["-C".to_string(), root.to_string_lossy().into_owned()];
        full.extend(args);
        let result = run_capture("git", &full, &root, 15).await;
        match result {
            Ok((Some(0), output, _)) | Ok((Some(1), output, _)) => {
                let lines: Vec<&str> = output.lines().collect();
                let total = lines.len();
                let kept = lines
                    .into_iter()
                    .take(SEARCH_MAX_MATCHES)
                    .collect::<Vec<_>>()
                    .join("\n");
                let (content, _) = clip(&kept, OUTPUT_MAX_CHARS);
                ToolOutcome::ok(
                    json!({ "matches": content, "total": total, "truncated": total > SEARCH_MAX_MATCHES }),
                    format!("{total} resultado(s)"),
                )
            }
            Ok((_, output, _)) => {
                let (message, _) = tail(&output, 400);
                failure(
                    "CODE_SEARCH_FAILED",
                    trf!("Busca falhou: {message}", "Search failed: {message}"),
                )
            }
            Err(error) => failure(
                "CODE_SEARCH_FAILED",
                trf!("Busca falhou: {error}", "Search failed: {error}"),
            ),
        }
    }
}

#[async_trait]
impl LumardTool for CodeEditTool {
    fn name(&self) -> &'static str {
        "code.edit"
    }

    fn description(&self) -> &'static str {
        tr("Edita um arquivo de código de um projeto cadastrado trocando um trecho exato (oldString → newString). oldString precisa existir uma única vez (ou use replaceAll). Com oldString vazio e arquivo inexistente, cria o arquivo com newString. Leia o trecho com code.read antes. Nunca comita.", "Edits a code file of a registered project by replacing an exact excerpt (oldString → newString). oldString must exist exactly once (or use replaceAll). With an empty oldString and a missing file, creates the file with newString. Read the excerpt with code.read first. Never commits.")
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }

    fn requires_local_control(&self) -> bool {
        true
    }

    fn timeout_ms(&self) -> u64 {
        10_000
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "project": { "type": "string", "description": project_param() },
                "path": { "type": "string", "maxLength": 1000 },
                "oldString": { "type": "string", "maxLength": EDIT_MAX_TEXT_CHARS },
                "newString": { "type": "string", "maxLength": EDIT_MAX_TEXT_CHARS },
                "replaceAll": { "type": "boolean" }
            },
            "required": ["project", "path", "oldString", "newString"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, ctx: &ToolContext, input: Value) -> ToolOutcome {
        if let Some(outcome) = local_gate(ctx, &*self.enabled) {
            return outcome;
        }
        let root = match project_root(&self.db, text(&input, "project")) {
            Ok(root) => root,
            Err(outcome) => return outcome,
        };
        let path = match resolve_in_project(&root, text(&input, "path")) {
            Ok(path) => path,
            Err(outcome) => return outcome,
        };
        let old = text(&input, "oldString");
        let new = text(&input, "newString");
        let replace_all = input
            .get("replaceAll")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if old.chars().count() > EDIT_MAX_TEXT_CHARS || new.chars().count() > EDIT_MAX_TEXT_CHARS {
            return failure(
                "CODE_EDIT_FAILED",
                tr(
                    "O trecho excede o limite por edição.",
                    "The excerpt is over the limit per edit.",
                ),
            );
        }
        let relative = path.strip_prefix(&root).unwrap_or(&path).to_path_buf();
        let existing = tokio::fs::metadata(&path).await;

        if old.is_empty() {
            if existing.is_ok() {
                return failure(
                    "CODE_EDIT_FAILED",
                    tr(
                        "O arquivo já existe: informe oldString para editar um trecho.",
                        "The file already exists: give oldString to edit an excerpt.",
                    ),
                );
            }
            if self.undo.write(self.name(), &path, new).await.is_err() {
                return failure(
                    "CODE_EDIT_FAILED",
                    tr(
                        "Não foi possível criar o arquivo.",
                        "Could not create the file.",
                    ),
                );
            }
            return ToolOutcome::ok(
                json!({ "path": relative, "created": true, "bytes": new.len() }),
                trf!("Arquivo criado: {}", "File created: {}", relative.display()),
            );
        }

        match existing {
            Ok(metadata) if metadata.is_file() && metadata.len() <= EDIT_MAX_FILE_BYTES => {}
            _ => {
                return failure(
                    "CODE_EDIT_FAILED",
                    tr(
                        "Arquivo inexistente, grande demais ou inválido.",
                        "File missing, too large or invalid.",
                    ),
                )
            }
        }
        let Ok(content) = tokio::fs::read_to_string(&path).await else {
            return failure(
                "CODE_EDIT_FAILED",
                tr(
                    "Não é um arquivo de texto legível.",
                    "Not a readable text file.",
                ),
            );
        };
        let occurrences = content.matches(old).count();
        if occurrences == 0 {
            return failure(
                "CODE_EDIT_NO_MATCH",
                tr(
                    "oldString não existe no arquivo. Releia com code.read.",
                    "oldString does not exist in the file. Reread it with code.read.",
                ),
            );
        }
        if occurrences > 1 && !replace_all {
            return failure(
                "CODE_EDIT_AMBIGUOUS",
                trf!(
                    "oldString aparece {occurrences} vezes: amplie o trecho ou use replaceAll.",
                    "oldString appears {occurrences} times: widen the excerpt or use replaceAll."
                ),
            );
        }
        let updated = if replace_all {
            content.replace(old, new)
        } else {
            content.replacen(old, new, 1)
        };
        if self.undo.write(self.name(), &path, &updated).await.is_err() {
            return failure(
                "CODE_EDIT_FAILED",
                tr(
                    "Não foi possível gravar o arquivo.",
                    "Could not write the file.",
                ),
            );
        }
        let replaced = if replace_all { occurrences } else { 1 };
        ToolOutcome::ok(
            json!({ "path": relative, "replacements": replaced }),
            trf!(
                "Editado {} ({replaced} troca)",
                "Edited {} ({replaced} replacement)",
                relative.display()
            ),
        )
    }
}

fn safe_script(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '-' | '_' | '.'))
}

fn plain_args(args: &[String]) -> bool {
    args.iter()
        .all(|arg| !arg.contains('\0') && !arg.contains('\n'))
}

/// Only checks, builds, tests and read-only Git: anything that installs,
/// publishes, downloads, rewrites history or leaves the project is refused.
pub fn validate_command(program: &str, args: &[String]) -> Result<(), String> {
    if args.len() > RUN_MAX_ARGS
        || args
            .iter()
            .any(|arg| arg.chars().count() > RUN_MAX_ARG_CHARS)
        || !plain_args(args)
    {
        return Err(tr(
            "Argumentos inválidos ou longos demais.",
            "Invalid or overly long arguments.",
        )
        .into());
    }
    let first = args.first().map(String::as_str).unwrap_or("");
    let allowed = match program {
        "npm" => {
            first == "test" || (first == "run" && args.get(1).is_some_and(|name| safe_script(name)))
        }
        "ng" => matches!(first, "lint" | "build" | "test"),
        "cargo" => matches!(first, "check" | "build" | "test" | "clippy" | "fmt" | "doc"),
        "git" => {
            matches!(first, "status" | "diff" | "log" | "show" | "branch")
                && !args.iter().any(|arg| {
                    let lower = arg.to_lowercase();
                    lower.starts_with("--output")
                        || lower.starts_with("--no-index")
                        || lower.starts_with("--ext-diff")
                        || lower.starts_with("--textconv")
                        || lower.starts_with("--exec")
                        || lower == "-c"
                        || lower.starts_with("--config")
                        || lower == "-d"
                        || lower == "-m"
                        || lower.starts_with("--delete")
                        || lower.starts_with("--move")
                        || lower.starts_with("--set-upstream")
                        || lower.starts_with("--edit-description")
                })
                && !(first == "branch" && args.iter().skip(1).any(|arg| !arg.starts_with('-')))
        }
        _ => false,
    };
    if allowed {
        Ok(())
    } else {
        Err(
            tr("Comando fora da lista permitida: use npm test|run <script>, ng lint|build|test, cargo check|build|test|clippy|fmt|doc ou git status|diff|log|show|branch (só leitura). Sem install, publish nem comandos de rede.", "Command outside the allowed list: use npm test|run <script>, ng lint|build|test, cargo check|build|test|clippy|fmt|doc or git status|diff|log|show|branch (read only). No install, publish or network commands.")
            .to_string(),
        )
    }
}

#[async_trait]
impl LumardTool for CodeRunTool {
    fn name(&self) -> &'static str {
        "code.run"
    }

    fn description(&self) -> &'static str {
        tr("Roda lint, build ou testes na pasta de um projeto cadastrado e devolve código de saída e saída final: npm test|run <script>, ng lint|build|test, cargo check|build|test|clippy|fmt|doc, git status|diff|log|show|branch (só leitura). Sem shell, sem install/publish, ambiente sem as chaves do Lumard. Use depois de editar para conferir o resultado de verdade.", "Runs lint, build or tests in the folder of a registered project and returns the exit code and final output: npm test|run <script>, ng lint|build|test, cargo check|build|test|clippy|fmt|doc, git status|diff|log|show|branch (read only). No shell, no install/publish, environment without Lumard's keys. Use it after editing to check the real result.")
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }

    fn requires_local_control(&self) -> bool {
        true
    }

    fn timeout_ms(&self) -> u64 {
        (RUN_MAX_SECONDS + 30) * 1_000
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "project": { "type": "string", "description": project_param() },
                "program": { "type": "string", "enum": ["npm", "ng", "cargo", "git"] },
                "args": { "type": "array", "items": { "type": "string", "maxLength": RUN_MAX_ARG_CHARS }, "maxItems": RUN_MAX_ARGS },
                "timeoutSeconds": { "type": "integer", "minimum": 5, "maximum": RUN_MAX_SECONDS }
            },
            "required": ["project", "program", "args"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, ctx: &ToolContext, input: Value) -> ToolOutcome {
        if let Some(outcome) = local_gate(ctx, &*self.enabled) {
            return outcome;
        }
        let root = match project_root(&self.db, text(&input, "project")) {
            Ok(root) => root,
            Err(outcome) => return outcome,
        };
        let program = text(&input, "program").to_string();
        let args: Vec<String> = input
            .get("args")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        if let Err(message) = validate_command(&program, &args) {
            return failure("CODE_COMMAND_NOT_ALLOWED", message);
        }
        let seconds = input
            .get("timeoutSeconds")
            .and_then(Value::as_u64)
            .unwrap_or(RUN_DEFAULT_SECONDS)
            .clamp(5, RUN_MAX_SECONDS);
        let shown = format!("{program} {}", args.join(" "));
        match run_capture(&program, &args, &root, seconds).await {
            Ok((code, output, timed_out)) => {
                let (output, clipped) = tail(&output, OUTPUT_MAX_CHARS);
                let passed = !timed_out && code == Some(0);
                let summary = if timed_out {
                    trf!(
                        "`{shown}` passou de {seconds}s e foi encerrado",
                        "`{shown}` went over {seconds}s and was stopped"
                    )
                } else {
                    trf!(
                        "`{shown}` saiu com código {}",
                        "`{shown}` exited with code {}",
                        code.map_or("?".to_string(), |c| c.to_string())
                    )
                };
                ToolOutcome::ok(
                    json!({
                        "command": shown,
                        "exitCode": code,
                        "passed": passed,
                        "timedOut": timed_out,
                        "output": output,
                        "outputTruncated": clipped,
                    }),
                    summary,
                )
            }
            Err(error) => failure(
                "CODE_RUN_FAILED",
                trf!(
                    "Não foi possível iniciar `{program}`: {error}",
                    "Could not start `{program}`: {error}"
                ),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn allows_checks_builds_and_tests() {
        assert!(validate_command("npm", &args(&["test"])).is_ok());
        assert!(validate_command("npm", &args(&["run", "lint"])).is_ok());
        assert!(validate_command("ng", &args(&["lint"])).is_ok());
        assert!(validate_command("cargo", &args(&["clippy", "--all-targets"])).is_ok());
        assert!(validate_command("git", &args(&["diff", "--stat"])).is_ok());
        assert!(validate_command("git", &args(&["branch"])).is_ok());
    }

    #[test]
    fn refuses_install_publish_shells_and_git_writes() {
        assert!(validate_command("npm", &args(&["install"])).is_err());
        assert!(validate_command("npm", &args(&["run", "--", "x"])).is_err());
        assert!(validate_command("npm", &args(&["run", "build; rm -rf /"])).is_err());
        assert!(validate_command("cargo", &args(&["install", "foo"])).is_err());
        assert!(validate_command("git", &args(&["commit", "-m", "x"])).is_err());
        assert!(validate_command("git", &args(&["push"])).is_err());
        assert!(validate_command("git", &args(&["diff", "--output=/tmp/x"])).is_err());
        assert!(validate_command("git", &args(&["branch", "novo"])).is_err());
        assert!(validate_command("git", &args(&["branch", "-D", "x"])).is_err());
        assert!(validate_command("sh", &args(&["-c", "ls"])).is_err());
        assert!(validate_command("curl", &args(&["http://x"])).is_err());
    }

    #[test]
    fn secret_files_are_out_of_reach() {
        assert!(is_sensitive(Path::new(".env")));
        assert!(is_sensitive(Path::new("apps/core/.env.local")));
        assert!(is_sensitive(Path::new(".git/config")));
        assert!(is_sensitive(Path::new("keys/server.pem")));
        assert!(!is_sensitive(Path::new(".env.example")));
        assert!(!is_sensitive(Path::new("src/environment.ts")));
    }

    #[test]
    fn paths_cannot_leave_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        assert!(resolve_in_project(&root, "../outside.txt").is_err());
        assert!(resolve_in_project(&root, "/etc/passwd").is_err());
        assert!(resolve_in_project(&root, "src/new.rs").is_ok());
    }

    fn project_db(root: &Path) -> Db {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute(
            "CREATE TABLE projects (id TEXT, slug TEXT, name TEXT, path TEXT)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO projects VALUES ('p1', 'proj', 'Proj', ?1)",
            [root.to_string_lossy().as_ref()],
        )
        .unwrap();
        Arc::new(Mutex::new(conn))
    }

    fn ctx() -> ToolContext {
        ToolContext {
            correlation_id: "test".to_string(),
            local_control: true,
            tainted: false,
        }
    }

    fn on() -> Enabled {
        Arc::new(|| true)
    }

    #[tokio::test]
    async fn edits_exactly_one_match_and_refuses_ambiguity() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        std::fs::write(root.join("a.txt"), "um\ndois\num\n").unwrap();
        let data = tempfile::tempdir().unwrap();
        let tool = CodeEditTool {
            undo: UndoStore::new(data.path()),
            db: project_db(&root),
            enabled: on(),
        };

        let ambiguous = tool
            .execute(
                &ctx(),
                json!({ "project": "proj", "path": "a.txt", "oldString": "um", "newString": "x" }),
            )
            .await;
        assert!(matches!(
            ambiguous,
            ToolOutcome::Err {
                code: "CODE_EDIT_AMBIGUOUS",
                ..
            }
        ));

        let edited = tool
            .execute(&ctx(), json!({ "project": "proj", "path": "a.txt", "oldString": "dois", "newString": "2" }))
            .await;
        assert!(matches!(edited, ToolOutcome::Ok { .. }));
        assert_eq!(
            std::fs::read_to_string(root.join("a.txt")).unwrap(),
            "um\n2\num\n"
        );

        let created = tool
            .execute(&ctx(), json!({ "project": "proj", "path": "sub/b.txt", "oldString": "", "newString": "novo" }))
            .await;
        assert!(matches!(created, ToolOutcome::Ok { .. }));
        assert_eq!(
            std::fs::read_to_string(root.join("sub/b.txt")).unwrap(),
            "novo"
        );

        let secret = tool
            .execute(
                &ctx(),
                json!({ "project": "proj", "path": ".env", "oldString": "", "newString": "X=1" }),
            )
            .await;
        assert!(matches!(
            secret,
            ToolOutcome::Err {
                code: "CODE_PATH_SENSITIVE",
                ..
            }
        ));
    }

    #[tokio::test]
    async fn reads_numbered_lines_and_blocks_local_control_off() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        std::fs::write(root.join("a.txt"), "um\ndois\ntres\n").unwrap();
        let tool = CodeReadTool {
            db: project_db(&root),
            enabled: on(),
        };
        let outcome = tool
            .execute(
                &ctx(),
                json!({ "project": "proj", "path": "a.txt", "offset": 2, "limit": 1 }),
            )
            .await;
        let ToolOutcome::Ok { data, .. } = outcome else {
            panic!("expected ok")
        };
        assert_eq!(data["content"], "2\tdois");
        assert_eq!(data["truncated"], true);

        let off = CodeReadTool {
            db: project_db(&root),
            enabled: Arc::new(|| false),
        };
        let blocked = off
            .execute(
                &ToolContext {
                    correlation_id: "t".into(),
                    local_control: false,
                    tainted: false,
                },
                json!({ "project": "proj", "path": "a.txt" }),
            )
            .await;
        assert!(matches!(
            blocked,
            ToolOutcome::Err {
                code: "LOCAL_CONTROL_DISABLED",
                ..
            }
        ));
    }

    #[tokio::test]
    async fn run_reports_the_real_exit_code_with_a_clean_environment() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let tool = CodeRunTool {
            db: project_db(&root),
            enabled: on(),
        };
        let outcome = tool
            .execute(
                &ctx(),
                json!({ "project": "proj", "program": "git", "args": ["status"] }),
            )
            .await;
        let ToolOutcome::Ok { data, .. } = outcome else {
            panic!("expected ok")
        };
        assert_eq!(data["passed"], false);
        assert!(data["exitCode"].is_number());

        let refused = tool
            .execute(
                &ctx(),
                json!({ "project": "proj", "program": "git", "args": ["push"] }),
            )
            .await;
        assert!(matches!(
            refused,
            ToolOutcome::Err {
                code: "CODE_COMMAND_NOT_ALLOWED",
                ..
            }
        ));
    }
}
