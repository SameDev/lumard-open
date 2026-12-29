mod api;
mod ask;
mod attach;
mod config;
mod mascot_grid;
mod render;
mod tui;

use lumard_language::{tr, trf};
use std::io::{BufRead, IsTerminal, Write};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use serde_json::{json, Value};

use api::{resolve_prefix, Api};

#[derive(Parser)]
#[command(
    name = "lumard",
    version,
    about = tr("Fala com o seu Lumard pela rede interna (Tailscale ou rede local)", "Talks to your Lumard over the internal network (Tailscale or local network)")
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = tr("Guarda o endereço e o token remoto (o token é pedido sem eco, nunca por argumento)", "Stores the address and the remote token (the token is asked without echo, never as an argument)"))]
    Login {
        #[arg(help = tr("Ex.: http://100.64.10.20:7342", "E.g. http://100.64.10.20:7342"))]
        #[arg(long)]
        url: String,
        #[arg(help = tr("Aceita um endereço fora do Tailscale e da rede local (o token passaria em texto puro)", "Accepts an address outside Tailscale and the local network (the token would travel in plain text)"))]
        #[arg(long)]
        insecure: bool,
    },
    #[command(about = tr("Apaga o login guardado", "Deletes the stored login"))]
    Logout,
    #[command(about = tr("Testa a conexão e o token", "Tests the connection and the token"))]
    Ping,
    #[command(about = tr("Pergunta ou pede algo ao Lumard", "Asks Lumard a question or for something"))]
    Ask {
        #[arg(required = true)]
        text: Vec<String>,
        #[arg(help = tr("Continua uma conversa pelo id", "Continues a conversation by its id"))]
        #[arg(short, long)]
        session: Option<String>,
        #[arg(help = tr("Continua a última conversa do CLI", "Continues the last CLI conversation"))]
        #[arg(short = 'c', long = tr("continuar", "continue"), alias = tr("continue", "continuar"))]
        continue_last: bool,
        #[arg(help = tr("auto, fast, think ou private (só o modelo local)", "auto, fast, think or private (local model only)"))]
        #[arg(long, default_value = "auto")]
        mode: String,
    },
    #[command(about = tr("Conversa em vários turnos (linha vazia ou Ctrl-D sai)", "Conversation in several turns (Ctrl-D exits)"))]
    Chat {
        #[arg(long, default_value = "auto")]
        mode: String,
    },
    #[command(about = tr("Resumo do dia: git, tarefas, máquina", "Summary of the day: git, tasks, machine"))]
    Status,
    #[command(about = tr("Containers e saúde das máquinas", "Containers and machine health"))]
    Infra,
    #[command(about = tr("Git de um projeto (pela API remota)", "Git of a project (through the remote API)"))]
    Git {
        #[arg(help = tr("Projeto cadastrado (id, slug ou nome)", "Registered project (id, slug or name)"))]
        #[arg(value_name = tr("PROJETO", "PROJECT"))]
        projeto: String,
        #[arg(help = tr("Repositório do projeto, quando ele tem vários", "Repository of the project, when it has several"))]
        #[arg(long)]
        repo: Option<String>,
        #[command(subcommand)]
        action: GitAction,
    },
    #[command(about = tr("Ações esperando o seu GO", "Actions waiting for your GO"))]
    Pending,
    #[command(about = tr("Dá GO em uma ação pendente (prefixo do id)", "Gives GO to a pending action (id prefix)"))]
    Go {
        id: String,
        #[arg(help = tr("Nome da ferramenta, exigido nas ações sensíveis", "Tool name, required for sensitive actions"))]
        #[arg(long = tr("texto", "text"), alias = tr("text", "texto"))]
        text: Option<String>,
    },
    #[command(about = tr("Rejeita uma ação pendente (NO-GO)", "Rejects a pending action (NO-GO)"))]
    Nogo { id: String },
    #[command(about = tr("Lista os protocolos, ou executa um pelo id", "Lists the protocols, or runs one by its id"))]
    #[command(name = tr("protocolo", "protocol"), alias = tr("protocol", "protocolo"))]
    Protocolo { id: Option<String> },
    #[command(about = tr("Delegações a agentes (Claude Code, Codex…) e o estado de cada uma", "Delegations to agents (Claude Code, Codex…) and the state of each"))]
    #[command(name = tr("agentes", "agents"), alias = tr("agents", "agentes"))]
    Agentes,
    #[command(about = tr("Espelha o terminal de um agente aqui (Ctrl-] sai e ele continua rodando)", "Mirrors an agent's terminal here (Ctrl-] exits and it keeps running)"))]
    Attach {
        #[arg(help = tr("Prefixo do id da sessão ou do terminal; sem ele, o único agente rodando", "Prefix of the session or terminal id; without it, the only running agent"))]
        id: Option<String>,
    },
    #[command(about = tr("Continua uma delegação que atingiu limite, usando outra CLI no mesmo worktree", "Continues a delegation that hit its limit, using another CLI in the same worktree"))]
    Handoff {
        #[arg(help = tr("ID completo ou prefixo da sessão", "Full id or prefix of the session"))]
        id: String,
        #[arg(help = tr("claude, codex, opencode ou agy", "claude, codex, opencode or agy"))]
        #[arg(value_name = tr("AGENTE", "AGENT"))]
        agente: String,
    },
    #[command(about = tr("Delega uma tarefa a um agente num projeto ou no scratchpad", "Delegates a task to an agent in a project or in the scratchpad"))]
    #[command(name = tr("delegar", "delegate"), alias = tr("delegate", "delegar"))]
    Delegar {
        #[arg(help = tr("Projeto cadastrado (id, slug ou nome), ou \"scratchpad\"", "Registered project (id, slug or name), or \"scratchpad\""))]
        #[arg(value_name = tr("PROJETO", "PROJECT"))]
        projeto: String,
        #[arg(help = tr("claude, codex, opencode ou agy", "claude, codex, opencode or agy"))]
        #[arg(value_name = tr("AGENTE", "AGENT"))]
        agente: String,
        #[arg(help = tr("O que o agente deve fazer", "What the agent must do"))]
        #[arg(required = true, value_name = tr("OBJETIVO", "GOAL"))]
        objetivo: Vec<String>,
        #[arg(help = tr("Critério de aceitação (repita a flag para vários)", "Acceptance criterion (repeat the flag for several)"))]
        #[arg(long = tr("criterio", "criterion"), alias = tr("criterion", "criterio"), value_name = tr("CRITÉRIO", "CRITERION"))]
        criterios: Vec<String>,
        #[arg(help = tr("Repositório do projeto, quando ele tem vários", "Repository of the project, when it has several"))]
        #[arg(long)]
        repo: Option<String>,
        #[arg(help = tr("Trabalha num worktree Git próprio (permite vários agentes ao mesmo tempo)", "Works in its own Git worktree (allows several agents at once)"))]
        #[arg(long = tr("isolado", "isolated"), alias = tr("isolated", "isolado"))]
        isolado: bool,
        #[arg(help = tr("Com --isolado, liga explicitamente o node_modules (padrão: ligado se existir)", "With --isolated, explicitly links node_modules (default: linked if it exists)"))]
        #[arg(long = tr("ligar-deps", "link-deps"), alias = tr("link-deps", "ligar-deps"))]
        link: bool,
        #[arg(help = tr("Com --isolado, não liga o node_modules mesmo que exista", "With --isolated, does not link node_modules even if it exists"))]
        #[arg(long = tr("sem-ligar-deps", "no-link-deps"), alias = tr("no-link-deps", "sem-ligar-deps"))]
        no_link: bool,
        #[arg(help = tr("Opta por execução automática (Claude Code/Codex); AGY ignora prompts de permissão", "Opts into automatic execution (Claude Code/Codex); AGY ignores permission prompts"))]
        #[arg(long)]
        auto: bool,
        #[arg(help = tr("Roda as verificações do projeto (lint, testes, build) quando o agente terminar bem", "Runs the project checks (lint, tests, build) when the agent finishes well"))]
        #[arg(long = tr("verificar", "verify"), alias = tr("verify", "verificar"))]
        verificar: bool,
    },
    #[command(about = tr("Mostra o pedido de permissão de um agente e aprova depois da sua confirmação", "Shows an agent's permission request and approves it after you confirm"))]
    #[command(name = tr("aprovar", "approve"), alias = tr("approve", "aprovar"))]
    Aprovar {
        id: Option<String>,
        #[arg(help = tr("Confirma sem perguntar (pedidos destrutivos ainda exigem --texto aprovar)", "Confirms without asking (destructive requests still require --text approve)"))]
        #[arg(long = tr("sim", "yes"), alias = tr("yes", "sim"))]
        sim: bool,
        #[arg(help = tr("Palavra digitada para pedidos destrutivos", "Typed word for destructive requests"))]
        #[arg(long = tr("texto", "text"), alias = tr("text", "texto"))]
        text: Option<String>,
        #[arg(help = tr("Autoriza pedidos comuns de git commit pelo restante desta sessão do agente", "Allows ordinary git commit requests for the rest of this agent session"))]
        #[arg(long = tr("sessao", "session"), alias = tr("session", "sessao"))]
        sessao: bool,
    },
    #[command(about = tr("Nega o pedido de permissão que um agente está mostrando", "Denies the permission request an agent is showing"))]
    #[command(name = tr("negar", "deny"), alias = tr("deny", "negar"))]
    Negar { id: Option<String> },
    #[command(about = tr("Tarefas abertas", "Open tasks"))]
    Tasks,
    #[command(about = tr("Cria uma tarefa", "Creates a task"))]
    Task {
        #[arg(required = true)]
        title: Vec<String>,
    },
}

