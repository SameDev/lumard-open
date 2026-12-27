mod api;
mod ask;
mod attach;
mod config;
mod mascot_grid;
mod render;
mod tui;

use std::io::{BufRead, IsTerminal, Write};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use serde_json::{json, Value};

use api::{resolve_prefix, Api};

#[derive(Parser)]
#[command(
    name = "lumard",
    version,
    about = "Fala com o seu Lumard pela rede interna (Tailscale ou rede local)"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Guarda o endereço e o token remoto (o token é pedido sem eco, nunca por argumento)
    Login {
        /// Ex.: http://100.64.10.20:7342
        #[arg(long)]
        url: String,
        /// Aceita um endereço fora do Tailscale e da rede local (o token passaria em texto puro)
        #[arg(long)]
        insecure: bool,
    },
    /// Apaga o login guardado
    Logout,
    /// Testa a conexão e o token
    Ping,
    /// Pergunta ou pede algo ao Lumard
    Ask {
        #[arg(required = true)]
        text: Vec<String>,
        /// Continua uma conversa pelo id
        #[arg(short, long)]
        session: Option<String>,
        /// Continua a última conversa do CLI
        #[arg(short = 'c', long = "continuar")]
        continue_last: bool,
        /// auto, fast, think ou private (só o modelo local)
        #[arg(long, default_value = "auto")]
        mode: String,
    },
    /// Conversa em vários turnos (linha vazia ou Ctrl-D sai)
    Chat {
        #[arg(long, default_value = "auto")]
        mode: String,
    },
    /// Resumo do dia: git, tarefas, máquina
    Status,
    /// Containers e saúde das máquinas
    Infra,
    /// Git de um projeto (pela API remota)
    Git {
        /// Projeto cadastrado (id, slug ou nome)
        projeto: String,
        /// Repositório do projeto, quando ele tem vários
        #[arg(long)]
        repo: Option<String>,
        #[command(subcommand)]
        action: GitAction,
    },
    /// Ações esperando o seu GO
    Pending,
    /// Dá GO em uma ação pendente (prefixo do id)
    Go {
        id: String,
        /// Nome da ferramenta, exigido nas ações sensíveis
        #[arg(long = "texto")]
        text: Option<String>,
    },
    /// Rejeita uma ação pendente (NO-GO)
    Nogo { id: String },
    /// Lista os protocolos, ou executa um pelo id
    Protocolo { id: Option<String> },
    /// Delegações a agentes (Claude Code, Codex…) e o estado de cada uma
    Agentes,
    /// Espelha o terminal de um agente aqui (Ctrl-] sai e ele continua rodando)
    Attach {
        /// Prefixo do id da sessão ou do terminal; sem ele, o único agente rodando
        id: Option<String>,
    },
    /// Continua uma delegação que atingiu limite, usando outra CLI no mesmo worktree
    Handoff {
        /// ID completo ou prefixo da sessão
        id: String,
        /// claude, codex, opencode ou agy
        agente: String,
    },
    /// Delega uma tarefa a um agente num projeto ou no scratchpad
    Delegar {
        /// Projeto cadastrado (id, slug ou nome), ou "scratchpad"
        projeto: String,
        /// claude, codex, opencode ou agy
        agente: String,
        /// O que o agente deve fazer
        #[arg(required = true)]
        objetivo: Vec<String>,
        /// Critério de aceitação (repita a flag para vários)
        #[arg(long = "criterio")]
        criterios: Vec<String>,
        /// Repositório do projeto, quando ele tem vários
        #[arg(long)]
        repo: Option<String>,
        /// Trabalha num worktree Git próprio (permite vários agentes ao mesmo tempo)
        #[arg(long)]
        isolado: bool,
        /// Com --isolado, liga explicitamente o node_modules (padrão: ligado se existir)
        #[arg(long = "ligar-deps")]
        link: bool,
        /// Com --isolado, não liga o node_modules mesmo que exista
        #[arg(long = "sem-ligar-deps")]
        no_link: bool,
        /// Opta por execução automática (Claude Code/Codex); AGY ignora prompts de permissão
        #[arg(long)]
        auto: bool,
        /// Roda as verificações do projeto (lint, testes, build) quando o agente terminar bem
        #[arg(long)]
        verificar: bool,
    },
    /// Mostra o pedido de permissão de um agente e aprova depois da sua confirmação
    Aprovar {
        id: Option<String>,
        /// Confirma sem perguntar (pedidos destrutivos ainda exigem --texto aprovar)
        #[arg(long)]
        sim: bool,
        /// Palavra digitada para pedidos destrutivos
        #[arg(long = "texto")]
        text: Option<String>,
        /// Autoriza pedidos comuns de git commit pelo restante desta sessão do agente
        #[arg(long)]
        sessao: bool,
    },
    /// Nega o pedido de permissão que um agente está mostrando
    Negar { id: Option<String> },
    /// Tarefas abertas
    Tasks,
    /// Cria uma tarefa
    Task {
        #[arg(required = true)]
        title: Vec<String>,
    },
}

#[derive(Subcommand)]
enum GitAction {
    /// Mostra branch e arquivos alterados
    Status,
    /// Adiciona arquivos ao stage; sem caminhos, use --all
    Stage {
        #[arg(long)]
        all: bool,
        paths: Vec<String>,
    },
    /// Remove arquivos do stage; sem caminhos, use --all
    Unstage {
        #[arg(long)]
        all: bool,
        paths: Vec<String>,
    },
    /// Cria um commit a partir do stage atual
    Commit {
        #[arg(required = true)]
        message: Vec<String>,
    },
    /// Mostra o histórico recente
    Log {
        /// Quantos commits pular
        #[arg(long, default_value_t = 0)]
        skip: usize,
        /// Máximo de commits (1–100)
        #[arg(long, default_value_t = 30)]
        limit: usize,
    },
    /// Lista branches locais e remotas
    Branches,
    /// Lista arquivos e pastas do repositório
    Tree { path: Option<String> },
    /// Mostra o preview de um arquivo permitido
    Read { path: String },
    /// Troca para uma branch local existente
    Switch { name: String },
    /// Cria uma branch e muda para ela
    Branch { name: String },
    /// Busca atualizações e remove referências remotas obsoletas
    Fetch,
    /// Atualiza a branch atual (fast-forward apenas)
    Pull {
        /// Confirma explicitamente a alteração do worktree
        #[arg(long)]
        confirmar: bool,
    },
    /// Envia a branch atual ao remoto (nunca força)
    Push {
        /// Confirma explicitamente o envio ao remoto
        #[arg(long)]
        confirmar: bool,
    },
}

