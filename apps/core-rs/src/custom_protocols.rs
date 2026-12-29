use lumard_language::{tr, trf};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::server::routes_tools::execute_audited_tool;
use crate::server::SharedState;
use crate::tool_sdk::ToolOutcome;
use crate::util::now;
use crate::voice_intents;

const SETTINGS_KEY: &str = "protocols.custom";
const MAX_PROTOCOLS: usize = 12;
const MAX_PHRASES: usize = 5;
const MAX_STEPS: usize = 8;
const APPS: [&str; 6] = [
    "spotify", "obsidian", "discord", "firefox", "chrome", "code",
];
const MEDIA_ACTIONS: [&str; 4] = ["pause", "resume", "next", "previous"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProtocolStep {
    pub tool: String,
    pub input: Value,
}

/// A saved sequence of local-control actions the user can start by saying one
/// of its phrases (or from the app). Steps are limited to a short allowlist
/// of tools and run through the same audited, `localControl`-gated path as
/// any other call — saving or deleting one is itself a `write` that waits
/// for a GO.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CustomProtocol {
    pub id: String,
    pub name: String,
    pub phrases: Vec<String>,
    pub steps: Vec<ProtocolStep>,
}

fn clean_step(step: &ProtocolStep) -> Result<ProtocolStep, String> {
    let text = |key: &str| step.input.get(key).and_then(Value::as_str).map(str::trim);
    let input = match step.tool.as_str() {
        "desktop.open_app" => {
            let app = text("app").map(str::to_ascii_lowercase).unwrap_or_default();
            if !APPS.contains(&app.as_str()) {
                return Err(trf!("app inválido: escolha entre {}", "invalid app: choose one of {}", APPS.join(", ")));
            }
            json!({ "app": app })
        }
        "media.play_playlist" => {
            let playlist = text("playlist").unwrap_or_default();
            if playlist.is_empty() || playlist.chars().count() > 100 {
                return Err(tr("playlist deve ter entre 1 e 100 caracteres", "playlist must have between 1 and 100 characters").to_string());
            }
            json!({ "playlist": playlist })
        }
        "media.control" => {
            let action = text("action").unwrap_or_default();
            if !MEDIA_ACTIONS.contains(&action) {
                return Err(trf!("ação de mídia inválida: {}", "invalid media action: {}", MEDIA_ACTIONS.join(", ")));
            }
            json!({ "action": action })
        }
        "desktop.open_url" => {
            if let Some(url) = text("url").filter(|url| !url.is_empty()) {
                json!({ "url": crate::local::web_sites::validate_https_url(url).map_err(str::to_string)? })
            } else {
                let site = text("site").unwrap_or_default();
                if !crate::local::web_sites::SITES.contains(&site) {
                    return Err(trf!("site inválido: escolha entre {}", "invalid site: choose one of {}", crate::local::web_sites::SITES.join(", ")));
                }
                let query = text("query").unwrap_or_default();
                if query.chars().count() > 200 {
                    return Err(tr("query deve ter até 200 caracteres", "query must have up to 200 characters").to_string());
                }
                json!({ "site": site, "query": query })
            }
        }
        "desktop.focus_window" => {
            let app = text("app").unwrap_or_default();
            if app.is_empty() || app.chars().count() > 80 {
                return Err(tr("app deve ter entre 1 e 80 caracteres", "app must have between 1 and 80 characters").to_string());
            }
            json!({ "app": app })
        }
        "desktop.set_workspace" => {
            let number = step.input.get("number").and_then(Value::as_u64).filter(|n| (1..=20).contains(n));
            let Some(number) = number else {
                return Err(tr("number deve estar entre 1 e 20", "number must be between 1 and 20").to_string());
            };
            json!({ "number": number })
        }
        "agent.open_project" => {
            let agent = text("agent").unwrap_or_default();
            if !["claude", "codex", "opencode", "agy"].contains(&agent) {
                return Err(tr("agent inválido: claude, codex, opencode ou agy", "invalid agent: claude, codex, opencode or agy").to_string());
            }
            let project = text("projectName").unwrap_or_default();
            if project.is_empty() || project.chars().count() > 80 {
                return Err(tr("projectName deve ter entre 1 e 80 caracteres", "projectName must have between 1 and 80 characters").to_string());
            }
            let mut cleaned = json!({ "agent": agent, "projectName": project });
            if let Some(repo) = text("repo").filter(|repo| !repo.is_empty()) {
                if repo.chars().count() > 80 {
                    return Err(tr("repo deve ter até 80 caracteres", "repo must have up to 80 characters").to_string());
                }
                cleaned["repo"] = json!(repo);
            }
            if let Some(prompt) = text("prompt").filter(|prompt| !prompt.is_empty()) {
                if prompt.chars().count() > 500 {
                    return Err(tr("prompt deve ter até 500 caracteres", "prompt must have up to 500 characters").to_string());
                }
                cleaned["prompt"] = json!(prompt);
            }
            cleaned
        }
        other => {
            return Err(trf!("passo não permitido: {other}. Use desktop.open_app, desktop.open_url, desktop.focus_window, desktop.set_workspace, agent.open_project, media.play_playlist ou media.control", "step not allowed: {other}. Use desktop.open_app, desktop.open_url, desktop.focus_window, desktop.set_workspace, agent.open_project, media.play_playlist or media.control"
            ))
        }
    };
    Ok(ProtocolStep {
        tool: step.tool.clone(),
        input,
    })
}