#[derive(Subcommand)]
enum GitAction {
    #[command(about = tr("Mostra branch e arquivos alterados", "Shows the branch and changed files"))]
    Status,
    #[command(about = tr("Adiciona arquivos ao stage; sem caminhos, use --all", "Adds files to the stage; without paths, use --all"))]
    Stage {
        #[arg(long)]
        all: bool,
        paths: Vec<String>,
    },
    #[command(about = tr("Remove arquivos do stage; sem caminhos, use --all", "Removes files from the stage; without paths, use --all"))]
    Unstage {
        #[arg(long)]
        all: bool,
        paths: Vec<String>,
    },
    #[command(about = tr("Cria um commit a partir do stage atual", "Creates a commit from the current stage"))]
    Commit {
        #[arg(required = true)]
        message: Vec<String>,
    },
    #[command(about = tr("Mostra o histórico recente", "Shows the recent history"))]
    Log {
        #[arg(help = tr("Quantos commits pular", "How many commits to skip"))]
        #[arg(long, default_value_t = 0)]
        skip: usize,
        #[arg(help = tr("Máximo de commits (1–100)", "Maximum number of commits (1–100)"))]
        #[arg(long, default_value_t = 30)]
        limit: usize,
    },
    #[command(about = tr("Lista branches locais e remotas", "Lists local and remote branches"))]
    Branches,
    #[command(about = tr("Lista arquivos e pastas do repositório", "Lists files and folders of the repository"))]
    Tree { path: Option<String> },
    #[command(about = tr("Mostra o preview de um arquivo permitido", "Shows the preview of an allowed file"))]
    Read { path: String },
    #[command(about = tr("Troca para uma branch local existente", "Switches to an existing local branch"))]
    Switch { name: String },
    #[command(about = tr("Cria uma branch e muda para ela", "Creates a branch and switches to it"))]
    Branch { name: String },
    #[command(about = tr("Busca atualizações e remove referências remotas obsoletas", "Fetches updates and prunes stale remote references"))]
    Fetch,
    #[command(about = tr("Atualiza a branch atual (fast-forward apenas)", "Updates the current branch (fast-forward only)"))]
    Pull {
        #[arg(help = tr("Confirma explicitamente a alteração do worktree", "Explicitly confirms changing the worktree"))]
        #[arg(long = tr("confirmar", "confirm"), alias = tr("confirm", "confirmar"))]
        confirmar: bool,
    },
    #[command(about = tr("Envia a branch atual ao remoto (nunca força)", "Pushes the current branch to the remote (never forces)"))]
    Push {
        #[arg(help = tr("Confirma explicitamente o envio ao remoto", "Explicitly confirms pushing to the remote"))]
        #[arg(long = tr("confirmar", "confirm"), alias = tr("confirm", "confirmar"))]
        confirmar: bool,
    },
}