fn api() -> Result<Api, String> {
    let stored = config::load_from(&config::config_path());
    let settings = config::resolve(&stored)?;
    if !config::is_trusted_url(&settings.url) {
        return Err("O endereço salvo não é do Tailscale, da rede local nem da própria máquina (um nome só vale se resolver para uma dessas redes); recusei enviar o token.".to_string());
    }
    Ok(Api::new(settings))
}

fn read_token() -> Result<String, String> {
    if let Some(token) = std::env::var("LUMARD_TOKEN")
        .ok()
        .filter(|value| !value.trim().is_empty())
    {
        return Ok(token);
    }
    let token = if std::io::stdin().is_terminal() {
        rpassword::prompt_password("Token remoto (cat ~/.local/share/lumard/remote.token): ")
            .map_err(|error| error.to_string())?
    } else {
        let mut line = String::new();
        std::io::stdin()
            .lock()
            .read_line(&mut line)
            .map_err(|error| error.to_string())?;
        line
    };
    let token = token.trim().to_string();
    if token.is_empty() {
        return Err("token vazio".to_string());
    }
    Ok(token)
}

async fn login(url: String, insecure: bool) -> Result<(), String> {
    let url = url.trim().trim_end_matches('/').to_string();
    if !config::is_trusted_url(&url) && !insecure {
        return Err("Esse endereço não é do Tailscale, da rede local nem da própria máquina (um nome só vale se resolver para uma dessas redes; na dúvida use o IP 100.x do Tailscale). O token iria em texto puro; use --insecure só se tiver certeza.".to_string());
    }
    if let Some(warning) = config::lan_warning(&url) {
        eprintln!("aviso: {warning}");
    }
    let token = read_token()?;
    let probe = Api::new(config::Settings {
        url: url.clone(),
        token: token.clone(),
    });
    probe.get("/v1/state").await?;
    let path = config::config_path();
    let mut stored = config::load_from(&path);
    stored.url = url;
    stored.token = token;
    stored.last_session = None;
    config::save_to(&path, &stored)?;
    println!("Login feito. Guardado em {} (só você lê).", path.display());
    Ok(())
}

fn save_last_session(id: &str) {
    let path = config::config_path();
    let mut stored = config::load_from(&path);
    stored.last_session = Some(id.to_string());
    let _ = config::save_to(&path, &stored);
}

fn url_component(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

async fn project_id(api: &Api, reference: &str) -> Result<String, String> {
    let projects = api.get("/v1/projects").await?;
    let matches: Vec<&Value> = projects
        .as_array()
        .into_iter()
        .flatten()
        .filter(|project| {
            ["id", "slug", "name"].iter().any(|key| {
                project
                    .get(key)
                    .and_then(Value::as_str)
                    .is_some_and(|value| value.eq_ignore_ascii_case(reference))
            })
        })
        .collect();
    match matches.as_slice() {
        [project] => project
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| "O projeto não tem um id válido.".to_string()),
        [] => Err(format!("Projeto \"{reference}\" não encontrado.")),
        _ => Err(format!(
            "Mais de um projeto corresponde a \"{reference}\"; use o id."
        )),
    }
}

