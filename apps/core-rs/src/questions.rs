use lumard_language::tr;
use serde_json::{json, Value};

use crate::llm::LlmToolDefinition;

/// Handled inside the agent loop, never registered as a real tool: the
/// question card is the reply, so the turn ends there and the user's answer
/// arrives as his next message.
pub const ASK_USER_TOOL: &str = "ask.user";

const MAX_QUESTIONS: usize = 4;
const MIN_OPTIONS: usize = 2;
const MAX_OPTIONS: usize = 6;

pub fn definition() -> LlmToolDefinition {
    LlmToolDefinition {
        name: ASK_USER_TOOL.to_string(),
        description: tr("Mostra ao usuário uma lista de perguntas com opções para ele marcar, e encerra a sua resposta até ele responder. Use SEMPRE que precisar perguntar algo a ele (escopo, escolha entre abordagens, confirmação de direção), em vez de escrever as perguntas no texto, e junte tudo numa única chamada. Não use para pedir permissão de leitura nem para o óbvio. Coloque a opção recomendada primeiro, com \"(Recomendado)\" no rótulo; o campo \"Outra resposta\" já existe.", "Shows the user a list of questions with options to pick, and ends your reply until they answer. ALWAYS use it when you need to ask them something (scope, choice between approaches, confirming a direction), instead of writing the questions in the text, and put everything in a single call. Do not use it to ask permission to read nor for the obvious. Put the recommended option first, with \"(Recommended)\" in the label; the \"Other answer\" field already exists.").to_string(),
        parameters: json!({
            "type": "object",
            "properties": {
                "questions": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": MAX_QUESTIONS,
                    "items": {
                        "type": "object",
                        "properties": {
                            "header": { "type": "string", "maxLength": 24, "description": tr("rótulo curto", "short label") },
                            "question": { "type": "string", "maxLength": 400 },
                            "multiSelect": { "type": "boolean" },
                            "options": {
                                "type": "array",
                                "minItems": MIN_OPTIONS,
                                "maxItems": MAX_OPTIONS,
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "label": { "type": "string", "maxLength": 80 },
                                        "description": { "type": "string", "maxLength": 240 }
                                    },
                                    "required": ["label"]
                                }
                            }
                        },
                        "required": ["question", "options"]
                    }
                }
            },
            "required": ["questions"],
            "additionalProperties": false
        }),
    }
}

fn clip(value: &str, max: usize) -> String {
    value.trim().chars().take(max).collect()
}

/// The fenced block the desktop turns into a card, or `None` when the
/// arguments don't hold at least one well-formed question.
pub fn render_block(arguments: &Value) -> Option<String> {
    let questions: Vec<Value> = arguments
        .get("questions")?
        .as_array()?
        .iter()
        .filter_map(|question| {
            let text = clip(question.get("question")?.as_str()?, 400);
            let options: Vec<Value> = question
                .get("options")?
                .as_array()?
                .iter()
                .filter_map(|option| {
                    let label = clip(option.get("label")?.as_str()?, 80);
                    if label.is_empty() {
                        return None;
                    }
                    let mut entry = json!({ "label": label });
                    if let Some(description) = option.get("description").and_then(Value::as_str) {
                        let description = clip(description, 240);
                        if !description.is_empty() {
                            entry["description"] = json!(description);
                        }
                    }
                    Some(entry)
                })
                .take(MAX_OPTIONS)
                .collect();
            if text.is_empty() || options.len() < MIN_OPTIONS {
                return None;
            }
            let mut entry = json!({
                "question": text,
                "options": options,
                "multiSelect": question.get("multiSelect").and_then(Value::as_bool).unwrap_or(false),
            });
            if let Some(header) = question.get("header").and_then(Value::as_str) {
                let header = clip(header, 24);
                if !header.is_empty() {
                    entry["header"] = json!(header);
                }
            }
            Some(entry)
        })
        .take(MAX_QUESTIONS)
        .collect();
    if questions.is_empty() {
        return None;
    }
    Some(format!(
        "```lumard-perguntas\n{}\n```",
        json!({ "questions": questions })
    ))
}

/// True when this assistant message already put questions to the user (the
/// card block, or a small model's text-only imitation of the call).
pub fn asked_questions(assistant_text: &str) -> bool {
    assistant_text.contains("```lumard-perguntas") || assistant_text.contains(ASK_USER_TOOL)
}

