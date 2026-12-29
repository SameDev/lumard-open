use async_trait::async_trait;
use lumard_language::{tr, trf};
use serde_json::{json, Value};

use crate::events::bus::{EventBus, LumardEvent};
use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};

const MAX_TITLE_CHARS: usize = 80;
const MAX_LABEL_CHARS: usize = 60;
const MAX_VALUE_CHARS: usize = 200;
const MAX_ITEMS: usize = 8;

pub struct VoiceShowPanelTool {
    pub bus: EventBus,
}

#[async_trait]
impl LumardTool for VoiceShowPanelTool {
    fn name(&self) -> &'static str {
        "voice.show_panel"
    }

    fn description(&self) -> &'static str {
        tr("Mostra um painel de texto na tela cheia de voz enquanto você responde falando: título e até 8 linhas rótulo/valor (status, números). É só exibição em texto puro; a resposta falada continua sendo o principal.", "Shows a text panel on the full voice screen while you answer by speaking: title and up to 8 label/value lines (status, numbers). It is display only, in plain text; the spoken answer remains the main one.")
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn timeout_ms(&self) -> u64 {
        1_000
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "title": { "type": "string", "minLength": 1, "maxLength": MAX_TITLE_CHARS },
                "items": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": MAX_ITEMS,
                    "items": {
                        "type": "object",
                        "properties": {
                            "label": { "type": "string", "minLength": 1, "maxLength": MAX_LABEL_CHARS },
                            "value": { "type": "string", "minLength": 1, "maxLength": MAX_VALUE_CHARS }
                        },
                        "required": ["label", "value"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["title", "items"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let Some(title) = clipped(input.get("title"), MAX_TITLE_CHARS) else {
            return invalid(tr("Informe o título do painel.", "Give the panel title."));
        };
        let Some(raw_items) = input.get("items").and_then(Value::as_array) else {
            return invalid(tr("Informe as linhas do painel.", "Give the panel lines."));
        };
        let items: Vec<Value> = raw_items
            .iter()
            .take(MAX_ITEMS)
            .filter_map(|item| {
                let label = clipped(item.get("label"), MAX_LABEL_CHARS)?;
                let value = clipped(item.get("value"), MAX_VALUE_CHARS)?;
                Some(json!({ "label": label, "value": value }))
            })
            .collect();
        if items.is_empty() {
            return invalid(tr(
                "O painel precisa de ao menos uma linha com rótulo e valor.",
                "The panel needs at least one line with a label and a value.",
            ));
        }
        self.bus.publish(LumardEvent::new(
            "voice.panel",
            None,
            json!({ "title": title, "items": items }),
        ));
        ToolOutcome::ok(
            json!({ "title": title, "items": items.len() }),
            trf!("Painel mostrado: {title}", "Panel shown: {title}"),
        )
    }
}

fn clipped(value: Option<&Value>, max_chars: usize) -> Option<String> {
    let text: String = value?.as_str()?.trim().chars().take(max_chars).collect();
    let text = text.trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn invalid(message: &str) -> ToolOutcome {
    ToolOutcome::err(
        "INVALID_PANEL_INPUT",
        message,
        tr("Não consegui montar o painel", "Could not build the panel"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> ToolContext {
        ToolContext {
            correlation_id: "test".to_string(),
            local_control: false,
            tainted: false,
        }
    }

    #[tokio::test]
    async fn publishes_an_ephemeral_panel_with_clipped_text() {
        let bus = EventBus::new();
        let mut events = bus.subscribe();
        let tool = VoiceShowPanelTool { bus };
        let long_value = "x".repeat(500);
        let outcome = tool
            .execute(
                &context(),
                json!({ "title": "  Agenda  ", "items": [
                    { "label": "10h", "value": long_value },
                    { "label": " ", "value": "ignorada" }
                ] }),
            )
            .await;
        assert!(matches!(outcome, ToolOutcome::Ok { .. }));
        let event = events.try_recv().expect("panel event published");
        assert_eq!(event.kind, "voice.panel");
        assert_eq!(event.payload["title"], "Agenda");
        let items = event.payload["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(
            items[0]["value"].as_str().unwrap().chars().count(),
            MAX_VALUE_CHARS
        );
    }

    #[tokio::test]
    async fn rejects_a_panel_without_usable_lines_and_publishes_nothing() {
        let bus = EventBus::new();
        let mut events = bus.subscribe();
        let tool = VoiceShowPanelTool { bus };
        let outcome = tool
            .execute(
                &context(),
                json!({ "title": "Vazio", "items": [{ "label": "", "value": "" }] }),
            )
            .await;
        assert!(matches!(outcome, ToolOutcome::Err { .. }));
        assert!(events.try_recv().is_err());
    }
}
