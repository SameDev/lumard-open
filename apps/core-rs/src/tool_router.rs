use lumard_language::{tr, trf};
use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::llm::LlmToolDefinition;

/// Lets the model pull in a tool group the keyword routing didn't pick.
/// Handled inside the agent loop, never registered as a real tool.
pub const ENABLE_GROUP_TOOL: &str = "tools.enable_group";

struct ToolGroup {
    id: &'static str,
    /// Portuguese, then English.
    label: [&'static str; 2],
    prefixes: &'static [&'static str],
    keywords: &'static [&'static str],
}

const GROUPS: &[ToolGroup] = &[
    ToolGroup {
        id: "screen_panel",
        label: ["Mostrar um painel de texto na tela de voz (status, números)", "Show a text panel on the voice screen (status, numbers)"],
        prefixes: &["voice.show_panel"],
        keywords: &["mostra na tela", "mostre na tela", "exibe na tela", "exiba na tela", "painel", "me mostra", "mostra pra mim", "mostra o status", "show on screen", "on the screen", "show me", "panel"],
    },
    ToolGroup {
        id: "math",
        label: ["Matemática: calcular expressões e amostrar funções para gráficos", "Math: calculate expressions and sample functions for charts"],
        prefixes: &["math"],
        keywords: &["prisma", "matematica", "calculo", "equacao", "fracao", "adicao", "subtracao", "multiplicacao", "divisao", "porcentagem", "grafico", "derivada", "integral", "probabilidade", "quanto e", "quanto da", "calcule", "calcular", "seno", "cosseno", "tangente", "logaritmo", "math", "equation", "fraction", "percent", "derivative", "calculate", "how much is", "probability", "graph of", "logarithm", "cosine"],
    },
    ToolGroup {
        id: "media_generation",
        label: ["Gerar imagens, fala e vídeos com modelos OpenAI/Gemini", "Generate images, speech and videos with OpenAI/Gemini models"],
        prefixes: &["media.generate", "media.get_result"],
        keywords: &["imagem", "imagens", "image", "video", "audio", "tts", "gerar", "gere", "ilustrac", "narra", "sora", "banana", "imagen", "picture", "generate", " draw ", "illustrat", "narrat"],
    },
    ToolGroup {
        id: "tasks",
        label: ["Tarefas pessoais locais do Lumard: listar, criar e atualizar", "Lumard's local personal tasks: list, create and update"],
        prefixes: &["task"],
        keywords: &["tarefa", "task", "to do", "afazer", "pendenc", "todo list"],
    },
    ToolGroup {
        id: "routine_alert",
        label: ["Avisos recorrentes da rotina do usuário (acordar, treino, encerrar trabalho, dormir): listar, criar e pular o dia", "Recurring alerts for the user's routine (wake up, workout, end work, sleep): list, create and skip the day"],
        prefixes: &["routine_alert"],
        keywords: &["rotina", "aviso", "avisos", "me avisa", "acordar", "dormir", "academia", "treino", "desacelerar", "pular o aviso", "routine", "alert me", "notify me", "wake up", "bedtime", "workout", " gym ", "wind down", "skip the alert"],
    },
    ToolGroup {
        id: "focus",
        label: ["Sessões de foco do Lumard: planejar um bloco, iniciar, pausar, retomar, encerrar e ver quanto falta", "Lumard focus sessions: plan a block, start, pause, resume, finish and see how much time is left"],
        prefixes: &["focus"],
        keywords: &["foco", "focar", "pomodoro", "ciclos", "bloco de trabalho", "quanto falta", "objetivo atual", "sessao de trabalho", "pausa longa", "descanso", "focus", "cycles", "work block", "time is left", "time left", "current goal", "work session", "long break"],
    },
    ToolGroup {
        id: "agent",
        label: ["Terminais e delegações de agentes de código (Claude Code, Codex, OpenCode, Antigravity)", "Terminals and delegations for coding agents (Claude Code, Codex, OpenCode, Antigravity)"],
        prefixes: &["agent"],
        keywords: &["claude", "cloud", "caudi", "codex", "opencode", "agy", "antigravity", "terminal", "agente", "delega", "delegar", "delegação", "handoff", "continuar agente", "limite do agente", "limite de uso", "trocar agente", "implementa", "sessão do agente", "agent", "delegate", "usage limit", "implement"],
    },
    ToolGroup {
        id: "code",
        label: ["Código: ler, buscar, editar arquivos de um projeto cadastrado e rodar lint/build/testes", "Code: read, search and edit files of a registered project and run lint/build/tests"],
        prefixes: &["code"],
        keywords: &["codigo", "implementa", "corrige", "conserta", "refator", "bug", "funcao", "componente", "teste", "lint", "build", "compila", "edita", "altera o arquivo", "code", " fix", "refactor", " function", "component", " test", "compile", " edit "],
    },
    ToolGroup {
        id: "github",
        label: ["GitHub: pull requests, issues e status de CI", "GitHub: pull requests, issues and CI status"],
        prefixes: &["github"],
        keywords: &[
            "github",
            "github.com/",
            "/pull/",
            "pull request",
            " pr ",
            " prs ",
            "issue",
            " ci ",
            "checks",
            "pipeline"],
    },
    ToolGroup {
        id: "git",
        label: ["Git local: status e diff do projeto", "Local Git: project status and diff"],
        prefixes: &["git"],
        keywords: &[" git", "diff", "branch", "commit", "alterac", " changes ", " changed "],
    },
    ToolGroup {
        id: "documents",
        label: ["Documentos locais: pesquisa lexical em projetos e notas", "Local documents: lexical search in projects and notes"],
        prefixes: &["documents"],
        keywords: &["documento", "documentos", "manual", "documentação", "docs", "arquivo", "arquivos", "conteúdo do projeto", "document", " file ", " files "],
    },
    ToolGroup {
        id: "knowledge",
        label: ["Conhecimento local: fontes, indexação, embeddings e grafo", "Local knowledge: sources, indexing, embeddings and graph"],
        prefixes: &["knowledge"],
        keywords: &["conhecimento local", "índice local", "indexar projetos", "grafo de código", "embeddings", "buscar nos projetos", "local knowledge", "local index", "index projects", "index my projects", "code graph", "search my projects", "search the projects"],
    },
    ToolGroup {
        id: "obsidian",
        label: ["Obsidian: pesquisar, ler e escrever notas", "Obsidian: search, read and write notes"],
        prefixes: &["obsidian"],
        keywords: &["obsidian", "nota", "vault", "anotac", "anote", "anota", " note ", " notes ", "write down"],
    },
    ToolGroup {
        id: "telegram",
        label: ["Telegram: status do bot, mensagens recebidas e envio", "Telegram: bot status, received messages and sending"],
        prefixes: &["telegram"],
        keywords: &["telegram"],
    },
    ToolGroup {
        id: "filesystem",
        label: ["Arquivos locais: ler e escrever arquivos de texto", "Local files: read and write text files"],
        prefixes: &["filesystem"],
        keywords: &[
            "arquivo",
            "pasta",
            "diretorio",
            "~/",
            "/home",
            ".md",
            ".txt",
            ".json",
            ".rs",
            ".ts", " file ", " files ", "folder", "directory"],
    },
    ToolGroup {
        id: "undo",
        label: ["Desfazer: listar e reverter arquivos que o próprio Lumard criou ou alterou", "Undo: list and revert files Lumard itself created or changed"],
        prefixes: &["undo"],
        keywords: &["desfaz", "desfac", "desfeit", "reverte", "reverter", "reverta", "restaura", "versao anterior", "como estava", "volta atras", "undo", "revert", "restore", "previous version", "roll back", "rollback"],
    },
    ToolGroup {
        id: "protocol",
        label: ["Protocolos personalizados: criar, listar e apagar sequências de ações ativadas por uma frase", "Custom protocols: create, list and delete sequences of actions triggered by a phrase"],
        prefixes: &["protocol"],
        keywords: &["protocolo", "protocolos", "modo estudo", "rotina de voz", "quando eu disser", "protocol", "study mode", "when i say"],
    },
    ToolGroup {
        id: "infra",
        label: ["Infraestrutura: containers Docker (listar, processos, iniciar, parar, excluir), CasaOS, CPU, RAM, disco e rede, e processos da máquina (listar, encerrar)", "Infrastructure: Docker containers (list, processes, start, stop, delete), CasaOS, CPU, RAM, disk and network, and machine processes (list, end)"],
        prefixes: &["infra", "process"],
        keywords: &["docker", "container", "casaos", "tailscale", "tail scale", "teu scale", "servidor", "infra", "processo", "pid", "encerra", "mata o", "travou", "travado", "consumindo", "memoria", "cpu", "server", "process", " kill ", "stuck", "frozen", "consuming", "memory usage"],
    },
    ToolGroup {
        id: "power",
        label: ["Energia do computador: desligar, reiniciar, suspender, agendar religamento, cancelar e ligar outros dispositivos (Wake-on-LAN)", "Computer power: shut down, restart, suspend, schedule a power-on, cancel and wake other devices (Wake-on-LAN)"],
        prefixes: &["power"],
        keywords: &[
            "deslig",
            "reinicia",
            "reiniciar",
            "reboot",
            "suspend",
            "hibern",
            "liga o pc",
            "ligar o pc",
            "liga o computador",
            "acorda",
            "wake", "shut down", "shutdown", "turn off", "power off", "restart", " turn on the "],
    },
];

