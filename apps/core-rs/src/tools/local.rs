use lumard_language::{tr, trf};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use async_trait::async_trait;
use rusqlite::OptionalExtension;
use serde_json::{json, Value};

use crate::local::project_path::{validate_allowed_path, validate_project_path};
use crate::local::terminal::TerminalManager;
use crate::security::redaction::redact_sensitive_text;
use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};
use crate::undo::{UndoError, UndoStore};

pub struct OpenProjectAgentTool {
    pub db: std::sync::Arc<std::sync::Mutex<rusqlite::Connection>>,
    pub terminals: TerminalManager,
    pub enabled: std::sync::Arc<dyn Fn() -> bool + Send + Sync>,
    pub data_dir: PathBuf,
}
pub struct OpenDiagnosticAgentTool {
    pub terminals: TerminalManager,
    pub enabled: std::sync::Arc<dyn Fn() -> bool + Send + Sync>,
}
pub struct ReadAgentTerminalTool {
    pub terminals: TerminalManager,
    pub enabled: std::sync::Arc<dyn Fn() -> bool + Send + Sync>,
}
pub struct SendAgentTerminalInputTool {
    pub terminals: TerminalManager,
    pub enabled: std::sync::Arc<dyn Fn() -> bool + Send + Sync>,
}
pub struct ReadFileTool {
    pub enabled: std::sync::Arc<dyn Fn() -> bool + Send + Sync>,
    pub allowed_paths: Vec<PathBuf>,
}
pub struct WriteFileTool {
    pub undo: UndoStore,
    pub enabled: std::sync::Arc<dyn Fn() -> bool + Send + Sync>,
    pub allowed_paths: Vec<PathBuf>,
}

fn path_not_allowed() -> ToolOutcome {
    ToolOutcome::err(
        "FILE_PATH_NOT_ALLOWED",
        tr(
            "Esse caminho está fora dos diretórios permitidos (FILESYSTEM_ALLOWED_PATHS).",
            "That path is outside the allowed directories (FILESYSTEM_ALLOWED_PATHS).",
        ),
        tr("Caminho não permitido", "Path not allowed"),
    )
}

pub(crate) fn local_gate(
    ctx: &ToolContext,
    enabled: &(dyn Fn() -> bool + Send + Sync),
) -> Option<ToolOutcome> {
    if ctx.tainted {
        return Some(ToolOutcome::err(
            "LOCAL_CONTROL_TAINTED_TURN",
            tr("Esta resposta leu conteúdo externo não confiável (por exemplo, uma página, resultado de busca ou skill externa); ferramentas de Controle local ficam bloqueadas até a próxima mensagem do usuário, por segurança.", "This reply read untrusted external content (for example, a page, a search result or an external skill); Local control tools stay blocked until the user's next message, for safety."),
            tr("Bloqueado: conteúdo externo não confiável nesta resposta", "Blocked: untrusted external content in this reply"),
        ));
    }
    if ctx.local_control || enabled() {
        None
    } else {
        Some(ToolOutcome::err(
            "LOCAL_CONTROL_DISABLED",
            tr(
                "Ative Controle local antes de usar este recurso.",
                "Turn on Local control before using this feature.",
            ),
            tr("Controle local desativado", "Local control turned off"),
        ))
    }
}
/// Pulls deterministic signals out of a delegated terminal's raw tail so
/// the model doesn't have to eyeball a 4,000-character dump every time it
/// checks in — plain keyword matching, never a claim that the delegated
/// CLI actually finished or failed (this repo's agent.read_terminal is
/// still one-shot teleoperation per the user's explicit request, not result
/// parsing with autonomous follow-up; see AGENTS.md). `running` from
/// TerminalManager remains the one fact this doesn't guess at.
fn summarize_terminal_output(output: &str) -> (usize, Vec<String>) {
    const ERROR_MARKERS: [&str; 6] = [
        "error",
        "panic",
        "traceback",
        "exception",
        "failed",
        "fatal",
    ];
    let lines: Vec<&str> = output.lines().collect();
    let mut recent_error_lines: Vec<String> = lines
        .iter()
        .rev()
        .filter(|line| {
            let lower = line.to_lowercase();
            ERROR_MARKERS.iter().any(|marker| lower.contains(marker))
        })
        .take(5)
        .map(|line| line.to_string())
        .collect();
    recent_error_lines.reverse();
    (lines.len(), recent_error_lines)
}

