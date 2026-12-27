use serde_json::{json, Value};

use super::helpers::*;
use super::messages::*;
use super::*;

impl LlmRouter {
    pub(super) async fn generate_anthropic(
        &self,
        selection: &ProviderSelection,
        messages: &[LlmMessage],
        tools: &[LlmToolDefinition],
    ) -> Result<LlmResult, LlmError> {
        let system = messages
            .iter()
            .filter(|message| message.role == "system")
            .map(|message| message.content.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");
        let mut body = json!({
            "model": selection.model,
            "max_tokens": 4096,
            "messages": anthropic_messages(messages),
        });
        if !system.is_empty() {
            body["system"] = json!(system);
        }
        if !tools.is_empty() {
            body["tools"] = json!(tools.iter().map(|tool| json!({ "name": to_wire_name(&tool.name), "description": tool.description, "input_schema": tool.parameters })).collect::<Vec<_>>());
        }
        let url = format!(
            "{}/v1/messages",
            trim_slash(&self.config.anthropic_base_url)
        );
        let response = self
            .client
            .post(url)
            .header("content-type", "application/json")
            .header("x-api-key", &self.config.anthropic_api_key)
            .header("anthropic-version", "2023-06-01")
            .json(&body)
            .send()
            .await?;
        self.capture_usage(&selection.id, &response);
        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            let label = if let Some(detail) = extract_error_detail(&body) {
                format!("{} ({detail})", selection.name)
            } else {
                selection.name.clone()
            };
            return Err(LlmError::Http(label, status));
        }
        let payload: Value = response.json().await?;
        let blocks = payload
            .get("content")
            .and_then(Value::as_array)
            .ok_or_else(|| LlmError::InvalidResponse(selection.name.clone()))?;
        let mut text = String::new();
        let mut tool_calls = Vec::new();
        for (index, block) in blocks.iter().enumerate() {
            match block.get("type").and_then(Value::as_str) {
                Some("text") => text.push_str(
                    block
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                ),
                Some("tool_use") => {
                    let id = block
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let name = from_wire_name(
                        block
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default(),
                    );
                    if !name.is_empty() {
                        tool_calls.push(LlmToolCall {
                            id: if id.is_empty() {
                                format!("anthropic-{index}")
                            } else {
                                id
                            },
                            name,
                            arguments: block.get("input").cloned().unwrap_or_else(|| json!({})),
                            provider_call_id: None,
                        });
                    }
                }
                _ => {}
            }
        }
        Ok(LlmResult {
            text,
            tool_calls,
            provider_data: None,
            prompt_tokens: token_count(&payload, "usage", "input_tokens"),
            completion_tokens: token_count(&payload, "usage", "output_tokens"),
            cached_prompt_tokens: token_count(&payload, "usage", "cache_read_input_tokens"),
            duration_ms: 0,
            provider: selection.name.clone(),
            model: selection.model.clone(),
        })
    }
}