/// Groups a coding-project conversation almost always needs.
const PROJECT_GROUPS: &[&str] = &["git", "github", "agent", "code"];

pub(crate) fn normalize(text: &str) -> String {
    let folded: String = text
        .to_lowercase()
        .chars()
        .map(|character| match character {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'ê' | 'è' | 'ë' => 'e',
            'í' | 'î' | 'ì' | 'ï' => 'i',
            'ó' | 'ô' | 'õ' | 'ò' | 'ö' => 'o',
            'ú' | 'û' | 'ù' | 'ü' => 'u',
            'ç' => 'c',
            other => other,
        })
        .collect();
    let spaced: String = folded
        .chars()
        .map(|character| {
            if character.is_alphanumeric() || "~/.:".contains(character) {
                character
            } else {
                ' '
            }
        })
        .collect();
    format!(
        " {} ",
        spaced.split_whitespace().collect::<Vec<_>>().join(" ")
    )
}

/// Which optional groups this request plausibly needs, from its own words
/// (and the previous request's, for follow-ups like "e amanhã?").
pub fn groups_for(request_text: &str, in_project: bool) -> BTreeSet<&'static str> {
    let text = normalize(request_text);
    let mut groups: BTreeSet<&'static str> = GROUPS
        .iter()
        .filter(|group| group.keywords.iter().any(|keyword| text.contains(keyword)))
        .map(|group| group.id)
        .collect();
    if text.chars().any(|character| character.is_ascii_digit())
        && text.chars().any(|character| {
            matches!(
                character,
                '+' | '-' | '*' | '/' | '=' | '^' | '%' | '×' | '÷'
            )
        })
    {
        groups.insert("math");
    }
    if in_project {
        groups.extend(PROJECT_GROUPS);
    }
    groups
}