/// The model never sees terminal ids unless told, and invents some ("agy-2"):
/// an unknown or missing id resolves only when exactly one agent terminal is
/// open, otherwise the error lists the real ones.
fn resolve_agent_terminal(
    terminals: &TerminalManager,
    input: &Value,
) -> Result<crate::local::terminal::TerminalDescriptor, ToolOutcome> {
    let agents = terminals.agent_terminals();
    let requested = input.get("terminalId").and_then(Value::as_str);
    if let Some(found) = requested.and_then(|id| agents.iter().find(|item| item.id == id)) {
        return Ok(found.clone());
    }
    match agents.as_slice() {
        [only] => Ok(only.clone()),
        [] => Err(ToolOutcome::err(
            "TERMINAL_NOT_FOUND",
            tr(
                "Não há nenhum terminal de agente aberto.",
                "There is no agent terminal open.",
            ),
            tr("Terminal não encontrado", "Terminal not found"),
        )),
        several => Err(ToolOutcome::err(
            "TERMINAL_AMBIGUOUS",
            trf!(
                "Informe um destes terminalId: {}",
                "Give one of these terminalId values: {}",
                several
                    .iter()
                    .map(|item| format!(
                        "{} ({}, {})",
                        item.id,
                        item.title,
                        if item.running {
                            tr("rodando", "running")
                        } else {
                            tr("encerrado", "ended")
                        }
                    ))
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
            tr("Terminal não identificado", "Terminal not identified"),
        )),
    }
}

fn local_path(input: &str) -> PathBuf {
    let home = std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/"));
    if input == "~" {
        home
    } else if let Some(rest) = input.strip_prefix("~/") {
        home.join(rest)
    } else {
        PathBuf::from(input)
    }
}

#[async_trait]
impl LumardTool for OpenProjectAgentTool {
    fn name(&self) -> &'static str {
        "agent.open_project"
    }
    fn description(&self) -> &'static str {
        tr("Abre Claude Code, Codex, OpenCode ou Antigravity quando o usuário pedir explicitamente. Sem projeto cadastrado, abre no scratchpad do Lumard para tarefas pontuais.", "Opens Claude Code, Codex, OpenCode or Antigravity when the user explicitly asks. Without a registered project, opens in the Lumard scratchpad for one-off tasks.")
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
        json!({ "type": "object", "properties": { "projectId": { "type": "string" }, "projectName": { "type": "string" }, "repo": { "type": "string", "description": tr("nome de um repositório do projeto; sem ele abre na raiz, que enxerga todos", "name of a repository of the project; without it opens at the root, which sees them all") }, "agent": { "type": "string", "enum": ["claude", "codex", "opencode", "agy"] }, "prompt": { "type": "string", "maxLength": 4000 } }, "required": ["agent"], "additionalProperties": false })
    }
    async fn execute(&self, ctx: &ToolContext, input: Value) -> ToolOutcome {
        if let Some(outcome) = local_gate(ctx, &*self.enabled) {
            return outcome;
        }
        let agent = input.get("agent").and_then(Value::as_str).unwrap_or("");
        let project = input
            .get("projectId")
            .and_then(Value::as_str)
            .or_else(|| input.get("projectName").and_then(Value::as_str));
        let Some(project) = project.filter(|name| !name.trim().is_empty()) else {
            if input.get("repo").and_then(Value::as_str).is_some() {
                return ToolOutcome::err(
                    "REPO_NEEDS_PROJECT",
                    tr(
                        "Um repositório cadastrado exige projeto.",
                        "A registered repository requires a project.",
                    ),
                    tr("Projeto necessário", "Project needed"),
                );
            }
            let path = match crate::local::scratchpad::directory(&self.data_dir) {
                Ok(path) => path,
                Err(error) => {
                    return ToolOutcome::err(
                        "SCRATCHPAD_UNAVAILABLE",
                        error,
                        tr("Scratchpad indisponível", "Scratchpad unavailable"),
                    )
                }
            };
            let terminal = match self.terminals.create_agent(
                agent,
                &path.to_string_lossy(),
                String::new(),
                false,
                input.get("prompt").and_then(Value::as_str),
            ) {
                Ok(terminal) => terminal,
                Err(reason) => {
                    return ToolOutcome::err(
                        "AGENT_LAUNCH_FAILED",
                        reason,
                        tr("Falha ao abrir a CLI local", "Failed to open the local CLI"),
                    )
                }
            };
            return ToolOutcome::ok(
                json!({ "terminalId": terminal.id, "agent": agent, "projectName": "Scratchpad", "path": path, "promptSent": input.get("prompt").and_then(Value::as_str).is_some_and(|value| !value.trim().is_empty()) }),
                trf!(
                    "{} aberto no scratchpad",
                    "{} opened in the scratchpad",
                    terminal.title
                ),
            );
        };
        let row = self.db.lock().ok().and_then(|conn| conn.query_row("SELECT id, name, path FROM projects WHERE id=?1 OR slug=?1 OR name=?1 COLLATE NOCASE", [project], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?))).optional().ok().flatten());
        let Some((project_id, project_name, path)) = row else {
            return ToolOutcome::err(
                "PROJECT_NOT_FOUND",
                tr("Projeto não encontrado.", "Project not found."),
                tr("Projeto não encontrado", "Project not found"),
            );
        };
        let Ok(path) = validate_project_path(&path) else {
            let slug = self
                .db
                .lock()
                .ok()
                .and_then(|conn| {
                    conn.query_row(
                        "SELECT slug FROM projects WHERE id=?1",
                        [&project_id],
                        |row| row.get::<_, String>(0),
                    )
                    .ok()
                })
                .unwrap_or_default();
            let candidates =
                super::project_path::candidates_for(project_name.clone(), slug, path.clone()).await;
            let message = if candidates.is_empty() {
                trf!("O caminho cadastrado de {project_name} ({path}) não existe mais e não achei o projeto em outro lugar. Pergunte ao usuário onde ele está agora e use project.update_path com o novo caminho.", "The registered path of {project_name} ({path}) no longer exists and I did not find the project anywhere else. Ask the user where it is now and use project.update_path with the new path.")
            } else {
                trf!("O caminho cadastrado de {project_name} ({path}) não existe mais. Encontrei: {}. Pergunte ao usuário qual desses é o projeto e se quer atualizar o cadastro; se ele concordar, chame project.update_path e depois agent.open_project de novo.", "The registered path of {project_name} ({path}) no longer exists. I found: {}. Ask the user which of these is the project and whether to update the registration; if they agree, call project.update_path and then agent.open_project again.", candidates.join(", "))
            };
            return ToolOutcome::err(
                "PROJECT_PATH_MISSING",
                message,
                tr(
                    "Caminho do projeto não existe mais",
                    "Project path no longer exists",
                ),
            );
        };
        let repo_ref = input
            .get("repo")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|r| !r.is_empty());
        let (path, project_name) = match repo_ref {
            Some(reference) => {
                let found = self.db.lock().ok().and_then(|conn| {
                    crate::local::project_path::find_project_repo(&conn, &project_id, reference)
                });
                match found {
                    Some((repo_name, repo_path)) => {
                        (repo_path, format!("{project_name}/{repo_name}"))
                    }
                    None => {
                        return ToolOutcome::err(
                            "REPO_NOT_FOUND",
                            trf!(
                                "{project_name} não tem um repositório \"{reference}\" cadastrado.",
                                "{project_name} has no registered repository \"{reference}\"."
                            ),
                            tr("Repositório não encontrado", "Repository not found"),
                        )
                    }
                }
            }
            None => (path, project_name),
        };
        let terminal = match self.terminals.create_agent(
            agent,
            &path,
            project_id,
            false,
            input.get("prompt").and_then(Value::as_str),
        ) {
            Ok(terminal) => terminal,
            Err(reason) => {
                let message = match reason.as_str() {
                    "AGENT_NOT_INSTALLED" => {
                        trf!(
                            "A CLI {agent} não foi encontrada no PATH desta máquina.",
                            "The CLI {agent} was not found in this machine's PATH."
                        )
                    }
                    "TERMINAL_LIMIT_REACHED" => tr(
                        "Há terminais demais abertos; feche algum antes de abrir outro.",
                        "Too many terminals open; close one before opening another.",
                    )
                    .to_string(),
                    other => trf!(
                        "Não foi possível iniciar a CLI local ({other}).",
                        "Could not start the local CLI ({other})."
                    ),
                };
                return ToolOutcome::err(
                    "AGENT_LAUNCH_FAILED",
                    message,
                    tr("Falha ao abrir a CLI local", "Failed to open the local CLI"),
                );
            }
        };
        let prompt_sent = input
            .get("prompt")
            .and_then(Value::as_str)
            .is_some_and(|prompt| !prompt.trim().is_empty());
        ToolOutcome::ok(
            json!({ "terminalId": terminal.id, "agent": agent, "projectName": project_name, "promptSent": prompt_sent }),
            trf!(
                "{} aberto no projeto {}",
                "{} opened on project {}",
                terminal.title,
                project_name
            ),
        )
    }
}