/// Small local models sometimes print the call as JSON text instead of
/// making it; recover the card from that so the reply isn't raw JSON.
pub fn block_from_text(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let trimmed = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .unwrap_or(trimmed);
    let trimmed = trimmed.strip_suffix("```").unwrap_or(trimmed).trim();
    let value: Value = serde_json::from_str(trimmed).ok()?;
    match value.get("tool").and_then(Value::as_str) {
        Some(ASK_USER_TOOL) => render_block(value.get("arguments").unwrap_or(&value)),
        None if value.get("questions").is_some() => render_block(&value),
        _ => None,
    }
}

const BLOCK_OPEN: &str = "```lumard-perguntas";

/// Telegram has no card, so the question block becomes a numbered list
/// the user can answer by typing the option number or text.
pub fn plain_text(reply: &str) -> String {
    let Some(start) = reply.find(BLOCK_OPEN) else {
        return reply.to_string();
    };
    let body_start = start + BLOCK_OPEN.len();
    let (json_text, end) = match reply[body_start..].find("```") {
        Some(offset) => (
            &reply[body_start..body_start + offset],
            body_start + offset + 3,
        ),
        None => (&reply[body_start..], reply.len()),
    };
    let Ok(value) = serde_json::from_str::<Value>(json_text.trim()) else {
        return reply.to_string();
    };
    let Some(questions) = value.get("questions").and_then(Value::as_array) else {
        return reply.to_string();
    };
    let list = questions
        .iter()
        .filter_map(|question| {
            let mut lines = vec![question.get("question")?.as_str()?.to_string()];
            for (index, option) in question.get("options")?.as_array()?.iter().enumerate() {
                let label = option.get("label")?.as_str()?;
                lines.push(match option.get("description").and_then(Value::as_str) {
                    Some(description) => format!("{}. {label} — {description}", index + 1),
                    None => format!("{}. {label}", index + 1),
                });
            }
            Some(lines.join("\n"))
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    format!("{}{list}{}", &reply[..start], &reply[end..])
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_a_block_the_desktop_can_parse() {
        let block = render_block(&json!({
            "questions": [{
                "header": "Escopo",
                "question": "Qual o foco?",
                "options": [{ "label": "Segurança (Recomendado)", "description": "gates" }, { "label": "Testes" }]
            }]
        }))
        .unwrap();
        assert!(block.starts_with("```lumard-perguntas\n"));
        assert!(block.contains("\"multiSelect\":false"));
        assert!(block.ends_with("\n```"));
    }

    #[test]
    fn drops_questions_without_two_usable_options() {
        assert!(render_block(
            &json!({ "questions": [{ "question": "x", "options": [{ "label": "só uma" }] }] })
        )
        .is_none());
        assert!(render_block(&json!({ "questions": [] })).is_none());
        assert!(render_block(&json!({})).is_none());
    }

    #[test]
    fn clips_long_text_to_what_the_card_accepts() {
        let long = "a".repeat(500);
        let block = render_block(&json!({
            "questions": [{ "question": long, "options": [{ "label": long }, { "label": "b" }] }]
        }))
        .unwrap();
        assert!(!block.contains(&"a".repeat(401)));
    }

    #[test]
    fn recovers_a_call_printed_as_text_and_detects_a_previous_ask() {
        let printed = "{\"tool\":\"ask.user\",\"questions\":[{\"question\":\"x?\",\"options\":[{\"label\":\"a\"},{\"label\":\"b\"}]}],\"otherAnswer\":\"y\"}";
        let block = block_from_text(printed).unwrap();
        assert!(block.starts_with("```lumard-perguntas"));
        assert!(block_from_text("{\"tool\":\"other\"}").is_none());
        assert!(block_from_text("texto comum").is_none());
        let bare = "```json\n{\"questions\":[{\"question\":\"x?\",\"options\":[{\"label\":\"a\"},{\"label\":\"b\"}]}]}\n```";
        assert!(block_from_text(bare)
            .unwrap()
            .starts_with("```lumard-perguntas"));
        assert!(asked_questions(&block));
        assert!(asked_questions(printed));
        assert!(!asked_questions("pronto"));
    }

    #[test]
    fn plain_text_turns_the_block_into_a_numbered_list() {
        let block = render_block(&json!({
            "questions": [{ "question": "Qual chat?", "options": [{ "label": "A", "description": "d" }, { "label": "B" }] }]
        }))
        .unwrap();
        let text = plain_text(&format!("Antes:\n\n{block}"));
        assert_eq!(text, "Antes:\n\nQual chat?\n1. A — d\n2. B");
        assert_eq!(plain_text("oi"), "oi");
    }
}