fn group_of(tool_name: &str) -> Option<&'static str> {
    let prefix = tool_name.split('.').next().unwrap_or(tool_name);
    GROUPS
        .iter()
        .find(|group| group.prefixes.contains(&prefix) || group.prefixes.contains(&tool_name))
        .map(|group| group.id)
}

pub fn group_id(id: &str) -> Option<&'static str> {
    GROUPS
        .iter()
        .find(|group| group.id == id)
        .map(|group| group.id)
}

/// The tools to show the model this round: everything outside the optional
/// groups, the active groups, and — while some group with tools is still
/// hidden — the `tools.enable_group` escape hatch listing what it can load.
pub fn visible_tools(
    all: &[LlmToolDefinition],
    active: &BTreeSet<&'static str>,
) -> Vec<LlmToolDefinition> {
    let mut visible: Vec<LlmToolDefinition> = all
        .iter()
        .filter(|tool| group_of(&tool.name).is_none_or(|group| active.contains(group)))
        .cloned()
        .collect();
    let hidden: Vec<&ToolGroup> = GROUPS
        .iter()
        .filter(|group| !active.contains(group.id))
        .filter(|group| {
            all.iter()
                .any(|tool| group_of(&tool.name) == Some(group.id))
        })
        .collect();
    if !hidden.is_empty() {
        let catalog = hidden
            .iter()
            .map(|group| format!("{} ({})", group.id, tr(group.label[0], group.label[1])))
            .collect::<Vec<_>>()
            .join("; ");
        visible.push(LlmToolDefinition {
            name: ENABLE_GROUP_TOOL.to_string(),
            description: trf!("Carrega um grupo de ferramentas que não está visível agora; depois chame a ferramenta do grupo normalmente. Grupos: {catalog}.", "Loads a tool group that is not visible now; then call the group's tool normally. Groups: {catalog}."),
            parameters: json!({
                "type": "object",
                "properties": { "group": { "type": "string", "enum": hidden.iter().map(|group| group.id).collect::<Vec<_>>() } },
                "required": ["group"],
                "additionalProperties": false
            }),
        });
    }
    visible
}