#[async_trait]
impl LumardTool for OpenDiagnosticAgentTool {
    fn name(&self) -> &'static str {
        "agent.open_diagnostics"
    }
    fn description(&self) -> &'static str {
        tr("Abre Claude Code, Codex ou OpenCode para investigar um problema local de infraestrutura (Docker, CasaOS, Tailscale) sem exigir projeto cadastrado. Use só se o usuário pedir explicitamente para abrir um agente/terminal e investigar.", "Opens Claude Code, Codex or OpenCode to investigate a local infrastructure problem (Docker, CasaOS, Tailscale) without requiring a registered project. Use it only if the user explicitly asks to open an agent/terminal and investigate.")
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
        json!({ "type": "object", "properties": {
            "agent": { "type": "string", "enum": ["claude", "codex", "opencode"] },
            "issue": { "type": "string", "maxLength": 3000, "description": tr("problema concreto a investigar, incluindo fonte e nome do container quando conhecidos", "concrete problem to investigate, including the source and container name when known") }
        }, "required": ["agent", "issue"], "additionalProperties": false })
    }
    async fn execute(&self, ctx: &ToolContext, input: Value) -> ToolOutcome {
        if let Some(outcome) = local_gate(ctx, &*self.enabled) {
            return outcome;
        }
        let agent = input.get("agent").and_then(Value::as_str).unwrap_or("");
        if !matches!(agent, "claude" | "codex" | "opencode") {
            return ToolOutcome::err(
                "INVALID_AGENT",
                tr("Agente inválido.", "Invalid agent."),
                tr("Agente inválido", "Invalid agent"),
            );
        }
        let issue = input
            .get("issue")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if issue.is_empty() || issue.chars().count() > 3000 {
            return ToolOutcome::err(
                "INVALID_ISSUE",
                tr(
                    "Descreva o problema em até 3000 caracteres.",
                    "Describe the problem in up to 3000 characters.",
                ),
                tr("Problema inválido", "Invalid problem"),
            );
        }
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        let directory = home.join(".local/share/lumard/diagnostics");
        if home.as_os_str().is_empty() || std::fs::create_dir_all(&directory).is_err() {
            return ToolOutcome::err(
                "DIAGNOSTICS_DIR_FAILED",
                tr(
                    "Não consegui preparar a pasta de diagnóstico.",
                    "Could not prepare the diagnostics folder.",
                ),
                tr("Pasta indisponível", "Folder unavailable"),
            );
        }
        if std::fs::symlink_metadata(&directory)
            .ok()
            .is_none_or(|meta| !meta.file_type().is_dir() || meta.file_type().is_symlink())
        {
            return ToolOutcome::err(
                "DIAGNOSTICS_DIR_FAILED",
                tr(
                    "A pasta de diagnóstico não é um diretório seguro.",
                    "The diagnostics folder is not a safe directory.",
                ),
                tr("Pasta indisponível", "Folder unavailable"),
            );
        }
        let _ = std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700));
        let prompt = trf!("Investigue este problema na máquina local: {issue}\nComece verificando o estado, os logs e a configuração relevante. Explique a causa com evidências antes de alterar algo. Não exponha segredos. Não publique, não faça deploy e não modifique outros serviços sem necessidade.", "Investigate this problem on the local machine: {issue}\nStart by checking the state, the logs and the relevant configuration. Explain the cause with evidence before changing anything. Do not expose secrets. Do not publish, do not deploy and do not modify other services without need.");
        let Some(cwd) = directory.to_str() else {
            return ToolOutcome::err(
                "DIAGNOSTICS_DIR_FAILED",
                tr(
                    "Caminho de diagnóstico inválido.",
                    "Invalid diagnostics path.",
                ),
                tr("Pasta indisponível", "Folder unavailable"),
            );
        };
        match self.terminals.create_diagnostic_agent(agent, cwd, &prompt) {
            Ok(terminal) => ToolOutcome::ok(
                json!({ "terminalId": terminal.id, "agent": agent, "projectName": tr("Diagnóstico de infraestrutura", "Infrastructure diagnostics"), "promptSent": true }),
                trf!(
                    "{} aberto para investigar a infraestrutura",
                    "{} opened to investigate the infrastructure",
                    terminal.title
                ),
            ),
            Err(reason) => ToolOutcome::err(
                "AGENT_LAUNCH_FAILED",
                trf!(
                    "Não foi possível abrir o agente de diagnóstico ({reason}).",
                    "Could not open the diagnostics agent ({reason})."
                ),
                tr("Falha ao abrir agente", "Failed to open agent"),
            ),
        }
    }
}