async fn git_command(
    api: &Api,
    project: &str,
    repo: Option<&str>,
    action: GitAction,
) -> Result<(), String> {
    let project = project_id(api, project).await?;
    let base = format!("/v1/projects/{}/git", url_component(&project));
    let repo_query = repo
        .map(|value| format!("?repo={}", url_component(value)))
        .unwrap_or_default();
    let body_repo = repo
        .map(|value| json!({ "repo": value }))
        .unwrap_or_else(|| json!({}));
    match action {
        GitAction::Status => {
            let status = api.get(&format!("{base}/status{repo_query}")).await?;
            let branch = status
                .get("branch")
                .and_then(Value::as_str)
                .unwrap_or("sem commits");
            let ahead = status.get("ahead").and_then(Value::as_u64).unwrap_or(0);
            let behind = status.get("behind").and_then(Value::as_u64).unwrap_or(0);
            let upstream = status.get("upstream").and_then(Value::as_str);
            let sync = if upstream.is_none() {
                "sem upstream".to_string()
            } else if ahead == 0 && behind == 0 {
                "em dia".to_string()
            } else {
                format!(
                    "{}{}",
                    if ahead > 0 {
                        format!("↑{ahead}")
                    } else {
                        String::new()
                    },
                    if behind > 0 {
                        format!(" ↓{behind}")
                    } else {
                        String::new()
                    }
                )
            };
            println!("{branch} · {sync}");
            let files = status
                .get("files")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if files.is_empty() {
                println!("Nenhuma mudança.");
            }
            for file in files {
                let path = file.get("path").and_then(Value::as_str).unwrap_or("?");
                let mark = if file.get("conflicted").and_then(Value::as_bool) == Some(true) {
                    "!"
                } else if file.get("untracked").and_then(Value::as_bool) == Some(true) {
                    "U"
                } else {
                    let index = file.get("index").and_then(Value::as_str).unwrap_or(" ");
                    let worktree = file.get("worktree").and_then(Value::as_str).unwrap_or(" ");
                    if index.trim().is_empty() {
                        worktree
                    } else {
                        index
                    }
                };
                println!("{mark} {path}");
            }
            Ok(())
        }
        GitAction::Stage { all, paths } => {
            let paths = cli_git_paths(all, paths)?;
            let result = api
                .post(
                    &format!("{base}/stage"),
                    json!({ "repo": body_repo.get("repo"), "paths": paths }),
                )
                .await?;
            for path in result
                .get("skipped")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                eprintln!("arquivo secreto ignorado: {path}");
            }
            println!("Stage atualizado.");
            Ok(())
        }
        GitAction::Unstage { all, paths } => {
            let paths = cli_git_paths(all, paths)?;
            api.post(
                &format!("{base}/unstage"),
                json!({ "repo": body_repo.get("repo"), "paths": paths }),
            )
            .await?;
            println!("Stage atualizado.");
            Ok(())
        }
        GitAction::Commit { message } => {
            let made = api
                .post(
                    &format!("{base}/commit"),
                    json!({ "repo": body_repo.get("repo"), "message": message.join(" ") }),
                )
                .await?;
            println!(
                "Commit {}: {}",
                made.get("hash").and_then(Value::as_str).unwrap_or("?"),
                made.get("summary").and_then(Value::as_str).unwrap_or("")
            );
            Ok(())
        }
        GitAction::Log { skip, limit } => {
            if !(1..=100).contains(&limit) {
                return Err("--limit precisa estar entre 1 e 100.".to_string());
            }
            let mut query = format!("skip={skip}&limit={limit}");
            if let Some(repo) = repo {
                query.push_str(&format!("&repo={}", url_component(repo)));
            }
            let result = api.get(&format!("{base}/log?{query}")).await?;
            let entries = result
                .get("entries")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if entries.is_empty() {
                println!("Nenhum commit.");
            }
            for entry in entries {
                println!(
                    "{}  {}  {}  {}",
                    entry.get("hash").and_then(Value::as_str).unwrap_or("?"),
                    entry.get("date").and_then(Value::as_str).unwrap_or(""),
                    entry.get("author").and_then(Value::as_str).unwrap_or(""),
                    entry.get("subject").and_then(Value::as_str).unwrap_or("")
                );
            }
            if result.get("hasMore").and_then(Value::as_bool) == Some(true) {
                println!("Mais commits disponíveis; use --skip {}.", skip + limit);
            }
            Ok(())
        }
        GitAction::Branches => {
            let result = api.get(&format!("{base}/branches{repo_query}")).await?;
            for branch in result
                .get("branches")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let current = branch.get("current").and_then(Value::as_bool) == Some(true);
                let upstream = branch.get("upstream").and_then(Value::as_str).unwrap_or("");
                println!(
                    "{}{}{}",
                    if current { "* " } else { "  " },
                    branch.get("name").and_then(Value::as_str).unwrap_or("?"),
                    if upstream.is_empty() {
                        String::new()
                    } else {
                        format!(" → {upstream}")
                    }
                );
            }
            Ok(())
        }
        GitAction::Tree { path } => {
            let mut query = repo_query.clone();
            if let Some(path) = path {
                query.push(if query.is_empty() { '?' } else { '&' });
                query.push_str(&format!("path={}", url_component(&path)));
            }
            let result = api.get(&format!("{base}/tree{query}")).await?;
            for entry in result
                .get("entries")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let kind = entry.get("kind").and_then(Value::as_str).unwrap_or("file");
                let status = entry
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("clean");
                let marker = match status {
                    "modified" => "M",
                    "new" => "U",
                    "ignored" => "I",
                    _ => " ",
                };
                let suffix = if kind == "directory" {
                    "/"
                } else if kind == "link" {
                    "@"
                } else {
                    ""
                };
                println!(
                    "{marker} {}{suffix}",
                    entry.get("path").and_then(Value::as_str).unwrap_or("?")
                );
            }
            if result.get("truncated").and_then(Value::as_bool) == Some(true) {
                println!("Listagem limitada a 500 entradas.");
            }
            Ok(())
        }
        GitAction::Read { path } => {
            let mut query = repo_query.clone();
            query.push(if query.is_empty() { '?' } else { '&' });
            query.push_str(&format!("path={}", url_component(&path)));
            let result = api.get(&format!("{base}/preview{query}")).await?;
            if result.get("truncated").and_then(Value::as_bool) == Some(true) {
                eprintln!("Preview limitado a 200 KB.");
            }
            println!(
                "{}",
                result.get("content").and_then(Value::as_str).unwrap_or("")
            );
            Ok(())
        }
        GitAction::Switch { name } => {
            api.post(
                &format!("{base}/switch"),
                json!({ "repo": body_repo.get("repo"), "name": name }),
            )
            .await?;
            println!("Branch atualizada.");
            Ok(())
        }
        GitAction::Branch { name } => {
            api.post(
                &format!("{base}/branch"),
                json!({ "repo": body_repo.get("repo"), "name": name }),
            )
            .await?;
            println!("Branch criada e selecionada.");
            Ok(())
        }
        GitAction::Fetch => {
            let result = api.post(&format!("{base}/fetch"), body_repo).await?;
            print_git_output(&result);
            Ok(())
        }
        GitAction::Pull { confirmar } => {
            if !confirmar {
                return Err("Pull altera o worktree. Confirme com --confirmar.".to_string());
            }
            let result = api
                .post_long(
                    &format!("{base}/pull"),
                    json!({ "repo": body_repo.get("repo"), "confirm": true }),
                )
                .await?;
            print_git_output(&result);
            Ok(())
        }
        GitAction::Push { confirmar } => {
            if !confirmar {
                return Err("Push envia commits ao remoto. Confirme com --confirmar.".to_string());
            }
            let result = api
                .post_long(
                    &format!("{base}/push"),
                    json!({ "repo": body_repo.get("repo"), "confirm": true }),
                )
                .await?;
            print_git_output(&result);
            Ok(())
        }
    }
}

fn print_git_output(result: &Value) {
    let output = result.get("output").and_then(Value::as_str).unwrap_or("");
    if output.is_empty() {
        println!("Concluído.");
    } else {
        println!("{output}");
    }
}

fn cli_git_paths(all: bool, paths: Vec<String>) -> Result<Vec<String>, String> {
    if all && !paths.is_empty() {
        return Err("Use --all ou informe caminhos, não ambos.".to_string());
    }
    if !all && paths.is_empty() {
        return Err("Informe caminhos ou use --all.".to_string());
    }
    Ok(paths)
}

async fn ask_once(
    api: &Api,
    text: &str,
    session: Option<String>,
    mode: &str,
) -> Result<String, String> {
    let session_id = match session {
        Some(id) => id,
        None => ask::new_session(api).await?,
    };
    save_last_session(&session_id);
    let answer = ask::ask(api, &session_id, text, mode).await?;
    ask::print_pending(&answer);
    Ok(session_id)
}

async fn chat_context(api: &Api, mode: &str) -> tui::Context {
    let current = std::env::current_dir().unwrap_or_default();
    let current = std::fs::canonicalize(&current).unwrap_or(current);
    let projects = api.get("/v1/projects").await.unwrap_or(Value::Null);
    let project = projects
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|project| {
            let path = std::path::PathBuf::from(project.get("path")?.as_str()?);
            let canonical = std::fs::canonicalize(&path).unwrap_or(path);
            current
                .starts_with(&canonical)
                .then_some((canonical, project))
        })
        .max_by_key(|(path, _)| path.components().count());
    let directory = project
        .as_ref()
        .map(|(path, _)| path.display().to_string())
        .unwrap_or_else(|| current.display().to_string());
    let project_name = project
        .and_then(|(_, project)| project.get("name").and_then(Value::as_str))
        .or_else(|| current.file_name().and_then(std::ffi::OsStr::to_str))
        .unwrap_or("projeto")
        .to_string();
    let preference = api.get("/v1/llm/providers").await.unwrap_or(Value::Null);
    let model = match (
        preference
            .pointer("/preference/providerId")
            .and_then(Value::as_str),
        preference
            .pointer("/preference/model")
            .and_then(Value::as_str),
    ) {
        (Some(provider), Some(model)) => format!("{provider}/{model}"),
        _ => format!("auto/{mode}"),
    };
    tui::Context {
        mode: mode.to_string(),
        model,
        agent: "Lumard".to_string(),
        directory,
        project: project_name,
        session: "nova".to_string(),
    }
}

