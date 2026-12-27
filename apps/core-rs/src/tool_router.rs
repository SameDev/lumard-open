use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::llm::LlmToolDefinition;

/// Lets the model pull in a tool group the keyword routing didn't pick.
/// Handled inside the agent loop, never registered as a real tool.
pub const ENABLE_GROUP_TOOL: &str = "tools.enable_group";

struct ToolGroup {
    id: &'static str,
    label: &'static str,
    prefixes: &'static [&'static str],
    keywords: &'static [&'static str],
}

const GROUPS: &[ToolGroup] = &[
    ToolGroup {
        id: "screen_panel",
        label: "Mostrar um painel de texto na tela de voz (status, números)",
        prefixes: &["voice.show_panel"],
        keywords: &["mostra na tela", "mostre na tela", "exibe na tela", "exiba na tela", "painel", "me mostra", "mostra pra mim", "mostra o status"],
    },
    ToolGroup {
        id: "math",
        label: "Matemática: calcular expressões e amostrar funções para gráficos",
        prefixes: &["math"],
        keywords: &["prisma", "matematica", "calculo", "equacao", "fracao", "adicao", "subtracao", "multiplicacao", "divisao", "porcentagem", "grafico", "derivada", "integral", "probabilidade", "quanto e", "quanto da", "calcule", "calcular", "seno", "cosseno", "tangente", "logaritmo"],
    },
    ToolGroup {
        id: "media_generation",
        label: "Gerar imagens, fala e vídeos com modelos OpenAI/Gemini",
        prefixes: &["media.generate", "media.get_result"],
        keywords: &["imagem", "imagens", "image", "video", "audio", "tts", "gerar", "gere", "ilustrac", "narra", "sora", "banana", "imagen"],
    },
    ToolGroup {
        id: "tasks",
        label: "Tarefas pessoais locais do Lumard: listar, criar e atualizar",
        prefixes: &["task"],
        keywords: &["tarefa", "task", "to do", "afazer", "pendenc"],
    },
    ToolGroup {
        id: "routine_alert",
        label: "Avisos recorrentes da rotina do usuário (acordar, treino, encerrar trabalho, dormir): listar, criar e pular o dia",
        prefixes: &["routine_alert"],
        keywords: &["rotina", "aviso", "avisos", "me avisa", "acordar", "dormir", "academia", "treino", "desacelerar", "pular o aviso"],
    },
    ToolGroup {
        id: "focus",
        label: "Sessões de foco do Lumard: planejar um bloco, iniciar, pausar, retomar, encerrar e ver quanto falta",
        prefixes: &["focus"],
        keywords: &["foco", "focar", "pomodoro", "ciclos", "bloco de trabalho", "quanto falta", "objetivo atual", "sessao de trabalho", "pausa longa", "descanso"],
    },
    ToolGroup {
        id: "agent",
        label: "Terminais e delegações de agentes de código (Claude Code, Codex, OpenCode, Antigravity)",
        prefixes: &["agent"],
        keywords: &["claude", "cloud", "caudi", "codex", "opencode", "agy", "antigravity", "terminal", "agente", "delega", "delegar", "delegação", "handoff", "continuar agente", "limite do agente", "limite de uso", "trocar agente", "implementa", "sessão do agente"],
    },
    ToolGroup {
        id: "code",
        label: "Código: ler, buscar, editar arquivos de um projeto cadastrado e rodar lint/build/testes",
        prefixes: &["code"],
        keywords: &["codigo", "implementa", "corrige", "conserta", "refator", "bug", "funcao", "componente", "teste", "lint", "build", "compila", "edita", "altera o arquivo"],
    },
    ToolGroup {
        id: "github",
        label: "GitHub: pull requests, issues e status de CI",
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
            "pipeline",
        ],
    },
    ToolGroup {
        id: "git",
        label: "Git local: status e diff do projeto",
        prefixes: &["git"],
        keywords: &[" git", "diff", "branch", "commit", "alterac"],
    },
    ToolGroup {
        id: "documents",
        label: "Documentos locais: pesquisa lexical em projetos e notas",
        prefixes: &["documents"],
        keywords: &["documento", "documentos", "manual", "documentação", "docs", "arquivo", "arquivos", "conteúdo do projeto"],
    },
    ToolGroup {
        id: "knowledge",
        label: "Conhecimento local: fontes, indexação, embeddings e grafo",
        prefixes: &["knowledge"],
        keywords: &["conhecimento local", "índice local", "indexar projetos", "grafo de código", "embeddings", "buscar nos projetos"],
    },
    ToolGroup {
        id: "obsidian",
        label: "Obsidian: pesquisar, ler e escrever notas",
        prefixes: &["obsidian"],
        keywords: &["obsidian", "nota", "vault", "anotac", "anote", "anota"],
    },
    ToolGroup {
        id: "telegram",
        label: "Telegram: status do bot, mensagens recebidas e envio",
        prefixes: &["telegram"],
        keywords: &["telegram"],
    },
    ToolGroup {
        id: "filesystem",
        label: "Arquivos locais: ler e escrever arquivos de texto",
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
            ".ts",
        ],
    },
    ToolGroup {
        id: "undo",
        label: "Desfazer: listar e reverter arquivos que o próprio Lumard criou ou alterou",
        prefixes: &["undo"],
        keywords: &["desfaz", "desfac", "desfeit", "reverte", "reverter", "reverta", "restaura", "versao anterior", "como estava", "volta atras"],
    },
    ToolGroup {
        id: "protocol",
        label: "Protocolos personalizados: criar, listar e apagar sequências de ações ativadas por uma frase",
        prefixes: &["protocol"],
        keywords: &["protocolo", "protocolos", "modo estudo", "rotina de voz", "quando eu disser"],
    },
    ToolGroup {
        id: "infra",
        label: "Infraestrutura: containers Docker (listar, processos, iniciar, parar, excluir), CasaOS, CPU, RAM, disco e rede, e processos da máquina (listar, encerrar)",
        prefixes: &["infra", "process"],
        keywords: &["docker", "container", "casaos", "tailscale", "tail scale", "teu scale", "servidor", "infra", "processo", "pid", "encerra", "mata o", "travou", "travado", "consumindo", "memoria", "cpu"],
    },
    ToolGroup {
        id: "power",
        label: "Energia do computador: desligar, reiniciar, suspender, agendar religamento, cancelar e ligar outros dispositivos (Wake-on-LAN)",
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
            "wake",
        ],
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
            .map(|group| format!("{} ({})", group.id, group.label))
            .collect::<Vec<_>>()
            .join("; ");
        visible.push(LlmToolDefinition {
            name: ENABLE_GROUP_TOOL.to_string(),
            description: format!("Carrega um grupo de ferramentas que não está visível agora; depois chame a ferramenta do grupo normalmente. Grupos: {catalog}."),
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
        return json!({ "ok": false, "code": "UNKNOWN_TOOL_GROUP", "message": "Grupo de ferramentas desconhecido." });
    }
    let names: Vec<&str> = all
        .iter()
        .filter(|tool| group_of(&tool.name) == Some(group))
        .map(|tool| tool.name.as_str())
        .collect();
    if names.is_empty() {
        return json!({ "ok": false, "code": "TOOL_GROUP_UNAVAILABLE", "message": "Esse grupo não tem ferramentas disponíveis nesta sessão (integração não configurada ou controle local desligado)." });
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