#[async_trait]
impl LumardTool for ReadAgentTerminalTool {
    fn name(&self) -> &'static str {
        "agent.read_terminal"
    }
    fn description(&self) -> &'static str {
        tr("Lê a saída recente de um terminal Claude Code, Codex ou OpenCode já aberto, com linhas que parecem indicar erro já destacadas (heurística por palavra-chave, não uma garantia de que a tarefa terminou ou falhou).", "Reads the recent output of an already open Claude Code, Codex or OpenCode terminal, with lines that seem to indicate an error already highlighted (keyword heuristic, not a guarantee that the task finished or failed).")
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
        5_000
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "terminalId": { "type": "string" } }, "additionalProperties": false })
    }
    async fn execute(&self, ctx: &ToolContext, input: Value) -> ToolOutcome {
        if let Some(outcome) = local_gate(ctx, &*self.enabled) {
            return outcome;
        }
        let terminal = match resolve_agent_terminal(&self.terminals, &input) {
            Ok(terminal) => terminal,
            Err(outcome) => return outcome,
        };
        let id = terminal.id.as_str();
        let output = self
            .terminals
            .screen_text(id)
            .or_else(|| self.terminals.replay(id))
            .unwrap_or_default();
        let awaiting_answer = terminal.running && crate::agent_runs::screen_has_prompt(&output);
        let tail = redact_sensitive_text(
            &crate::local::terminal::strip_ansi(&output)
                .chars()
                .rev()
                .take(12_000)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>(),
        );
        let (line_count, recent_error_lines) = summarize_terminal_output(&tail);
        ToolOutcome::ok(
            json!({ "terminalId": id, "title": terminal.title, "running": terminal.running, "exitCode": terminal.exit_code, "awaitingAnswer": awaiting_answer, "outputTail": tail, "lineCount": line_count, "recentErrorLines": recent_error_lines }),
            trf!("Saída lida de {}", "Output read from {}", terminal.title),
        )
    }
}