async fn update_resolved_model(api: &Api, tui: &mut tui::Tui, session_id: &str) {
    let messages = api
        .get(&format!("/v1/sessions/{session_id}/messages"))
        .await
        .unwrap_or(Value::Null);
    if let Some(message) = messages
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .find(|message| message.get("role").and_then(Value::as_str) == Some("assistant"))
    {
        let model = message.get("model").and_then(Value::as_str).unwrap_or("");
        let provider = message
            .get("provider")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !model.is_empty() {
            tui.context_mut().model = if provider.is_empty() {
                model.to_string()
            } else {
                format!("{provider}/{model}")
            };
        }
    }
}

async fn update_engineering_context(api: &Api, tui: &mut tui::Tui, command_line: &str) {
    let mut parts = command_line.split_whitespace();
    let command = parts.next().unwrap_or("");
    let wanted = parts.next().unwrap_or("");
    match command {
        "/delegar" => {
            let agent = parts.next().unwrap_or("");
            if !agent.is_empty() {
                tui.context_mut().agent = agent.to_string();
            }
            let projects = api.get("/v1/projects").await.unwrap_or(Value::Null);
            if let Some(project) = projects.as_array().into_iter().flatten().find(|project| {
                ["id", "slug", "name"]
                    .iter()
                    .any(|key| project.get(key).and_then(Value::as_str) == Some(wanted))
            }) {
                tui.context_mut().project = project
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(wanted)
                    .to_string();
                if let Some(path) = project.get("path").and_then(Value::as_str) {
                    tui.context_mut().directory = path.to_string();
                }
            }
            if let Some(run) = api.get("/v1/agent-runs").await.ok().and_then(|listing| {
                listing
                    .get("runs")
                    .and_then(Value::as_array)
                    .and_then(|runs| runs.first().cloned())
            }) {
                tui.context_mut().session = format!(
                    "{} · {}",
                    run.get("task")
                        .and_then(Value::as_str)
                        .unwrap_or("delegação"),
                    run.get("id").and_then(Value::as_str).unwrap_or("?")
                );
            }
        }
        "/handoff" | "/anexar" | "/attach" => {
            if let Ok(listing) = api.get("/v1/agent-runs").await {
                if let Some(run) = listing
                    .get("runs")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .find(|run| {
                        ["id", "fullId", "terminalId"].iter().any(|key| {
                            run.get(key)
                                .and_then(Value::as_str)
                                .is_some_and(|id| wanted.is_empty() || id.starts_with(wanted))
                        })
                    })
                {
                    if command == "/anexar" || command == "/attach" {
                        tui.context_mut().agent = run
                            .get("agent")
                            .and_then(Value::as_str)
                            .unwrap_or("Lumard")
                            .to_string();
                    } else if let Some(agent) = parts.next() {
                        tui.context_mut().agent = agent.to_string();
                    }
                    tui.context_mut().project = run
                        .get("project")
                        .and_then(Value::as_str)
                        .unwrap_or("projeto")
                        .to_string();
                    tui.context_mut().session = format!(
                        "{} · {}",
                        run.get("task").and_then(Value::as_str).unwrap_or("agente"),
                        run.get("id").and_then(Value::as_str).unwrap_or("?")
                    );
                }
            }
        }
        _ => {}
    }
}