fn api() -> Result<Api, String> {
    let stored = config::load_from(&config::config_path());
    let settings = config::resolve(&stored)?;
    if !config::is_trusted_url(&settings.url) {
        return Err(tr("O endereço salvo não é do Tailscale, da rede local nem da própria máquina (um nome só vale se resolver para uma dessas redes); recusei enviar o token.", "The saved address is not from Tailscale, the local network or this machine (a name only counts if it resolves to one of those networks); I refused to send the token.").to_string());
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
        rpassword::prompt_password(tr(
            "Token remoto (cat ~/.local/share/lumard/remote.token): ",
            "Remote token (cat ~/.local/share/lumard/remote.token): ",
        ))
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
        return Err(tr("token vazio", "empty token").to_string());
    }
    Ok(token)
}

async fn login(url: String, insecure: bool) -> Result<(), String> {
    let url = url.trim().trim_end_matches('/').to_string();
    if !config::is_trusted_url(&url) && !insecure {
        return Err(tr("Esse endereço não é do Tailscale, da rede local nem da própria máquina (um nome só vale se resolver para uma dessas redes; na dúvida use o IP 100.x do Tailscale). O token iria em texto puro; use --insecure só se tiver certeza.", "That address is not from Tailscale, the local network or this machine (a name only counts if it resolves to one of those networks; when in doubt use the Tailscale 100.x IP). The token would travel in plain text; use --insecure only if you are sure.").to_string());
    }
    if let Some(warning) = config::lan_warning(&url) {
        eprintln!("{}", trf!("aviso: {warning}", "warning: {warning}"));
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
    sync_language(&probe).await;
    println!(
        "{}",
        trf!(
            "Login feito. Guardado em {} (só você lê).",
            "Logged in. Stored in {} (only you can read it).",
            path.display()
        )
    );
    Ok(())
}

/// The Core's language is the CLI's language. It is kept in the config because
/// `--help` and the flag names are built before any request.
async fn sync_language(api: &Api) {
    let Ok(settings) = api.get("/v1/settings").await else {
        return;
    };
    let Some(language) = settings
        .pointer("/preferences/language")
        .and_then(Value::as_str)
    else {
        return;
    };
    lumard_language::set_code(language);
    let path = config::config_path();
    let mut stored = config::load_from(&path);
    if !stored.token.is_empty() && stored.language.as_deref() != Some(language) {
        stored.language = Some(language.to_string());
        let _ = config::save_to(&path, &stored);
    }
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
            .ok_or_else(|| {
                tr(
                    "O projeto não tem um id válido.",
                    "The project has no valid id.",
                )
                .to_string()
            }),
        [] => Err(trf!(
            "Projeto \"{reference}\" não encontrado.",
            "Project \"{reference}\" not found."
        )),
        _ => Err(trf!(
            "Mais de um projeto corresponde a \"{reference}\"; use o id.",
            "More than one project matches \"{reference}\"; use the id."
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
                .unwrap_or(tr("sem commits", "no commits"));
            let ahead = status.get("ahead").and_then(Value::as_u64).unwrap_or(0);
            let behind = status.get("behind").and_then(Value::as_u64).unwrap_or(0);
            let upstream = status.get("upstream").and_then(Value::as_str);
            let sync = if upstream.is_none() {
                tr("sem upstream", "no upstream").to_string()
            } else if ahead == 0 && behind == 0 {
                tr("em dia", "up to date").to_string()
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
                println!("{}", trf!("Nenhuma mudança.", "No changes."));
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
                eprintln!(
                    "{}",
                    trf!(
                        "arquivo secreto ignorado: {path}",
                        "secret file ignored: {path}"
                    )
                );
            }
            println!("{}", trf!("Stage atualizado.", "Stage updated."));
            Ok(())
        }
        GitAction::Unstage { all, paths } => {
            let paths = cli_git_paths(all, paths)?;
            api.post(
                &format!("{base}/unstage"),
                json!({ "repo": body_repo.get("repo"), "paths": paths }),
            )
            .await?;
            println!("{}", trf!("Stage atualizado.", "Stage updated."));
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
                return Err(tr(
                    "--limit precisa estar entre 1 e 100.",
                    "--limit must be between 1 and 100.",
                )
                .to_string());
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
                println!("{}", trf!("Nenhum commit.", "No commits."));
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
                println!(
                    "{}",
                    trf!(
                        "Mais commits disponíveis; use --skip {}.",
                        "More commits available; use --skip {}.",
                        skip + limit
                    )
                );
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
                println!(
                    "{}",
                    trf!(
                        "Listagem limitada a 500 entradas.",
                        "Listing limited to 500 entries."
                    )
                );
            }
            Ok(())
        }
        GitAction::Read { path } => {
            let mut query = repo_query.clone();
            query.push(if query.is_empty() { '?' } else { '&' });
            query.push_str(&format!("path={}", url_component(&path)));
            let result = api.get(&format!("{base}/preview{query}")).await?;
            if result.get("truncated").and_then(Value::as_bool) == Some(true) {
                eprintln!(
                    "{}",
                    trf!("Preview limitado a 200 KB.", "Preview limited to 200 KB.")
                );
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
            println!("{}", trf!("Branch atualizada.", "Branch updated."));
            Ok(())
        }
        GitAction::Branch { name } => {
            api.post(
                &format!("{base}/branch"),
                json!({ "repo": body_repo.get("repo"), "name": name }),
            )
            .await?;
            println!(
                "{}",
                trf!(
                    "Branch criada e selecionada.",
                    "Branch created and selected."
                )
            );
            Ok(())
        }
        GitAction::Fetch => {
            let result = api.post(&format!("{base}/fetch"), body_repo).await?;
            print_git_output(&result);
            Ok(())
        }
        GitAction::Pull { confirmar } => {
            if !confirmar {
                return Err(tr(
                    "Pull altera o worktree. Confirme com --confirmar.",
                    "Pull changes the worktree. Confirm with --confirm.",
                )
                .to_string());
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
                return Err(tr(
                    "Push envia commits ao remoto. Confirme com --confirmar.",
                    "Push sends commits to the remote. Confirm with --confirm.",
                )
                .to_string());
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
        println!("{}", trf!("Concluído.", "Done."));
    } else {
        println!("{output}");
    }
}

fn cli_git_paths(all: bool, paths: Vec<String>) -> Result<Vec<String>, String> {
    if all && !paths.is_empty() {
        return Err(tr(
            "Use --all ou informe caminhos, não ambos.",
            "Use --all or give paths, not both.",
        )
        .to_string());
    }
    if !all && paths.is_empty() {
        return Err(tr("Informe caminhos ou use --all.", "Give paths or use --all.").to_string());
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
        .unwrap_or(tr("projeto", "project"))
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
        session: tr("nova", "new").to_string(),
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
    let command = canonical_command(parts.next().unwrap_or(""));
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
                        .unwrap_or(tr("delegação", "delegation")),
                    run.get("id").and_then(Value::as_str).unwrap_or("?")
                );
            }
        }
        "/handoff" | "/anexar" => {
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
                    if command == "/anexar" {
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
                        .unwrap_or(tr("projeto", "project"))
                        .to_string();
                    tui.context_mut().session = format!(
                        "{} · {}",
                        run.get("task")
                            .and_then(Value::as_str)
                            .unwrap_or(tr("agente", "agent")),
                        run.get("id").and_then(Value::as_str).unwrap_or("?")
                    );
                }
            }
        }
        _ => {}
    }
}

