use serde_json::{json, Value};

use super::helpers::*;
use super::messages::*;
use super::policy::*;
use super::streaming::*;
use super::*;

impl LlmRouter {
    pub(super) async fn generate_openai_compatible(
        &self,
        selection: &ProviderSelection,
        messages: &[LlmMessage],
        tools: &[LlmToolDefinition],
        sink: Option<&TextSink>,
    ) -> Result<LlmResult, LlmError> {
        if selection.id == "openai"
            && (selection.model.contains("codex") || selection.model.contains("-pro"))
        {
            return self
                .generate_responses(selection, messages, tools, sink)
                .await;
        }
        let base_url = if selection.id == "ollama" {
            let configured = trim_slash(&self.config.ollama_base_url);
            if configured.ends_with("/v1") {
                configured
            } else {
                format!("{configured}/v1")
            }
        } else {
            trim_slash(&self.config.openai_base_url)
        };
        let url = format!("{base_url}/chat/completions");
        let hoisted;
        let messages = if selection.id == "ollama" {
            hoisted = hoist_system_messages(messages);
            hoisted.as_slice()
        } else {
            messages
        };
        let mut body = json!({
            "model": selection.model,
            "messages": openai_messages(messages, selection.id == "ollama"),
            "stream": sink.is_some(),
        });
        if selection.id == "ollama" {
            body["temperature"] = json!(0.2);
        }
        if sink.is_some() {
            body["stream_options"] = json!({ "include_usage": true });
        }
        if !tools.is_empty() {
            let encode = selection.id != "ollama";
            body["tools"] = json!(tools
                .iter()
                .map(|tool| openai_tool(tool, encode))
                .collect::<Vec<_>>());
            body["tool_choice"] = json!("auto");
        }
        if needs_reasoning_off_for_tools(&selection.id, &selection.model) {
            body["reasoning_effort"] = json!("none");
        }
        let mut request = self
            .client
            .post(url)
            .header("content-type", "application/json")
            .json(&body);
        if selection.id == "ollama" {
            request = request
                .header("authorization", "Bearer ollama-local")
                .timeout(OLLAMA_TIMEOUT);
        } else {
            request = request.bearer_auth(&self.config.openai_api_key);
        }
        let response = request.send().await?;
        self.capture_usage(&selection.id, &response);
        if let Some(sink) = sink {
            if response.status().is_success() {
                return stream_openai_response(response, selection, sink).await;
            }
        }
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
        let choice = payload
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|items| items.first())
            .and_then(Value::as_object)
            .ok_or_else(|| LlmError::InvalidResponse(selection.name.clone()))?;
        let message = choice
            .get("message")
            .and_then(Value::as_object)
            .ok_or_else(|| LlmError::InvalidResponse(selection.name.clone()))?;
        Ok(LlmResult {
            text: message
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            tool_calls: parse_openai_tool_calls(message.get("tool_calls")),
            provider_data: message.get("reasoning_content").cloned(),
            prompt_tokens: token_count(&payload, "usage", "prompt_tokens"),
            completion_tokens: token_count(&payload, "usage", "completion_tokens"),
            cached_prompt_tokens: openai_cached_tokens(payload.get("usage")),
            duration_ms: 0,
            provider: selection.name.clone(),
            model: selection.model.clone(),
        })
    }

    pub(super) fn capture_usage(&self, provider: &str, response: &reqwest::Response) {
        let header_number = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse::<f64>().ok())
        };
        let usage = LlmProviderUsage {
            requests_limit: header_number("x-ratelimit-limit-requests"),
            requests_remaining: header_number("x-ratelimit-remaining-requests"),
            tokens_limit: header_number("x-ratelimit-limit-tokens"),
            tokens_remaining: header_number("x-ratelimit-remaining-tokens"),
            captured_at: crate::util::now(),
        };
        if usage.requests_limit.is_some()
            || usage.requests_remaining.is_some()
            || usage.tokens_limit.is_some()
            || usage.tokens_remaining.is_some()
        {
            self.usage
                .lock()
                .expect("llm usage mutex poisoned")
                .insert(provider.to_string(), usage);
        }
    }
}