async fn chat(api: &Api, mode: &str) -> Result<(), String> {
    let mut session: Option<String> = None;
    let mut mode = mode.to_string();
    let stdin = std::io::stdin();
    let mut tui = if stdin.is_terminal() && std::io::stdout().is_terminal() {
        Some(tui::Tui::enter(chat_context(api, &mode).await)?)
    } else {
        println!("Lumard · modo {mode} · /ajuda para comandos · Ctrl-D para sair");
        None
    };
    loop {
        let line = if let Some(tui) = tui.as_mut() {
            let Some(line) = tui.read_input()? else { break };
            line
        } else {
            print!("{} ", render::bold(">"));
            let _ = std::io::stdout().flush();
            let mut line = String::new();
            if stdin
                .lock()
                .read_line(&mut line)
                .map_err(|error| error.to_string())?
                == 0
            {
                break;
            }
            line.trim().to_string()
        };
        if let Some(tui) = tui.as_mut() {
            mode = tui.context_mut().mode.clone();
        }
        if line.is_empty() {
            continue;
        }
        if line.starts_with('/') {
            if let Some(tui) = tui.as_mut() {
                tui.push("Você", &line);
            }
            let capture_command_output = tui.is_some();
            let suspension = tui.as_mut().map(tui::Tui::suspend);
            let mut command_output = Vec::new();
            macro_rules! println {
                ($($arg:tt)*) => {{
                    let message = format!($($arg)*);
                    if capture_command_output {
                        command_output.push(message);
                    } else {
                        std::println!("{message}");
                    }
                }};
            }
            macro_rules! print {
                ($($arg:tt)*) => {{
                    let message = format!($($arg)*);
                    if capture_command_output {
                        command_output.push(message);
                    } else {
                        std::print!("{message}");
                    }
                }};
            }
            macro_rules! eprintln {
                ($($arg:tt)*) => {{
                    let message = format!($($arg)*);
                    if capture_command_output {
                        command_output.push(message);
                    } else {
                        std::eprintln!("{message}");
                    }
                }};
            }
            let mut parts = line.splitn(2, char::is_whitespace);
            let command = parts.next().unwrap_or("");
            let argument = parts.next().unwrap_or("").trim();
            match command {
                "/sair" | "/exit" | "/quit" => break,
                "/ajuda" | "/help" => {
                    println!("/novo                 inicia outra conversa");
                    println!("/modo [auto|fast|think|private]  mostra ou troca o modo");
                    println!("/projetos             lista projetos cadastrados");
                    println!("/delegar ID AGENTE TAREFA  inicia trabalho de engenharia");
                    println!("/agentes              mostra sessões e permissões pendentes");
                    println!("/anexar [ID]          conversa com o agente no terminal");
                    println!("/relatorio ID         mostra o relatório observado da sessão");
                    println!("/feedback ID TEXTO    envia uma orientação ao agente ativo");
                    println!("/checks ID            lista verificações declaradas pelo projeto");
                    println!("/verificar ID N       executa a verificação número N da lista");
                    println!("/handoff ID AGENTE    continua em outra CLI após limite detectado");
                    println!("/aceitar ID           registra a revisão do trabalho concluído");
                    println!(
                        "/descartar ID         descarta as mudanças após confirmação digitada"
                    );
                    println!("/aprovar [ID]         responde ao prompt visível do agente");
                    println!("/negar [ID]           nega o prompt visível do agente");
                    println!("/sair                 encerra a sessão");
                    println!("{}", render::dim("Linhas vazias são ignoradas."));
                }
                "/novo" | "/new" => {
                    session = None;
                    println!("{}", render::dim("Nova conversa pronta."));
                }
                "/modo" | "/mode" if argument.is_empty() => {
                    println!("modo {mode}");
                }
                "/modo" | "/mode" => match argument {
                    "auto" | "fast" | "think" | "private" => {
                        mode = argument.to_string();
                        println!("modo alterado para {mode}");
                    }
                    _ => eprintln!("Use /modo auto, /modo fast, /modo think ou /modo private."),
                },
                "/projetos" => match api.get("/v1/projects").await {
                    Ok(projects) => {
                        for project in projects.as_array().into_iter().flatten() {
                            println!(
                                "{}  {}",
                                project.get("slug").and_then(Value::as_str).unwrap_or("?"),
                                project.get("name").and_then(Value::as_str).unwrap_or("?")
                            );
                        }
                    }
                    Err(error) => eprintln!("erro: {error}"),
                },
                "/agentes" => match api.get("/v1/agent-runs").await {
                    Ok(runs) => print!("{}", attach::runs_listing(&runs)),
                    Err(error) => eprintln!("erro: {error}"),
                },
                "/delegar" => {
                    let mut args = argument.splitn(3, char::is_whitespace);
                    let project = args.next().unwrap_or("").trim();
                    let agent = args.next().unwrap_or("").trim();
                    let objective = args.next().unwrap_or("").trim();
                    if project.is_empty() || agent.is_empty() || objective.is_empty() {
                        eprintln!("Uso: /delegar ID-DO-PROJETO|scratchpad claude|codex|opencode|agy objetivo");
                    } else {
                        let body = json!({
                            "project": if project.eq_ignore_ascii_case("scratchpad") { "" } else { project },
                            "agent": agent,
                            "objective": objective,
                            "acceptance": [],
                            "isolated": true,
                            "autoChecks": false,
                            "autonomy": "manual"
                        });
                        match api.post("/v1/agent-runs", body).await {
                            Ok(result) => {
                                println!(
                                    "Delegado {} em {} · sessão {} · terminal {}",
                                    result.get("agent").and_then(Value::as_str).unwrap_or(agent),
                                    result
                                        .get("project")
                                        .and_then(Value::as_str)
                                        .unwrap_or(project),
                                    result.get("runId").and_then(Value::as_str).unwrap_or("?"),
                                    result
                                        .get("terminalId")
                                        .and_then(Value::as_str)
                                        .unwrap_or("?")
                                );
                                for warning in result
                                    .get("warnings")
                                    .and_then(Value::as_array)
                                    .into_iter()
                                    .flatten()
                                    .filter_map(Value::as_str)
                                {
                                    eprintln!("{}", render::dim(&format!("aviso: {warning}")));
                                }
                                println!("Use /agentes para acompanhar e /anexar para falar com o agente.");
                            }
                            Err(error) => eprintln!("erro: {error}"),
                        }
                    }
                }
                "/anexar" | "/attach" => match api.get("/v1/agent-runs").await {
                    Ok(runs) => {
                        let terminals = api.get("/v1/terminals").await.unwrap_or(Value::Null);
                        match attach::resolve_terminal(&runs, &terminals, nonempty(argument)) {
                            Ok(terminal) => {
                                if let Err(error) = attach::attach(api, &terminal).await {
                                    eprintln!("erro: {error}");
                                }
                            }
                            Err(error) => eprintln!("{error}"),
                        }
                    }
                    Err(error) => eprintln!("erro: {error}"),
                },
                "/relatorio" | "/report" => {
                    if argument.is_empty() {
                        eprintln!("Uso: /relatorio ID-DA-SESSAO");
                    } else {
                        match resolve_run_id(api, argument).await {
                            Ok(id) => match api.get(&format!("/v1/agent-runs/{id}/report")).await {
                                Ok(report) => println!(
                                    "{}",
                                    serde_json::to_string_pretty(&report).unwrap_or_default()
                                ),
                                Err(error) => eprintln!("erro: {error}"),
                            },
                            Err(error) => eprintln!("{error}"),
                        }
                    }
                }
                "/feedback" => {
                    let mut args = argument.splitn(2, char::is_whitespace);
                    let id = args.next().unwrap_or("").trim();
                    let text = args.next().unwrap_or("").trim();
                    if id.is_empty() || text.is_empty() {
                        eprintln!("Uso: /feedback ID-DA-SESSAO orientação para o agente");
                    } else {
                        match resolve_run_id(api, id).await {
                            Ok(id) => match api
                                .post(
                                    &format!("/v1/agent-runs/{id}/feedback"),
                                    json!({ "text": text }),
                                )
                                .await
                            {
                                Ok(_) => println!("Orientação enviada ao agente."),
                                Err(error) => eprintln!("erro: {error}"),
                            },
                            Err(error) => eprintln!("{error}"),
                        }
                    }
                }
                "/handoff" => {
                    let mut args = argument.splitn(2, char::is_whitespace);
                    let wanted = args.next().unwrap_or("").trim();
                    let agent = args.next().unwrap_or("").trim();
                    if wanted.is_empty() || agent.is_empty() {
                        eprintln!("Uso: /handoff ID-DA-SESSAO claude|codex|opencode|agy");
                    } else {
                        match resolve_run_id(api, wanted).await {
                            Ok(id) => {
                                if agent == "agy" {
                                    eprintln!("AVISO: Antigravity ignora prompts de permissão; revise o diff e os commits antes de aceitar.");
                                }
                                match api
                                    .post(
                                        &format!("/v1/agent-runs/{id}/handoff"),
                                        json!({ "agent": agent }),
                                    )
                                    .await
                                {
                                    Ok(result) => println!(
                                        "Continuação iniciada · sessão {} · terminal {}",
                                        result
                                            .pointer("/run/id")
                                            .and_then(Value::as_str)
                                            .unwrap_or("?"),
                                        result
                                            .get("terminalId")
                                            .and_then(Value::as_str)
                                            .unwrap_or("?")
                                    ),
                                    Err(error) => eprintln!("erro: {error}"),
                                }
                            }
                            Err(error) => eprintln!("{error}"),
                        }
                    }
                }
                "/aceitar" | "/descartar" => {
                    if argument.is_empty() {
                        eprintln!("Uso: {command} ID-DA-SESSAO");
                    } else {
                        match resolve_run_id(api, argument).await {
                            Ok(id) => {
                                let accepted = command == "/aceitar";
                                let confirmed = if accepted {
                                    true
                                } else {
                                    match ask_line("Isso descarta mudanças do agente. Digite DESCARTAR para confirmar: ") {
                                        Ok(answer) => {
                                            println!("");
                                            answer == "DESCARTAR"
                                        }
                                        Err(error) => {
                                            eprintln!("erro: {error}");
                                            false
                                        }
                                    }
                                };
                                if !confirmed {
                                    println!("Descartar cancelado.");
                                    continue;
                                }
                                match api.post(&format!("/v1/agent-runs/{id}/review"), json!({ "decision": if accepted { "accepted" } else { "discarded" }, "confirm": !accepted })).await {
                                    Ok(result) if accepted => {
                                        let branch = result.pointer("/outcome/branch").and_then(Value::as_str).unwrap_or("branch atual");
                                        println!("Revisão aceita em {branch}. O Lumard registrou a decisão; nenhum merge foi feito.");
                                    }
                                    Ok(_) => println!("Mudanças descartadas; o Lumard salvou o patch de backup."),
                                    Err(error) => eprintln!("erro: {error}"),
                                }
                            }
                            Err(error) => eprintln!("{error}"),
                        }
                    }
                }
                "/checks" | "/verificar" => {
                    let mut args = argument.splitn(2, char::is_whitespace);
                    let wanted = args.next().unwrap_or("").trim();
                    let check_number = args.next().unwrap_or("").trim();
                    if wanted.is_empty() {
                        eprintln!("Uso: /checks ID-DA-SESSAO ou /verificar ID-DA-SESSAO N");
                    } else {
                        match resolve_run_id(api, wanted).await {
                            Ok(id) => {
                                match api.get(&format!("/v1/agent-runs/{id}/checks")).await {
                                    Ok(result) => {
                                        let checks = result
                                            .get("checks")
                                            .and_then(Value::as_array)
                                            .cloned()
                                            .unwrap_or_default();
                                        if command == "/checks" {
                                            if checks.is_empty() {
                                                println!("O projeto não declara verificações compatíveis.");
                                            }
                                            for (index, check) in checks.iter().enumerate() {
                                                println!(
                                                    "{}  {}",
                                                    index + 1,
                                                    check
                                                        .get("label")
                                                        .and_then(Value::as_str)
                                                        .unwrap_or("?")
                                                );
                                            }
                                            println!("Use /verificar {wanted} N para executar uma da lista.");
                                        } else if let Ok(index) = check_number.parse::<usize>() {
                                            let Some(check) = index
                                                .checked_sub(1)
                                                .and_then(|index| checks.get(index))
                                            else {
                                                eprintln!("Número inválido; rode /checks {wanted} para ver as opções.");
                                                continue;
                                            };
                                            let check_id = check
                                                .get("id")
                                                .and_then(Value::as_str)
                                                .unwrap_or("");
                                            match api
                                                .post(
                                                    &format!("/v1/agent-runs/{id}/checks"),
                                                    json!({ "id": check_id }),
                                                )
                                                .await
                                            {
                                                Ok(result) => {
                                                    println!(
                                                        "{} · exit {} · {} ms",
                                                        check
                                                            .get("label")
                                                            .and_then(Value::as_str)
                                                            .unwrap_or("verificação"),
                                                        result
                                                            .get("exitCode")
                                                            .map(Value::to_string)
                                                            .unwrap_or_else(|| "?".to_string()),
                                                        result
                                                            .get("durationMs")
                                                            .and_then(Value::as_u64)
                                                            .unwrap_or(0)
                                                    );
                                                    if let Some(output) = result
                                                        .get("output")
                                                        .and_then(Value::as_str)
                                                        .filter(|output| !output.is_empty())
                                                    {
                                                        println!("{output}");
                                                    }
                                                }
                                                Err(error) => eprintln!("erro: {error}"),
                                            }
                                        } else {
                                            eprintln!("Uso: /verificar ID-DA-SESSAO N");
                                        }
                                    }
                                    Err(error) => eprintln!("erro: {error}"),
                                }
                            }
                            Err(error) => eprintln!("{error}"),
                        }
                    }
                }
                "/aprovar" | "/approve" => {
                    let id = nonempty(argument).map(str::to_string);
                    if let Err(error) = answer_prompt(id, "approve", false, None, false).await {
                        eprintln!("erro: {error}");
                    }
                }
                "/negar" | "/deny" => {
                    let id = nonempty(argument).map(str::to_string);
                    if let Err(error) = answer_prompt(id, "deny", true, None, false).await {
                        eprintln!("erro: {error}");
                    }
                }
                _ => eprintln!("Comando desconhecido. Use /ajuda."),
            }
            drop(suspension);
            if let Some(tui) = tui.as_mut() {
                tui.context_mut().mode = mode.clone();
                if command == "/novo" || command == "/new" {
                    tui.context_mut().session = "nova".to_string();
                }
                if command_output.is_empty() {
                    tui.push("Sistema", format!("{command} concluído."));
                } else {
                    tui.push("Sistema", command_output.join("\n"));
                }
                update_engineering_context(api, tui, &line).await;
            }
            continue;
        }
        if let Some(tui) = tui.as_mut() {
            tui.push("Você", &line);
            let session_id = match session.clone() {
                Some(id) => id,
                None => {
                    let id = ask::new_session(api).await?;
                    save_last_session(&id);
                    tui.context_mut().session = format!("nova · {}", &id[..id.len().min(8)]);
                    id
                }
            };
            session = Some(session_id.clone());
            tui.push_stream();
            let answer = ask::ask_with(api, &session_id, &line, &mode, |step| match step {
                ask::Step::Text(text) => tui.append_stream(text),
                ask::Step::Tool(name) => tui.tool_started(name),
                ask::Step::ToolFinished { name, ok, summary } => {
                    tui.tool_finished(name, *ok, summary)
                }
                ask::Step::ActivityTick => tui.activity_tick(),
                ask::Step::Pending { .. } => {}
                ask::Step::SessionTitle(title) => {
                    tui.context_mut().session =
                        format!("{title} · {}", &session_id[..session_id.len().min(8)]);
                }
                ask::Step::Done(content) => tui.replace_last(content),
                ask::Step::Failed(message) => tui.replace_last(&format!("Erro: {message}")),
                ask::Step::Ignore => {}
            })
            .await;
            match answer {
                Ok(answer) => {
                    tui.replace_last(&answer.content);
                    for (id, message) in &answer.pending {
                        tui.push(
                            "Sistema",
                            format!("Aguardando GO ({}) · {message}", &id[..id.len().min(8)]),
                        );
                    }
                    update_resolved_model(api, tui, &session_id).await;
                }
                Err(error) => tui.push("Sistema", format!("Erro: {error}")),
            }
        } else {
            match ask_once(api, &line, session.clone(), &mode).await {
                Ok(id) => session = Some(id),
                Err(error) => eprintln!("erro: {error}"),
            }
        }
    }
    Ok(())
}