#[async_trait]
impl LumardTool for SendAgentTerminalInputTool {
    fn name(&self) -> &'static str {
        "agent.send_terminal_input"
    }
    fn description(&self) -> &'static str {
        tr(
            "Envia uma entrada explícita para um terminal de agente já aberto.",
            "Sends an explicit input to an already open agent terminal.",
        )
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
        5_000
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "terminalId": { "type": "string" }, "text": { "type": "string", "minLength": 1, "maxLength": 4000 } }, "required": ["text"], "additionalProperties": false })
    }
    async fn execute(&self, ctx: &ToolContext, input: Value) -> ToolOutcome {
        if let Some(outcome) = local_gate(ctx, &*self.enabled) {
            return outcome;
        }
        let text = input
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let terminal = match resolve_agent_terminal(&self.terminals, &input) {
            Ok(terminal) => terminal,
            Err(outcome) => return outcome,
        };
        let id = terminal.id.as_str();
        if text.is_empty() || !terminal.running || !self.terminals.paste(id, text) {
            return ToolOutcome::err(
                "TERMINAL_WRITE_FAILED",
                tr(
                    "Não foi possível enviar a entrada ao terminal.",
                    "Could not send the input to the terminal.",
                ),
                tr("Entrada não enviada", "Input not sent"),
            );
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        if !self.terminals.press(id, &["Enter"]) {
            return ToolOutcome::err(
                "TERMINAL_WRITE_FAILED",
                tr(
                    "O texto foi digitado, mas o Enter não foi enviado.",
                    "The text was typed, but Enter was not sent.",
                ),
                tr("Entrada não enviada", "Input not sent"),
            );
        }
        ToolOutcome::ok(
            json!({ "terminalId": id, "title": terminal.title }),
            trf!(
                "Entrada enviada para {}",
                "Input sent to {}",
                terminal.title
            ),
        )
    }
}