/// Result fed back to the model after it asks for a group.
pub fn enable_group_result(group: &str, all: &[LlmToolDefinition]) -> Value {
    if group_id(group).is_none() {
        return json!({ "ok": false, "code": "UNKNOWN_TOOL_GROUP", "message": tr("Grupo de ferramentas desconhecido.", "Unknown tool group.") });
    }
    let names: Vec<&str> = all
        .iter()
        .filter(|tool| group_of(&tool.name) == Some(group))
        .map(|tool| tool.name.as_str())
        .collect();
    if names.is_empty() {
        return json!({ "ok": false, "code": "TOOL_GROUP_UNAVAILABLE", "message": tr("Esse grupo não tem ferramentas disponíveis nesta sessão (integração não configurada ou controle local desligado).", "That group has no tools available in this session (integration not configured or local control turned off).") });
    }
    json!({ "ok": true, "group": group, "tools": names })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(name: &str) -> LlmToolDefinition {
        LlmToolDefinition {
            name: name.to_string(),
            description: String::new(),
            parameters: json!({}),
        }
    }

    fn catalog() -> Vec<LlmToolDefinition> {
        [
            "task.list",
            "task.create",
            "media.play_track",
            "desktop.open_app",
            "notify.alert_user",
            "github.list_issues",
            "obsidian.search_notes",
        ]
        .into_iter()
        .map(tool)
        .collect()
    }

    fn names(tools: &[LlmToolDefinition]) -> Vec<&str> {
        tools.iter().map(|tool| tool.name.as_str()).collect()
    }

    #[test]
    fn routes_by_the_words_of_the_request() {
        assert_eq!(
            groups_for("quais são meus afazeres?", false),
            BTreeSet::from(["tasks"])
        );
        assert_eq!(
            groups_for("toque Back in Black do AC/DC", false),
            BTreeSet::new()
        );
        assert_eq!(groups_for("que horas são?", false), BTreeSet::new());
        assert!(groups_for("tem alguma PR aberta?", false).contains("github"));
        assert!(groups_for("anota isso no Obsidian", false).contains("obsidian"));
        assert!(groups_for("inicia foco no projeto Alfa por 3 ciclos", false).contains("focus"));
        assert!(groups_for("quanto falta?", false).contains("focus"));
        let spoken = groups_for("lança um cloud para ver o que acontece no teu scale", false);
        assert!(spoken.contains("agent"));
        assert!(spoken.contains("infra"));
        assert!(groups_for("configura os avisos da minha rotina", false).contains("routine_alert"));
        assert_eq!(
            groups_for("cria uma tarefa pessoal de comprar ração", false),
            BTreeSet::from(["tasks"])
        );
        assert_eq!(
            groups_for("o que tenho de pendência?", false),
            BTreeSet::from(["tasks"])
        );
        assert!(!groups_for("toca isso todo dia pra fazer exercício", false).contains("tasks"));
        assert_eq!(
            groups_for("o que mudou?", true),
            BTreeSet::from(["agent", "code", "git", "github"])
        );
    }

    #[test]
    fn routes_english_requests() {
        assert_eq!(groups_for("what time is it?", false), BTreeSet::new());
        assert_eq!(
            groups_for("play Back in Black by AC/DC", false),
            BTreeSet::new()
        );
        assert!(groups_for("create a task to buy dog food", false).contains("tasks"));
        assert!(groups_for("how much time is left?", false).contains("focus"));
        assert!(groups_for("undo that change", false).contains("undo"));
        assert!(groups_for("which containers are stuck?", false).contains("infra"));
        assert!(groups_for("shut down the computer at 11", false).contains("power"));
        assert!(groups_for("write down this idea in my notes", false).contains("obsidian"));
    }

    #[test]
    fn shows_the_core_tools_plus_active_groups_and_the_escape_hatch() {
        let visible = visible_tools(&catalog(), &BTreeSet::from(["tasks"]));
        let visible_names = names(&visible);
        assert!(visible_names.contains(&"task.list"));
        assert!(visible_names.contains(&"media.play_track"));
        assert!(visible_names.contains(&"notify.alert_user"));
        assert!(!visible_names.contains(&"github.list_issues"));
        let enable = visible
            .iter()
            .find(|tool| tool.name == ENABLE_GROUP_TOOL)
            .expect("escape hatch");
        assert_eq!(
            enable.parameters["properties"]["group"]["enum"],
            json!(["github", "obsidian"])
        );
    }

    #[test]
    fn drops_the_escape_hatch_once_nothing_is_hidden() {
        let all = BTreeSet::from(["tasks", "github", "obsidian"]);
        assert!(!names(&visible_tools(&catalog(), &all)).contains(&ENABLE_GROUP_TOOL));
    }

    #[test]
    fn reports_what_a_loaded_group_contains() {
        assert_eq!(
            enable_group_result("github", &catalog())["tools"],
            json!(["github.list_issues"])
        );
        assert_eq!(
            enable_group_result("telegram", &catalog())["code"],
            "TOOL_GROUP_UNAVAILABLE"
        );
        assert_eq!(
            enable_group_result("nada", &catalog())["code"],
            "UNKNOWN_TOOL_GROUP"
        );
    }
}