fn nonempty(value: &str) -> Option<&str> {
    let value = value.trim();
    (!value.is_empty()).then_some(value)
}

async fn resolve_run_id(api: &Api, prefix: &str) -> Result<String, String> {
    let listing = api.get("/v1/agent-runs").await?;
    let matches: Vec<String> = listing
        .get("runs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|run| {
            ["id", "fullId", "terminalId"].iter().any(|key| {
                run.get(key)
                    .and_then(Value::as_str)
                    .is_some_and(|id| id.starts_with(prefix))
            })
        })
        .filter_map(|run| {
            run.get("fullId")
                .or_else(|| run.get("id"))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();
    match matches.as_slice() {
        [id] => Ok(id.clone()),
        [] => Err(format!("Nenhuma sessão de agente começa com \"{prefix}\".")),
        _ => Err(format!(
            "Mais de uma sessão corresponde a \"{prefix}\"; informe mais caracteres."
        )),
    }
}

async fn pending_ids(api: &Api) -> Result<Vec<String>, String> {
    let list = api.get("/v1/confirmations").await?;
    Ok(list
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item.get("status").and_then(Value::as_str) == Some("pending"))
        .filter_map(|item| item.get("id").and_then(Value::as_str).map(str::to_string))
        .collect())
}

fn ask_line(question: &str) -> Result<String, String> {
    print!("{question}");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    std::io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|error| error.to_string())?;
    Ok(line.trim().to_string())
}