/// Normalizes and checks a protocol before it is stored. Phrases are kept in
/// their spoken form (accents folded, wake word and filler trimmed) so the
/// voice match is a plain comparison, and may not shadow a built-in command.
pub fn validate(protocol: &CustomProtocol) -> Result<CustomProtocol, String> {
    let id = protocol.id.trim().to_ascii_lowercase();
    if id.is_empty()
        || id.len() > 32
        || !id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return Err(tr(
            "id deve ter de 1 a 32 caracteres: letras minúsculas, números e _",
            "id must have 1 to 32 characters: lowercase letters, numbers and _",
        )
        .to_string());
    }
    let name = protocol.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 40 {
        return Err(tr(
            "name deve ter entre 1 e 40 caracteres",
            "name must have between 1 and 40 characters",
        )
        .to_string());
    }
    let mut phrases: Vec<String> = Vec::new();
    for raw in &protocol.phrases {
        let spoken = voice_intents::phrase(raw);
        if spoken.is_empty() {
            continue;
        }
        if voice_intents::parse(&spoken).is_some() {
            return Err(trf!(
                "a frase \"{raw}\" já é um comando do Lumard",
                "the phrase \"{raw}\" is already a Lumard command"
            ));
        }
        if !phrases.contains(&spoken) {
            phrases.push(spoken);
        }
    }
    if phrases.is_empty() || phrases.len() > MAX_PHRASES {
        return Err(trf!(
            "informe de 1 a {MAX_PHRASES} frases de ativação",
            "give 1 to {MAX_PHRASES} trigger phrases"
        ));
    }
    if protocol.steps.is_empty() || protocol.steps.len() > MAX_STEPS {
        return Err(trf!(
            "informe de 1 a {MAX_STEPS} passos",
            "give 1 to {MAX_STEPS} steps"
        ));
    }
    let steps = protocol
        .steps
        .iter()
        .enumerate()
        .map(|(index, step)| {
            clean_step(step)
                .map_err(|error| trf!("passo {}: {error}", "step {}: {error}", index + 1))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(CustomProtocol {
        id,
        name,
        phrases,
        steps,
    })
}

pub fn load(conn: &Connection) -> Vec<CustomProtocol> {
    conn.query_row(
        "SELECT value_json FROM settings WHERE key=?1",
        params![SETTINGS_KEY],
        |row| row.get::<_, String>(0),
    )
    .ok()
    .and_then(|raw| serde_json::from_str(&raw).ok())
    .unwrap_or_default()
}

fn store(conn: &Connection, protocols: &[CustomProtocol]) -> Result<(), String> {
    conn.execute(
        "INSERT INTO settings (key, value_json, sensitivity, updated_at) VALUES (?1, ?2, 'normal', ?3) ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json, updated_at=excluded.updated_at",
        params![SETTINGS_KEY, json!(protocols).to_string(), now()],
    )
    .map(|_| ())
    .map_err(|error| error.to_string())
}

/// Creates the protocol or replaces the one with the same id.
pub fn upsert(conn: &Connection, protocol: &CustomProtocol) -> Result<CustomProtocol, String> {
    let protocol = validate(protocol)?;
    let mut all = load(conn);
    for other in all.iter().filter(|other| other.id != protocol.id) {
        if let Some(shared) = protocol
            .phrases
            .iter()
            .find(|phrase| other.phrases.contains(phrase))
        {
            return Err(trf!(
                "a frase \"{shared}\" já ativa o protocolo {}",
                "the phrase \"{shared}\" already triggers the protocol {}",
                other.name
            ));
        }
    }
    match all.iter().position(|existing| existing.id == protocol.id) {
        Some(position) => all[position] = protocol.clone(),
        None if all.len() >= MAX_PROTOCOLS => {
            return Err(trf!(
                "limite de {MAX_PROTOCOLS} protocolos personalizados atingido",
                "limit of {MAX_PROTOCOLS} custom protocols reached"
            ))
        }
        None => all.push(protocol.clone()),
    }
    store(conn, &all)?;
    Ok(protocol)
}

pub fn delete(conn: &Connection, id: &str) -> Result<bool, String> {
    let mut all = load(conn);
    let before = all.len();
    all.retain(|protocol| protocol.id != id.trim().to_ascii_lowercase());
    if all.len() == before {
        return Ok(false);
    }
    store(conn, &all)?;
    Ok(true)
}

/// The protocol whose phrase the user just said — exactly, or followed by
/// more words ("protocolo estudo agora").
pub fn match_phrase(conn: &Connection, text: &str) -> Option<String> {
    let spoken = voice_intents::phrase(text);
    if spoken.is_empty() {
        return None;
    }
    load(conn).into_iter().find_map(|protocol| {
        protocol
            .phrases
            .iter()
            .any(|phrase| spoken == *phrase || spoken.starts_with(&format!("{phrase} ")))
            .then_some(protocol.id)
    })
}

pub struct ProtocolRun {
    pub name: String,
    pub done: usize,
    pub total: usize,
    pub first_error: Option<String>,
}

impl ProtocolRun {
    pub fn message(&self) -> String {
        match &self.first_error {
            None if self.total == 1 => trf!(
                "Protocolo {}: uma ação feita.",
                "Protocol {}: one action done.",
                self.name
            ),
            None => trf!(
                "Protocolo {}: {} ações feitas.",
                "Protocol {}: {} actions done.",
                self.name,
                self.total
            ),
            Some(error) => trf!(
                "Protocolo {}: fiz {} de {}. Falhou: {error}",
                "Protocol {}: did {} of {}. Failed: {error}",
                self.name,
                self.done,
                self.total
            ),
        }
    }
}

/// Runs each step in order through the audited tool path, so the
/// `localControl` gate, the `tool_calls` rows and the events are the same as
/// for an agent call. A failing step is reported and the rest still run.
pub async fn run(state: &SharedState, id: &str) -> Option<ProtocolRun> {
    let protocol = {
        let conn = state.db.lock().ok()?;
        load(&conn).into_iter().find(|protocol| protocol.id == id)?
    };
    let mut done = 0;
    let mut first_error = None;
    for step in &protocol.steps {
        match execute_audited_tool(state, &step.tool, step.input.clone(), None, None, false).await {
            Some((_, ToolOutcome::Ok { .. })) => done += 1,
            Some((_, ToolOutcome::Err { message, .. })) => {
                first_error.get_or_insert(message);
            }
            None => {
                first_error.get_or_insert_with(|| {
                    trf!("{} não está disponível", "{} is not available", step.tool)
                });
            }
        }
    }
    Some(ProtocolRun {
        name: protocol.name,
        done,
        total: protocol.steps.len(),
        first_error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let conn = Connection::open_in_memory().expect("memory db");
        conn.execute(
            "CREATE TABLE settings (key TEXT PRIMARY KEY NOT NULL, value_json TEXT NOT NULL, sensitivity TEXT NOT NULL, updated_at TEXT NOT NULL)",
            [],
        )
        .expect("table");
        conn
    }

    fn study() -> CustomProtocol {
        CustomProtocol {
            id: "Estudo".to_string(),
            name: " Estudo ".to_string(),
            phrases: vec![
                "Lumard, protocolo estudo!".to_string(),
                "modo estudo".to_string(),
            ],
            steps: vec![
                ProtocolStep {
                    tool: "desktop.open_app".to_string(),
                    input: json!({ "app": "Obsidian", "extra": 1 }),
                },
                ProtocolStep {
                    tool: "media.play_playlist".to_string(),
                    input: json!({ "playlist": " lo-fi " }),
                },
            ],
        }
    }

    #[test]
    fn normalizes_ids_phrases_and_step_inputs() {
        let cleaned = validate(&study()).expect("valid");
        assert_eq!(cleaned.id, "estudo");
        assert_eq!(cleaned.name, "Estudo");
        assert_eq!(cleaned.phrases, vec!["protocolo estudo", "modo estudo"]);
        assert_eq!(cleaned.steps[0].input, json!({ "app": "obsidian" }));
        assert_eq!(cleaned.steps[1].input, json!({ "playlist": "lo-fi" }));
    }

    #[test]
    fn composes_desktop_and_agent_steps_with_validated_inputs() {
        let mut protocol = study();
        protocol.steps = vec![
            ProtocolStep {
                tool: "desktop.set_workspace".into(),
                input: json!({ "number": 2 }),
            },
            ProtocolStep {
                tool: "desktop.open_url".into(),
                input: json!({ "site": "github", "query": "  lumard  " }),
            },
            ProtocolStep {
                tool: "desktop.open_url".into(),
                input: json!({ "url": "https://example.com/a" }),
            },
            ProtocolStep {
                tool: "desktop.focus_window".into(),
                input: json!({ "app": "navegador" }),
            },
            ProtocolStep {
                tool: "agent.open_project".into(),
                input: json!({ "agent": "claude", "projectName": "Clínica", "repo": "api", "extra": "x" }),
            },
        ];
        let cleaned = validate(&protocol).expect("valid");
        assert_eq!(
            cleaned.steps[1].input,
            json!({ "site": "github", "query": "lumard" })
        );
        assert_eq!(
            cleaned.steps[4].input,
            json!({ "agent": "claude", "projectName": "Clínica", "repo": "api" })
        );

        for bad in [
            ProtocolStep {
                tool: "desktop.open_url".into(),
                input: json!({ "url": "javascript:alert(1)" }),
            },
            ProtocolStep {
                tool: "desktop.open_url".into(),
                input: json!({ "url": "http://example.com" }),
            },
            ProtocolStep {
                tool: "desktop.open_url".into(),
                input: json!({ "site": "tiktok" }),
            },
            ProtocolStep {
                tool: "desktop.set_workspace".into(),
                input: json!({ "number": 99 }),
            },
            ProtocolStep {
                tool: "desktop.focus_window".into(),
                input: json!({ "app": "" }),
            },
            ProtocolStep {
                tool: "agent.open_project".into(),
                input: json!({ "agent": "bash", "projectName": "x" }),
            },
        ] {
            let mut protocol = study();
            protocol.steps = vec![bad];
            assert!(validate(&protocol).is_err());
        }
    }

    #[test]
    fn rejects_steps_outside_the_allowlist_and_bad_inputs() {
        let mut protocol = study();
        protocol.steps[0].tool = "filesystem.write_file".to_string();
        assert!(validate(&protocol).expect_err("tool").contains("passo 1"));
        let mut protocol = study();
        protocol.steps[0].input = json!({ "app": "rm -rf ~" });
        assert!(validate(&protocol).is_err());
        let mut protocol = study();
        protocol.steps.clear();
        assert!(validate(&protocol).is_err());
        let mut protocol = study();
        protocol.id = "com espaço".to_string();
        assert!(validate(&protocol).is_err());
    }

    #[test]
    fn refuses_phrases_that_shadow_built_in_commands() {
        let mut protocol = study();
        protocol.phrases = vec!["protocolo foco".to_string()];
        assert!(validate(&protocol)
            .expect_err("builtin")
            .contains("já é um comando"));
        protocol.phrases = vec!["pausa".to_string()];
        assert!(validate(&protocol).is_err());
    }

    #[test]
    fn stores_matches_and_deletes() {
        let conn = conn();
        upsert(&conn, &study()).expect("saved");
        assert_eq!(
            match_phrase(&conn, "Lumard, protocolo estudo"),
            Some("estudo".to_string())
        );
        assert_eq!(
            match_phrase(&conn, "modo estudo agora"),
            Some("estudo".to_string())
        );
        assert_eq!(match_phrase(&conn, "modo estudar muito"), None);
        let mut other = study();
        other.id = "outro".to_string();
        assert!(upsert(&conn, &other)
            .expect_err("shared phrase")
            .contains("já ativa"));
        let mut renamed = study();
        renamed.name = "Estudo 2".to_string();
        upsert(&conn, &renamed).expect("replaces");
        assert_eq!(load(&conn).len(), 1);
        assert!(delete(&conn, "ESTUDO").expect("delete"));
        assert!(!delete(&conn, "estudo").expect("delete again"));
        assert_eq!(match_phrase(&conn, "modo estudo"), None);
    }

    #[test]
    fn caps_how_many_protocols_can_exist() {
        let conn = conn();
        for index in 0..MAX_PROTOCOLS {
            let mut protocol = study();
            protocol.id = format!("p{index}");
            protocol.phrases = vec![format!("protocolo teste{index}x")];
            upsert(&conn, &protocol).expect("within the cap");
        }
        let mut extra = study();
        extra.id = "extra".to_string();
        extra.phrases = vec!["protocolo extra".to_string()];
        assert!(upsert(&conn, &extra).expect_err("cap").contains("limite"));
    }

    #[test]
    fn words_the_run_summary() {
        let ok = ProtocolRun {
            name: "Estudo".into(),
            done: 2,
            total: 2,
            first_error: None,
        };
        assert_eq!(ok.message(), "Protocolo Estudo: 2 ações feitas.");
        let single = ProtocolRun {
            name: "Som".into(),
            done: 1,
            total: 1,
            first_error: None,
        };
        assert_eq!(single.message(), "Protocolo Som: uma ação feita.");
        let partial = ProtocolRun {
            name: "Estudo".into(),
            done: 1,
            total: 2,
            first_error: Some("Controle local desativado.".into()),
        };
        assert_eq!(
            partial.message(),
            "Protocolo Estudo: fiz 1 de 2. Falhou: Controle local desativado."
        );
    }
}
