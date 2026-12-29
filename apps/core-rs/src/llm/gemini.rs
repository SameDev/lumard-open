use lumard_language::tr;
use serde_json::{json, Value};

use super::helpers::*;
use super::messages::*;
use super::policy::*;
use super::*;

impl LlmRouter {
    pub(super) async fn generate_gemini(
        &self,
        selection: &ProviderSelection,
        mode: LlmMode,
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
            "contents": gemini_messages(messages),
        });
        if !system.is_empty() {
            body["systemInstruction"] = json!({ "parts": [{ "text": system }] });
        }
        if skips_gemini_thinking(mode, &selection.model) {
            body["generationConfig"] = json!({ "thinkingConfig": { "thinkingBudget": 0 } });
        }
        if !tools.is_empty() {
            body["tools"] = json!([{ "functionDeclarations": tools.iter().map(|tool| json!({ "name": tool.name, "description": tool.description, "parameters": sanitize_gemini_schema(&tool.parameters) })).collect::<Vec<_>>() }]);
        }
        let url = format!(
            "{}/v1beta/models/{}:generateContent?key={}",
            trim_slash(&self.config.gemini_base_url),
            urlencoding(&selection.model),
            urlencoding(&self.config.gemini_api_key)
        );
        let response = self
            .client
            .post(url)
            .header("content-type", "application/json")
            .json(&body)
            .send()
            .await?;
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
        let candidate = payload
            .get("candidates")
            .and_then(Value::as_array)
            .and_then(|items| items.first());
        let parts = candidate
            .and_then(|candidate| candidate.get("content"))
            .and_then(|content| content.get("parts"))
            .and_then(Value::as_array)
            .ok_or_else(|| {
                let finish = candidate
                    .and_then(|candidate| candidate.get("finishReason"))
                    .and_then(Value::as_str)
                    .unwrap_or(tr("sem candidato", "no candidate"));
                LlmError::InvalidResponse(format!("{} (finishReason {finish})", selection.name))
            })?;
        let mut text = String::new();
        let mut tool_calls = Vec::new();
        let mut provider_parts = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            if let Some(fragment) = part.get("text").and_then(Value::as_str) {
                text.push_str(fragment);
            }
            if let Some(function_call) = part.get("functionCall") {
                let name = function_call
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                if !name.is_empty() {
                    let provider_call_id = function_call
                        .get("id")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    let id = provider_call_id
                        .clone()
                        .unwrap_or_else(|| format!("gemini-{index}"));
                    tool_calls.push(LlmToolCall {
                        id,
                        name,
                        arguments: function_call
                            .get("args")
                            .cloned()
                            .unwrap_or_else(|| json!({})),
                        provider_call_id,
                    });
                }
            }
            provider_parts.push(part.clone());
        }
        Ok(LlmResult {
            text,
            tool_calls,
            provider_data: Some(Value::Array(provider_parts)),
            prompt_tokens: token_count(&payload, "usageMetadata", "promptTokenCount"),
            completion_tokens: token_count(&payload, "usageMetadata", "candidatesTokenCount"),
            cached_prompt_tokens: token_count(&payload, "usageMetadata", "cachedContentTokenCount"),
            duration_ms: 0,
            provider: selection.name.clone(),
            model: selection.model.clone(),
        })
    }
}