async fn answer_prompt(
    id: Option<String>,
    choice: &str,
    skip_question: bool,
    typed: Option<String>,
    allow_session: bool,
) -> Result<(), String> {
    let api = api()?;
    let runs = api.get("/v1/agent-runs").await?;
    let (run, excerpt, destructive) = attach::prompting_run(&runs, id.as_deref())?;
    println!("{}", render::dim("O agente está pedindo:"));
    println!("{excerpt}");
    let approving = choice == "approve";
    let lower = excerpt.to_lowercase();
    let commit_request = (lower.contains("git commit") || lower.contains("git-commit"))
        && !lower.contains("git push")
        && !lower.contains("--amend");
    let mut confirm_text = typed;
    if approving && (destructive || commit_request) {
        println!(
            "\n{}",
            render::bold(if commit_request {
                "O agente quer criar um commit."
            } else {
                "Parece destrutivo."
            })
        );
        if confirm_text.is_none() {
            if !std::io::stdin().is_terminal() {
                return Err(if commit_request {
                    "Pedido de commit: passe --texto commitar."
                } else {
                    "Pedido destrutivo: rode num terminal ou passe --texto aprovar."
                }
                .to_string());
            }
            confirm_text = Some(ask_line(if commit_request {
                "Digite \"commitar\" para continuar: "
            } else {
                "Digite \"aprovar\" para continuar: "
            })?);
        }
    } else if approving && !skip_question {
        if !std::io::stdin().is_terminal() {
            return Err(
                "Sem terminal para perguntar; passe --sim se você já leu o pedido.".to_string(),
            );
        }
        if !matches!(
            ask_line("Aprovar? [s/N] ")?.to_lowercase().as_str(),
            "s" | "sim" | "y"
        ) {
            println!("Nada foi enviado.");
            return Ok(());
        }
    }
    let actual_choice = if allow_session {
        "allow_session"
    } else {
        choice
    };
    let mut body = json!({ "choice": actual_choice, "seen": excerpt });
    if let Some(text) = confirm_text {
        body["confirmText"] = json!(text);
    }
    api.post(&format!("/v1/agent-runs/{run}/answer"), body)
        .await?;
    println!(
        "{}",
        if !approving {
            "Negado."
        } else if allow_session {
            "Commits autorizados nesta sessão."
        } else {
            "Aprovado."
        }
    );
    Ok(())
}