#[async_trait]
impl LumardTool for ReadFileTool {
    fn name(&self) -> &'static str {
        "filesystem.read_file"
    }
    fn description(&self) -> &'static str {
        tr(
            "Lê um arquivo de texto quando o usuário pedir explicitamente o caminho.",
            "Reads a text file when the user explicitly asks for the path.",
        )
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
        8_000
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "path": { "type": "string", "minLength": 1, "maxLength": 4096 } }, "required": ["path"], "additionalProperties": false })
    }
    async fn execute(&self, ctx: &ToolContext, input: Value) -> ToolOutcome {
        if let Some(outcome) = local_gate(ctx, &*self.enabled) {
            return outcome;
        }
        let path = local_path(input.get("path").and_then(Value::as_str).unwrap_or(""));
        let Ok(path) = validate_allowed_path(&path, &self.allowed_paths) else {
            return path_not_allowed();
        };
        match tokio::fs::metadata(&path).await {
            Ok(metadata) if metadata.is_file() && metadata.len() <= 20_000_000 => {
                match tokio::fs::read_to_string(&path).await {
                    Ok(content) => {
                        let redacted = redact_sensitive_text(&content);
                        let truncated = redacted.chars().count() > 100_000;
                        ToolOutcome::ok(
                            json!({ "path": path, "content": redacted.chars().take(100_000).collect::<String>(), "truncated": truncated, "sizeBytes": metadata.len() }),
                            trf!("Arquivo lido: {}", "File read: {}", path.display()),
                        )
                    }
                    Err(_) => ToolOutcome::err(
                        "FILE_READ_FAILED",
                        tr(
                            "Não foi possível ler o arquivo.",
                            "Could not read the file.",
                        ),
                        tr("Falha ao ler arquivo", "Failed to read file"),
                    ),
                }
            }
            _ => ToolOutcome::err(
                "FILE_READ_FAILED",
                tr(
                    "Arquivo inexistente, grande demais ou inválido.",
                    "File missing, too large or invalid.",
                ),
                tr("Falha ao ler arquivo", "Failed to read file"),
            ),
        }
    }
}