/// Every slash command works in both languages; the code matches the
/// Portuguese name.
fn canonical_command(typed: &str) -> &str {
    match typed {
        "/exit" | "/quit" => "/sair",
        "/help" => "/ajuda",
        "/new" => "/novo",
        "/mode" => "/modo",
        "/projects" => "/projetos",
        "/agents" => "/agentes",
        "/delegate" => "/delegar",
        "/attach" => "/anexar",
        "/report" => "/relatorio",
        "/accept" => "/aceitar",
        "/discard" => "/descartar",
        "/verify" => "/verificar",
        "/approve" => "/aprovar",
        "/deny" => "/negar",
        other => other,
    }
}

async fn chat(api: &Api, mode: &str) -> Result<(), String> {
    let mut session: Option<String> = None;
    let mut mode = mode.to_string();
    let stdin = std::io::stdin();
    let mut tui = if stdin.is_terminal() && std::io::stdout().is_terminal() {
        Some(tui::Tui::enter(chat_context(api, &mode).await)?)
    } else {
        println!(
            "{}",
            trf!(
                "Lumard · modo {mode} · /ajuda para comandos · Ctrl-D para sair",
                "Lumard · mode {mode} · /help for commands · Ctrl-D to exit"
            )
        );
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
                tui.push(tr("Você", "You"), &line);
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
            let typed = parts.next().unwrap_or("");
            let command = canonical_command(typed);
            let argument = parts.next().unwrap_or("").trim();
            match command {
                "/sair" => break,
                "/ajuda" => {
                    println!(
                        "{}",
                        trf!(
                            "/novo                 inicia outra conversa",
                            "/new                  starts another conversation"
                        )
                    );
                    println!(
                        "{}",
                        trf!(
                            "/modo [auto|fast|think|private]  mostra ou troca o modo",
                            "/mode [auto|fast|think|private]  shows or changes the mode"
                        )
                    );
                    println!(
                        "{}",
                        trf!(
                            "/projetos             lista projetos cadastrados",
                            "/projects             lists registered projects"
                        )
                    );
                    println!(
                        "{}",
                        trf!(
                            "/delegar ID AGENTE TAREFA  inicia trabalho de engenharia",
                            "/delegate ID AGENT TASK  starts engineering work"
                        )
                    );
                    println!(
                        "{}",
                        trf!(
                            "/agentes              mostra sessões e permissões pendentes",
                            "/agents               shows sessions and pending permissions"
                        )
                    );
                    println!(
                        "{}",
                        trf!(
                            "/anexar [ID]          conversa com o agente no terminal",
                            "/attach [ID]          talks to the agent in the terminal"
                        )
                    );
                    println!(
                        "{}",
                        trf!(
                            "/relatorio ID         mostra o relatório observado da sessão",
                            "/report ID            shows the observed report of the session"
                        )
                    );
                    println!(
                        "{}",
                        trf!(
                            "/feedback ID TEXTO    envia uma orientação ao agente ativo",
                            "/feedback ID TEXT     sends guidance to the active agent"
                        )
                    );
                    println!(
                        "{}",
                        trf!(
                            "/checks ID            lista verificações declaradas pelo projeto",
                            "/checks ID            lists checks declared by the project"
                        )
                    );
                    println!(
                        "{}",
                        trf!(
                            "/verificar ID N       executa a verificação número N da lista",
                            "/verify ID N          runs check number N of the list"
                        )
                    );
                    println!(
                        "{}",
                        trf!(
                            "/handoff ID AGENTE    continua em outra CLI após limite detectado",
                            "/handoff ID AGENT     continues in another CLI after a detected limit"
                        )
                    );
                    println!(
                        "{}",
                        trf!(
                            "/aceitar ID           registra a revisão do trabalho concluído",
                            "/accept ID            records the review of finished work"
                        )
                    );
                    println!(
                        "{}",
                        trf!(
                            "/descartar ID         descarta as mudanças após confirmação digitada",
                            "/discard ID           discards the changes after a typed confirmation"
                        )
                    );
                    println!(
                        "{}",
                        trf!(
                            "/aprovar [ID]         responde ao prompt visível do agente",
                            "/approve [ID]         answers the agent's visible prompt"
                        )
                    );
                    println!(
                        "{}",
                        trf!(
                            "/negar [ID]           nega o prompt visível do agente",
                            "/deny [ID]            denies the agent's visible prompt"
                        )
                    );
                    println!(
                        "{}",
                        trf!(
                            "/sair                 encerra a sessão",
                            "/exit                 ends the session"
                        )
                    );
                    println!(
                        "{}",
                        render::dim(tr(
                            "Linhas vazias são ignoradas.",
                            "Empty lines are ignored."
                        ))
                    );
                }
                "/novo" => {
                    session = None;
                    println!(
                        "{}",
                        render::dim(tr("Nova conversa pronta.", "New conversation ready."))
                    );
                }
                "/modo" if argument.is_empty() => {
                    println!("{}", trf!("modo {mode}", "mode {mode}"));
                }
                "/modo" => match argument {
                    "auto" | "fast" | "think" | "private" => {
                        mode = argument.to_string();
                        println!(
                            "{}",
                            trf!("modo alterado para {mode}", "mode changed to {mode}")
                        );
                    }
                    _ => eprintln!(
                        "{}",
                        trf!(
                            "Use /modo auto, /modo fast, /modo think ou /modo private.",
                            "Use /mode auto, /mode fast, /mode think or /mode private."
                        )
                    ),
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
                    Err(error) => eprintln!("{}", trf!("erro: {error}", "error: {error}")),
                },
                "/agentes" => match api.get("/v1/agent-runs").await {
                    Ok(runs) => print!("{}", attach::runs_listing(&runs)),
                    Err(error) => eprintln!("{}", trf!("erro: {error}", "error: {error}")),
                },
                "/delegar" => {
                    let mut args = argument.splitn(3, char::is_whitespace);
                    let project = args.next().unwrap_or("").trim();
                    let agent = args.next().unwrap_or("").trim();
                    let objective = args.next().unwrap_or("").trim();
                    if project.is_empty() || agent.is_empty() || objective.is_empty() {
                        eprintln!("{}", trf!("Uso: /delegar ID-DO-PROJETO|scratchpad claude|codex|opencode|agy objetivo", "Usage: /delegate PROJECT-ID|scratchpad claude|codex|opencode|agy goal"));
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
                                    "{}",
                                    trf!(
                                        "Delegado {} em {} · sessão {} · terminal {}",
                                        "Delegated {} in {} · session {} · terminal {}",
                                        result
                                            .get("agent")
                                            .and_then(Value::as_str)
                                            .unwrap_or(agent),
                                        result
                                            .get("project")
                                            .and_then(Value::as_str)
                                            .unwrap_or(project),
                                        result.get("runId").and_then(Value::as_str).unwrap_or("?"),
                                        result
                                            .get("terminalId")
                                            .and_then(Value::as_str)
                                            .unwrap_or("?")
                                    )
                                );
                                for warning in result
                                    .get("warnings")
                                    .and_then(Value::as_array)
                                    .into_iter()
                                    .flatten()
                                    .filter_map(Value::as_str)
                                {
                                    eprintln!(
                                        "{}",
                                        render::dim(&trf!(
                                            "aviso: {warning}",
                                            "warning: {warning}"
                                        ))
                                    );
                                }
                                println!("{}", trf!("Use /agentes para acompanhar e /anexar para falar com o agente.", "Use /agents to follow along and /attach to talk to the agent."));
                            }
                            Err(error) => eprintln!("{}", trf!("erro: {error}", "error: {error}")),
                        }
                    }
                }
                "/anexar" => match api.get("/v1/agent-runs").await {
                    Ok(runs) => {
                        let terminals = api.get("/v1/terminals").await.unwrap_or(Value::Null);
                        match attach::resolve_terminal(&runs, &terminals, nonempty(argument)) {
                            Ok(terminal) => {
                                if let Err(error) = attach::attach(api, &terminal).await {
                                    eprintln!("{}", trf!("erro: {error}", "error: {error}"));
                                }
                            }
                            Err(error) => eprintln!("{error}"),
                        }
                    }
                    Err(error) => eprintln!("{}", trf!("erro: {error}", "error: {error}")),
                },
                "/relatorio" => {
                    if argument.is_empty() {
                        eprintln!(
                            "{}",
                            trf!("Uso: /relatorio ID-DA-SESSAO", "Usage: /report SESSION-ID")
                        );
                    } else {
                        match resolve_run_id(api, argument).await {
                            Ok(id) => match api.get(&format!("/v1/agent-runs/{id}/report")).await {
                                Ok(report) => println!(
                                    "{}",
                                    serde_json::to_string_pretty(&report).unwrap_or_default()
                                ),
                                Err(error) => {
                                    eprintln!("{}", trf!("erro: {error}", "error: {error}"))
                                }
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
                        eprintln!(
                            "{}",
                            trf!(
                                "Uso: /feedback ID-DA-SESSAO orientação para o agente",
                                "Usage: /feedback SESSION-ID guidance for the agent"
                            )
                        );
                    } else {
                        match resolve_run_id(api, id).await {
                            Ok(id) => match api
                                .post(
                                    &format!("/v1/agent-runs/{id}/feedback"),
                                    json!({ "text": text }),
                                )
                                .await
                            {
                                Ok(_) => println!(
                                    "{}",
                                    trf!(
                                        "Orientação enviada ao agente.",
                                        "Guidance sent to the agent."
                                    )
                                ),
                                Err(error) => {
                                    eprintln!("{}", trf!("erro: {error}", "error: {error}"))
                                }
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
                        eprintln!(
                            "{}",
                            trf!(
                                "Uso: /handoff ID-DA-SESSAO claude|codex|opencode|agy",
                                "Usage: /handoff SESSION-ID claude|codex|opencode|agy"
                            )
                        );
                    } else {
                        match resolve_run_id(api, wanted).await {
                            Ok(id) => {
                                if agent == "agy" {
                                    eprintln!("{}", trf!("AVISO: Antigravity ignora prompts de permissão; revise o diff e os commits antes de aceitar.", "WARNING: Antigravity ignores permission prompts; review the diff and the commits before accepting."));
                                }
                                match api
                                    .post(
                                        &format!("/v1/agent-runs/{id}/handoff"),
                                        json!({ "agent": agent }),
                                    )
                                    .await
                                {
                                    Ok(result) => println!(
                                        "{}",
                                        trf!(
                                            "Continuação iniciada · sessão {} · terminal {}",
                                            "Continuation started · session {} · terminal {}",
                                            result
                                                .pointer("/run/id")
                                                .and_then(Value::as_str)
                                                .unwrap_or("?"),
                                            result
                                                .get("terminalId")
                                                .and_then(Value::as_str)
                                                .unwrap_or("?")
                                        )
                                    ),
                                    Err(error) => {
                                        eprintln!("{}", trf!("erro: {error}", "error: {error}"))
                                    }
                                }
                            }
                            Err(error) => eprintln!("{error}"),
                        }
                    }
                }
                "/aceitar" | "/descartar" => {
                    if argument.is_empty() {
                        eprintln!(
                            "{}",
                            trf!("Uso: {typed} ID-DA-SESSAO", "Usage: {typed} SESSION-ID")
                        );
                    } else {
                        match resolve_run_id(api, argument).await {
                            Ok(id) => {
                                let accepted = command == "/aceitar";
                                let confirmed = if accepted {
                                    true
                                } else {
                                    match ask_line(tr("Isso descarta mudanças do agente. Digite DESCARTAR para confirmar: ", "This discards the agent's changes. Type DISCARD to confirm: ")) {
                                        Ok(answer) => {
                                            println!("");
                                            matches!(answer.as_str(), "DESCARTAR" | "DISCARD")
                                        }
                                        Err(error) => {
                                            eprintln!("{}", trf!("erro: {error}", "error: {error}"));
                                            false
                                        }
                                    }
                                };
                                if !confirmed {
                                    println!(
                                        "{}",
                                        trf!("Descartar cancelado.", "Discard cancelled.")
                                    );
                                    continue;
                                }
                                match api.post(&format!("/v1/agent-runs/{id}/review"), json!({ "decision": if accepted { "accepted" } else { "discarded" }, "confirm": !accepted })).await {
                                    Ok(result) if accepted => {
                                        let branch = result.pointer("/outcome/branch").and_then(Value::as_str).unwrap_or(tr("branch atual", "current branch"));
                                        println!("{}", trf!("Revisão aceita em {branch}. O Lumard registrou a decisão; nenhum merge foi feito.", "Review accepted on {branch}. Lumard recorded the decision; nothing was merged."));
                                    }
                                    Ok(_) => println!("{}", trf!("Mudanças descartadas; o Lumard salvou o patch de backup.", "Changes discarded; Lumard saved the backup patch.")),
                                    Err(error) => eprintln!("{}", trf!("erro: {error}", "error: {error}")),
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
                        eprintln!(
                            "{}",
                            trf!(
                                "Uso: /checks ID-DA-SESSAO ou /verificar ID-DA-SESSAO N",
                                "Usage: /checks SESSION-ID or /verify SESSION-ID N"
                            )
                        );
                    } else {
                        match resolve_run_id(api, wanted).await {
                            Ok(id) => match api.get(&format!("/v1/agent-runs/{id}/checks")).await {
                                Ok(result) => {
                                    let checks = result
                                        .get("checks")
                                        .and_then(Value::as_array)
                                        .cloned()
                                        .unwrap_or_default();
                                    if command == "/checks" {
                                        if checks.is_empty() {
                                            println!("{}", trf!("O projeto não declara verificações compatíveis.", "The project does not declare compatible checks."));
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
                                        println!("{}", trf!("Use /verificar {wanted} N para executar uma da lista.", "Use /verify {wanted} N to run one from the list."));
                                    } else if let Ok(index) = check_number.parse::<usize>() {
                                        let Some(check) = index
                                            .checked_sub(1)
                                            .and_then(|index| checks.get(index))
                                        else {
                                            eprintln!("{}", trf!("Número inválido; rode /checks {wanted} para ver as opções.", "Invalid number; run /checks {wanted} to see the options."));
                                            continue;
                                        };
                                        let check_id =
                                            check.get("id").and_then(Value::as_str).unwrap_or("");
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
                                                        .unwrap_or(tr("verificação", "check")),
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
                                            Err(error) => eprintln!(
                                                "{}",
                                                trf!("erro: {error}", "error: {error}")
                                            ),
                                        }
                                    } else {
                                        eprintln!(
                                            "{}",
                                            trf!(
                                                "Uso: /verificar ID-DA-SESSAO N",
                                                "Usage: /verify SESSION-ID N"
                                            )
                                        );
                                    }
                                }
                                Err(error) => {
                                    eprintln!("{}", trf!("erro: {error}", "error: {error}"))
                                }
                            },
                            Err(error) => eprintln!("{error}"),
                        }
                    }
                }
                "/aprovar" => {
                    let id = nonempty(argument).map(str::to_string);
                    if let Err(error) = answer_prompt(id, "approve", false, None, false).await {
                        eprintln!("{}", trf!("erro: {error}", "error: {error}"));
                    }
                }
                "/negar" => {
                    let id = nonempty(argument).map(str::to_string);
                    if let Err(error) = answer_prompt(id, "deny", true, None, false).await {
                        eprintln!("{}", trf!("erro: {error}", "error: {error}"));
                    }
                }
                _ => eprintln!(
                    "{}",
                    trf!(
                        "Comando desconhecido. Use /ajuda.",
                        "Unknown command. Use /help."
                    )
                ),
            }
            drop(suspension);
            if let Some(tui) = tui.as_mut() {
                tui.context_mut().mode = mode.clone();
                if command == "/novo" {
                    tui.context_mut().session = tr("nova", "new").to_string();
                }
                if command_output.is_empty() {
                    tui.push(
                        tr("Sistema", "System"),
                        trf!("{typed} concluído.", "{typed} done."),
                    );
                } else {
                    tui.push(tr("Sistema", "System"), command_output.join("\n"));
                }
                update_engineering_context(api, tui, &line).await;
            }
            continue;
        }
        if let Some(tui) = tui.as_mut() {
            tui.push(tr("Você", "You"), &line);
            let session_id = match session.clone() {
                Some(id) => id,
                None => {
                    let id = ask::new_session(api).await?;
                    save_last_session(&id);
                    tui.context_mut().session =
                        trf!("nova · {}", "new · {}", &id[..id.len().min(8)]);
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
                ask::Step::Failed(message) => {
                    tui.replace_last(&trf!("Erro: {message}", "Error: {message}"))
                }
                ask::Step::Ignore => {}
            })
            .await;
            match answer {
                Ok(answer) => {
                    tui.replace_last(&answer.content);
                    for (id, message) in &answer.pending {
                        tui.push(
                            tr("Sistema", "System"),
                            trf!(
                                "Aguardando GO ({}) · {message}",
                                "Waiting for GO ({}) · {message}",
                                &id[..id.len().min(8)]
                            ),
                        );
                    }
                    update_resolved_model(api, tui, &session_id).await;
                }
                Err(error) => tui.push(
                    tr("Sistema", "System"),
                    trf!("Erro: {error}", "Error: {error}"),
                ),
            }
        } else {
            match ask_once(api, &line, session.clone(), &mode).await {
                Ok(id) => session = Some(id),
                Err(error) => eprintln!("{}", trf!("erro: {error}", "error: {error}")),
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
        [] => Err(trf!(
            "Nenhuma sessão de agente começa com \"{prefix}\".",
            "No agent session starts with \"{prefix}\"."
        )),
        _ => Err(trf!(
            "Mais de uma sessão corresponde a \"{prefix}\"; informe mais caracteres.",
            "More than one session matches \"{prefix}\"; give more characters."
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
    println!(
        "{}",
        render::dim(tr("O agente está pedindo:", "The agent is asking:"))
    );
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
                tr(
                    "O agente quer criar um commit.",
                    "The agent wants to create a commit.",
                )
            } else {
                tr("Parece destrutivo.", "Looks destructive.")
            })
        );
        if confirm_text.is_none() {
            if !std::io::stdin().is_terminal() {
                return Err(if commit_request {
                    tr(
                        "Pedido de commit: passe --texto commitar.",
                        "Commit request: pass --text commit.",
                    )
                } else {
                    tr(
                        "Pedido destrutivo: rode num terminal ou passe --texto aprovar.",
                        "Destructive request: run it in a terminal or pass --text approve.",
                    )
                }
                .to_string());
            }
            confirm_text = Some(ask_line(if commit_request {
                tr(
                    "Digite \"commitar\" para continuar: ",
                    "Type \"commit\" to continue: ",
                )
            } else {
                tr(
                    "Digite \"aprovar\" para continuar: ",
                    "Type \"approve\" to continue: ",
                )
            })?);
        }
    } else if approving && !skip_question {
        if !std::io::stdin().is_terminal() {
            return Err(tr(
                "Sem terminal para perguntar; passe --sim se você já leu o pedido.",
                "No terminal to ask in; pass --yes if you already read the request.",
            )
            .to_string());
        }
        if !matches!(
            ask_line(tr("Aprovar? [s/N] ", "Approve? [y/N] "))?
                .to_lowercase()
                .as_str(),
            "s" | "sim" | "y" | "yes"
        ) {
            println!("{}", trf!("Nada foi enviado.", "Nothing was sent."));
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
            tr("Negado.", "Denied.")
        } else if allow_session {
            tr(
                "Commits autorizados nesta sessão.",
                "Commits allowed in this session.",
            )
        } else {
            tr("Aprovado.", "Approved.")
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
            println!("{}", trf!("Login apagado.", "Login deleted."));
            Ok(())
        }
        Command::Ping => {
            let api = api()?;
            let started = std::time::Instant::now();
            api.get("/health").await?;
            api.get("/v1/state").await?;
            let elapsed = started.elapsed();
            sync_language(&api).await;
            println!("ok · {} · {} ms", api.settings.url, elapsed.as_millis());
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
        Command::Chat { mode } => {
            let api = api()?;
            sync_language(&api).await;
            chat(&api, &mode).await
        }
        Command::Status => {
            let api = api()?;
            sync_language(&api).await;
            let report = api.get("/v1/system/sitrep").await?;
            if let Some(spoken) = report.get("spoken").and_then(Value::as_str) {
                println!("{spoken}");
            }
            let count = |key: &str| report.get(key).and_then(Value::as_u64).unwrap_or(0);
            println!(
                "{}",
                render::dim(&trf!(
                    "{} tarefas abertas · {} lembretes · {} aguardando GO",
                    "{} open tasks · {} reminders · {} waiting for GO",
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
                .unwrap_or(tr("ação confirmada", "action confirmed"));
            println!("GO: {description}");
            Ok(())
        }
        Command::Nogo { id } => {
            let api = api()?;
            let id = resolve_prefix(&pending_ids(&api).await?, &id)?;
            api.post(&format!("/v1/confirmations/{id}/reject"), json!({}))
                .await?;
            println!("{}", trf!("NO-GO registrado.", "NO-GO recorded."));
            Ok(())
        }
        Command::Protocolo { id: None } => {
            let listing = api()?.get("/v1/protocols").await?;
            for (title, key) in [
                (tr("Padrão", "Built-in"), "builtin"),
                (tr("Seus", "Yours"), "custom"),
            ] {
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
                eprintln!("{}", trf!("AVISO: Antigravity inicia com --dangerously-skip-permissions; comandos destrutivos podem executar sem confirmação.", "WARNING: Antigravity starts with --dangerously-skip-permissions; destructive commands may run without confirmation."));
            }
            let result = api()?
                .post_long(
                    &format!("/v1/agent-runs/{}/handoff", url_component(&id)),
                    json!({ "agent": agente }),
                )
                .await?;
            let run = result.get("run").cloned().unwrap_or(Value::Null);
            println!(
                "{}",
                trf!(
                    "Continuação iniciada com {} · sessão {} · terminal {}",
                    "Continuation started with {} · session {} · terminal {}",
                    run.get("agent").and_then(Value::as_str).unwrap_or(&agente),
                    run.get("id").and_then(Value::as_str).unwrap_or("?"),
                    result
                        .get("terminalId")
                        .and_then(Value::as_str)
                        .unwrap_or("?")
                )
            );
            for warning in result
                .get("warnings")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                eprintln!(
                    "{}",
                    render::dim(&trf!("aviso: {warning}", "warning: {warning}"))
                );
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
                return Err(tr(
                    "Use --ligar-deps ou --sem-ligar-deps, não ambos.",
                    "Use --link-deps or --no-link-deps, not both.",
                )
                .to_string());
            }
            if auto && agente == "agy" {
                eprintln!("{}", trf!("AVISO: Antigravity inicia com --dangerously-skip-permissions; comandos destrutivos podem executar sem confirmação. Revise o diff e os commits antes de aceitar.", "WARNING: Antigravity starts with --dangerously-skip-permissions; destructive commands may run without confirmation. Review the diff and the commits before accepting."));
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
                "{}",
                trf!(
                    "{} iniciado em {} · sessão {}{}",
                    "{} started in {} · session {}{}",
                    text("agent"),
                    text("project"),
                    text("runId"),
                    started
                        .get("worktreePath")
                        .and_then(Value::as_str)
                        .map(|path| format!(" · worktree {path}"))
                        .unwrap_or_default()
                )
            );
            for warning in started
                .get("warnings")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                eprintln!(
                    "{}",
                    render::dim(&trf!("aviso: {warning}", "warning: {warning}"))
                );
            }
            println!(
                "{}",
                render::dim(tr(
                    "Acompanhe com `lumard agentes` e `lumard attach`.",
                    "Follow along with `lumard agents` and `lumard attach`."
                ))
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
                println!("{}", trf!("Nenhuma tarefa aberta.", "No open tasks."));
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
                "{}",
                trf!(
                    "Tarefa criada: {}",
                    "Task created: {}",
                    created.get("title").and_then(Value::as_str).unwrap_or("?")
                )
            );
            Ok(())
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    match config::load_from(&config::config_path()).language {
        Some(language) => lumard_language::set_code(&language),
        None => lumard_language::set_from_system(),
    }
    let command = Cli::parse().command.unwrap_or_else(|| Command::Chat {
        mode: "auto".to_string(),
    });
    match run(command).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}", trf!("erro: {error}", "error: {error}"));
            ExitCode::FAILURE
        }
    }
}