async fn run(command: Command) -> Result<(), String> {
    match command {
        Command::Login { url, insecure } => login(url, insecure).await,
        Command::Logout => {
            let path = config::config_path();
            if path.exists() {
                std::fs::remove_file(&path).map_err(|error| error.to_string())?;
            }
            println!("Login apagado.");
            Ok(())
        }
        Command::Ping => {
            let api = api()?;
            let started = std::time::Instant::now();
            api.get("/health").await?;
            api.get("/v1/state").await?;
            println!(
                "ok · {} · {} ms",
                api.settings.url,
                started.elapsed().as_millis()
            );
            Ok(())
        }
        Command::Ask {
            text,
            session,
            continue_last,
            mode,
        } => {
            let api = api()?;
            let session = session.or_else(|| {
                continue_last
                    .then(|| config::load_from(&config::config_path()).last_session)
                    .flatten()
            });
            ask_once(&api, &text.join(" "), session, &mode)
                .await
                .map(|_| ())
        }
        Command::Chat { mode } => chat(&api()?, &mode).await,
        Command::Status => {
            let report = api()?.get("/v1/system/sitrep").await?;
            if let Some(spoken) = report.get("spoken").and_then(Value::as_str) {
                println!("{spoken}");
            }
            let count = |key: &str| report.get(key).and_then(Value::as_u64).unwrap_or(0);
            println!(
                "{}",
                render::dim(&format!(
                    "{} tarefas abertas · {} lembretes · {} aguardando GO",
                    count("openTasksCount"),
                    count("remindersCount"),
                    count("pendingConfirmationsCount")
                ))
            );
            Ok(())
        }
        Command::Infra => {
            print!("{}", render::infra(&api()?.get("/v1/infra").await?));
            Ok(())
        }
        Command::Git {
            projeto,
            repo,
            action,
        } => git_command(&api()?, &projeto, repo.as_deref(), action).await,
        Command::Pending => {
            print!(
                "{}",
                render::pending(&api()?.get("/v1/confirmations").await?)
            );
            Ok(())
        }
        Command::Go { id, text } => {
            let api = api()?;
            let id = resolve_prefix(&pending_ids(&api).await?, &id)?;
            let body = text.map_or(json!({}), |text| json!({ "confirmText": text }));
            let result = api
                .post(&format!("/v1/confirmations/{id}/confirm"), body)
                .await?;
            let description = result
                .pointer("/confirmation/description")
                .and_then(Value::as_str)
                .unwrap_or("ação confirmada");
            println!("GO: {description}");
            Ok(())
        }
        Command::Nogo { id } => {
            let api = api()?;
            let id = resolve_prefix(&pending_ids(&api).await?, &id)?;
            api.post(&format!("/v1/confirmations/{id}/reject"), json!({}))
                .await?;
            println!("NO-GO registrado.");
            Ok(())
        }
        Command::Protocolo { id: None } => {
            let listing = api()?.get("/v1/protocols").await?;
            for (title, key) in [("Padrão", "builtin"), ("Seus", "custom")] {
                println!("{}", render::bold(title));
                for item in listing
                    .get(key)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let id = item.get("id").and_then(Value::as_str).unwrap_or("?");
                    let phrase = item
                        .pointer("/phrases/0")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    println!("  {id:<20} {}", render::dim(&format!("\"{phrase}\"")));
                }
            }
            Ok(())
        }
        Command::Protocolo { id: Some(id) } => {
            let api = api()?;
            let builtin = [
                ("foco", "protocolo foco"),
                ("fim_de_expediente", "encerrar o dia"),
                ("reuniao", "protocolo reunião"),
            ];
            let reply = match builtin.iter().find(|(name, _)| *name == id) {
                Some((_, phrase)) => api
                    .post("/v1/voice/turn", json!({ "text": phrase }))
                    .await?
                    .get("reply")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                None => api
                    .post(&format!("/v1/protocols/custom/{id}/run"), json!({}))
                    .await?
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            };
            println!("{reply}");
            Ok(())
        }
        Command::Agentes => {
            print!(
                "{}",
                attach::runs_listing(&api()?.get("/v1/agent-runs").await?)
            );
            Ok(())
        }
        Command::Attach { id } => {
            let api = api()?;
            let runs = api.get("/v1/agent-runs").await?;
            let terminals = api.get("/v1/terminals").await.unwrap_or(Value::Null);
            let terminal = attach::resolve_terminal(&runs, &terminals, id.as_deref())?;
            attach::attach(&api, &terminal).await
        }
        Command::Handoff { id, agente } => {
            if agente == "agy" {
                eprintln!("AVISO: Antigravity inicia com --dangerously-skip-permissions; comandos destrutivos podem executar sem confirmação.");
            }
            let result = api()?
                .post_long(
                    &format!("/v1/agent-runs/{}/handoff", url_component(&id)),
                    json!({ "agent": agente }),
                )
                .await?;
            let run = result.get("run").cloned().unwrap_or(Value::Null);
            println!(
                "Continuação iniciada com {} · sessão {} · terminal {}",
                run.get("agent").and_then(Value::as_str).unwrap_or(&agente),
                run.get("id").and_then(Value::as_str).unwrap_or("?"),
                result
                    .get("terminalId")
                    .and_then(Value::as_str)
                    .unwrap_or("?")
            );
            for warning in result
                .get("warnings")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                eprintln!("{}", render::dim(&format!("aviso: {warning}")));
            }
            Ok(())
        }
        Command::Delegar {
            projeto,
            agente,
            objetivo,
            criterios,
            repo,
            isolado,
            link,
            no_link,
            auto,
            verificar,
        } => {
            if link && no_link {
                return Err("Use --ligar-deps ou --sem-ligar-deps, não ambos.".to_string());
            }
            if auto && agente == "agy" {
                eprintln!("AVISO: Antigravity inicia com --dangerously-skip-permissions; comandos destrutivos podem executar sem confirmação. Revise o diff e os commits antes de aceitar.");
            }
            let mut body = json!({
                "project": if projeto.eq_ignore_ascii_case("scratchpad") { "" } else { &projeto },
                "agent": agente,
                "objective": objetivo.join(" "),
                "acceptance": criterios,
                "isolated": isolado,
                "autoChecks": verificar,
            });
            if isolado && (link || no_link) {
                body["linkDependencies"] = json!(link);
            }
            if auto {
                body["autonomy"] = json!("auto");
            }
            if let Some(repo) = repo {
                body["repo"] = json!(repo);
            }
            let started = api()?.post("/v1/agent-runs", body).await?;
            let text = |key: &str| started.get(key).and_then(Value::as_str).unwrap_or("?");
            println!(
                "{} iniciado em {} · sessão {}{}",
                text("agent"),
                text("project"),
                text("runId"),
                started
                    .get("worktreePath")
                    .and_then(Value::as_str)
                    .map(|path| format!(" · worktree {path}"))
                    .unwrap_or_default()
            );
            for warning in started
                .get("warnings")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                eprintln!("{}", render::dim(&format!("aviso: {warning}")));
            }
            println!(
                "{}",
                render::dim("Acompanhe com `lumard agentes` e `lumard attach`.")
            );
            Ok(())
        }
        Command::Aprovar {
            id,
            sim,
            text,
            sessao,
        } => answer_prompt(id, "approve", sim, text, sessao).await,
        Command::Negar { id } => answer_prompt(id, "deny", true, None, false).await,
        Command::Tasks => {
            let tasks = api()?.get("/v1/tasks").await?;
            let open: Vec<&Value> = tasks
                .as_array()
                .into_iter()
                .flatten()
                .filter(|task| task.get("status").and_then(Value::as_str) == Some("open"))
                .collect();
            if open.is_empty() {
                println!("Nenhuma tarefa aberta.");
            }
            for task in open {
                let title = task.get("title").and_then(Value::as_str).unwrap_or("?");
                let priority = task.get("priority").and_then(Value::as_str).unwrap_or("");
                println!("• {title}  {}", render::dim(priority));
            }
            Ok(())
        }
        Command::Task { title } => {
            let created = api()?
                .post("/v1/tasks", json!({ "title": title.join(" ") }))
                .await?;
            println!(
                "Tarefa criada: {}",
                created.get("title").and_then(Value::as_str).unwrap_or("?")
            );
            Ok(())
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let command = Cli::parse().command.unwrap_or_else(|| Command::Chat {
        mode: "auto".to_string(),
    });
    match run(command).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("erro: {error}");
            ExitCode::FAILURE
        }
    }
}