#[async_trait]
impl LumardTool for WriteFileTool {
    fn name(&self) -> &'static str {
        "filesystem.write_file"
    }
    fn description(&self) -> &'static str {
        tr("Cria ou sobrescreve um arquivo de texto quando o usuário pedir explicitamente o caminho e o conteúdo.", "Creates or overwrites a text file when the user explicitly asks for the path and the content.")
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
        8_000
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "path": { "type": "string", "maxLength": 4096 }, "content": { "type": "string", "maxLength": 200000 } }, "required": ["path", "content"], "additionalProperties": false })
    }
    async fn execute(&self, ctx: &ToolContext, input: Value) -> ToolOutcome {
        if let Some(outcome) = local_gate(ctx, &*self.enabled) {
            return outcome;
        }
        let path = local_path(input.get("path").and_then(Value::as_str).unwrap_or(""));
        let Ok(path) = validate_allowed_path(&path, &self.allowed_paths) else {
            return path_not_allowed();
        };
        let content = input.get("content").and_then(Value::as_str).unwrap_or("");
        if content.len() > 200_000 {
            return ToolOutcome::err(
                "FILE_WRITE_FAILED",
                tr(
                    "O conteúdo excede o limite permitido.",
                    "The content is over the allowed limit.",
                ),
                tr("Arquivo não escrito", "File not written"),
            );
        }
        if let Err(error) = self.undo.write(self.name(), &path, content).await {
            let message = match error {
                UndoError::Io(_) => tr(
                    "Não foi possível escrever o arquivo.",
                    "Could not write the file.",
                )
                .to_string(),
                other => other.to_string(),
            };
            return ToolOutcome::err(
                "FILE_WRITE_FAILED",
                message,
                tr("Falha ao escrever arquivo", "Failed to write file"),
            );
        }
        ToolOutcome::ok(
            json!({ "path": path, "bytesWritten": content.len() }),
            trf!("Arquivo escrito: {}", "File written: {}", path.display()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn always_enabled() -> std::sync::Arc<dyn Fn() -> bool + Send + Sync> {
        std::sync::Arc::new(|| true)
    }

    fn always_disabled() -> std::sync::Arc<dyn Fn() -> bool + Send + Sync> {
        std::sync::Arc::new(|| false)
    }

    fn ctx() -> ToolContext {
        ToolContext {
            correlation_id: "test".to_string(),
            local_control: false,
            tainted: false,
        }
    }

    #[test]
    fn local_gate_blocks_a_tainted_turn_even_with_local_control_enabled() {
        let tainted_ctx = ToolContext {
            correlation_id: "test".to_string(),
            local_control: true,
            tainted: true,
        };
        let outcome = local_gate(&tainted_ctx, &*always_enabled());
        let Some(ToolOutcome::Err { code, .. }) = outcome else {
            panic!("expected a blocked outcome");
        };
        assert_eq!(code, "LOCAL_CONTROL_TAINTED_TURN");
    }

    #[test]
    fn local_gate_allows_an_untainted_turn_with_local_control_enabled() {
        let clean_ctx = ToolContext {
            correlation_id: "test".to_string(),
            local_control: true,
            tainted: false,
        };
        assert!(local_gate(&clean_ctx, &*always_disabled()).is_none());
    }

    #[test]
    fn summarize_terminal_output_counts_lines_and_ignores_clean_output() {
        let (line_count, recent_error_lines) =
            summarize_terminal_output("tudo certo\nbuild finalizado\n");
        assert_eq!(line_count, 2);
        assert!(recent_error_lines.is_empty());
    }

    #[test]
    fn summarize_terminal_output_surfaces_recent_error_like_lines_in_order() {
        let output = "ok: iniciando\nError: algo quebrou\nok: continuando\nTraceback (most recent call last):\nok: fim";
        let (line_count, recent_error_lines) = summarize_terminal_output(output);
        assert_eq!(line_count, 5);
        assert_eq!(
            recent_error_lines,
            vec![
                "Error: algo quebrou".to_string(),
                "Traceback (most recent call last):".to_string(),
            ]
        );
    }

    #[test]
    fn summarize_terminal_output_caps_at_the_five_most_recent_error_lines() {
        let output = (0..8)
            .map(|i| format!("error {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let (_, recent_error_lines) = summarize_terminal_output(&output);
        assert_eq!(
            recent_error_lines,
            vec!["error 3", "error 4", "error 5", "error 6", "error 7"]
        );
    }

    #[tokio::test]
    async fn read_file_rejects_when_local_control_disabled() {
        let tool = ReadFileTool {
            enabled: always_disabled(),
            allowed_paths: Vec::new(),
        };
        let outcome = tool.execute(&ctx(), json!({ "path": "/etc/hosts" })).await;
        let ToolOutcome::Err { code, .. } = outcome else {
            panic!("expected an error outcome");
        };
        assert_eq!(code, "LOCAL_CONTROL_DISABLED");
    }

    #[tokio::test]
    async fn read_file_allows_a_path_inside_the_allowlist() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let file = root.join("note.md");
        std::fs::write(&file, "conteudo").unwrap();

        let tool = ReadFileTool {
            enabled: always_enabled(),
            allowed_paths: vec![root],
        };
        let outcome = tool
            .execute(&ctx(), json!({ "path": file.to_string_lossy() }))
            .await;
        let ToolOutcome::Ok { data, .. } = outcome else {
            panic!("expected an ok outcome");
        };
        assert_eq!(data["content"], "conteudo");
    }

    #[tokio::test]
    async fn read_file_rejects_a_path_outside_the_allowlist() {
        let allowed = tempfile::tempdir().unwrap();
        let allowed_root = std::fs::canonicalize(allowed.path()).unwrap();
        let outside = tempfile::tempdir().unwrap();
        let secret = outside.path().join("secret.env");
        std::fs::write(&secret, "SECRET=1").unwrap();

        let tool = ReadFileTool {
            enabled: always_enabled(),
            allowed_paths: vec![allowed_root],
        };
        let outcome = tool
            .execute(&ctx(), json!({ "path": secret.to_string_lossy() }))
            .await;
        let ToolOutcome::Err { code, .. } = outcome else {
            panic!("expected an error outcome");
        };
        assert_eq!(code, "FILE_PATH_NOT_ALLOWED");
    }

    #[tokio::test]
    async fn write_file_allows_creating_a_new_file_inside_the_allowlist() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let target = root.join("nested").join("new.md");

        let data = tempfile::tempdir().unwrap();
        let tool = WriteFileTool {
            undo: UndoStore::new(data.path()),
            enabled: always_enabled(),
            allowed_paths: vec![root],
        };
        let outcome = tool
            .execute(
                &ctx(),
                json!({ "path": target.to_string_lossy(), "content": "ola" }),
            )
            .await;
        assert!(matches!(outcome, ToolOutcome::Ok { .. }));
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "ola");
    }

    #[tokio::test]
    async fn write_file_rejects_a_path_outside_the_allowlist_without_writing() {
        let allowed = tempfile::tempdir().unwrap();
        let allowed_root = std::fs::canonicalize(allowed.path()).unwrap();
        let outside = tempfile::tempdir().unwrap();
        let target = outside.path().join("overwrite.txt");

        let data = tempfile::tempdir().unwrap();
        let tool = WriteFileTool {
            undo: UndoStore::new(data.path()),
            enabled: always_enabled(),
            allowed_paths: vec![allowed_root],
        };
        let outcome = tool
            .execute(
                &ctx(),
                json!({ "path": target.to_string_lossy(), "content": "malicioso" }),
            )
            .await;
        let ToolOutcome::Err { code, .. } = outcome else {
            panic!("expected an error outcome");
        };
        assert_eq!(code, "FILE_PATH_NOT_ALLOWED");
        assert!(!target.exists());
    }

    #[tokio::test]
    async fn sent_terminal_input_is_submitted_and_visible_on_the_next_read() {
        if std::process::Command::new("tmux")
            .arg("-V")
            .output()
            .is_err()
        {
            return;
        }
        let socket = format!("lumard-test-{}", uuid::Uuid::new_v4());
        let terminals = TerminalManager::with_tmux_socket(&socket);
        let started = terminals
            .create_for_test(
                "claude",
                "sh",
                &["-c", "read line; echo got:$line; sleep 30"],
            )
            .expect("agent terminal");
        let local_ctx = ToolContext {
            correlation_id: "test".to_string(),
            local_control: true,
            tainted: false,
        };
        let send = SendAgentTerminalInputTool {
            terminals: terminals.clone(),
            enabled: always_enabled(),
        };
        let read = ReadAgentTerminalTool {
            terminals: terminals.clone(),
            enabled: always_enabled(),
        };

        let sent = send
            .execute(
                &local_ctx,
                json!({ "terminalId": started.id, "text": "hello" }),
            )
            .await;
        assert!(matches!(sent, ToolOutcome::Ok { .. }));

        let mut seen = false;
        for _ in 0..40 {
            let ToolOutcome::Ok { data, .. } = read
                .execute(&local_ctx, json!({ "terminalId": started.id }))
                .await
            else {
                panic!("expected an ok outcome");
            };
            if data["outputTail"]
                .as_str()
                .is_some_and(|t| t.contains("got:hello"))
            {
                seen = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }

        terminals.close(&started.id);
        let _ = std::process::Command::new("tmux")
            .args(["-L", &socket, "kill-server"])
            .status();
        assert!(seen, "input was typed but never submitted");
    }
}
