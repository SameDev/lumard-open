use std::collections::BTreeMap;

use futures_util::StreamExt;
use serde_json::{json, Value};

use super::messages::from_wire_name;
use super::openai_cached_tokens;
use super::{LlmError, LlmResult, LlmToolCall, ProviderSelection, TextSink};

#[derive(Default)]
pub(super) struct StreamedCall {
    id: String,
    name: String,
    arguments: String,
}

/// Folds OpenAI-style streaming chunks (`choices[0].delta`) back into the
/// one message a non-streaming call would have returned.
#[derive(Default)]
pub(super) struct StreamAccumulator {
    text: String,
    reasoning: String,
    calls: BTreeMap<usize, StreamedCall>,
    prompt_tokens: Option<u64>,
    completion_tokens: Option<u64>,
    cached_prompt_tokens: Option<u64>,
}

impl StreamAccumulator {
    /// Returns the text carried by this chunk, if any.
    pub(super) fn apply(&mut self, chunk: &Value) -> Option<String> {
        if let Some(usage) = chunk.get("usage").filter(|usage| !usage.is_null()) {
            self.prompt_tokens = usage.get("prompt_tokens").and_then(Value::as_u64);
            self.completion_tokens = usage.get("completion_tokens").and_then(Value::as_u64);
            self.cached_prompt_tokens = openai_cached_tokens(Some(usage));
        }
        let delta = chunk.get("choices")?.as_array()?.first()?.get("delta")?;
        for key in ["reasoning_content", "reasoning"] {
            if let Some(reasoning) = delta.get(key).and_then(Value::as_str) {
                self.reasoning.push_str(reasoning);
            }
        }
        if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
            for (position, call) in calls.iter().enumerate() {
                let index = call
                    .get("index")
                    .and_then(Value::as_u64)
                    .map_or(position, |index| index as usize);
                let entry = self.calls.entry(index).or_default();
                if let Some(id) = call.get("id").and_then(Value::as_str) {
                    entry.id = id.to_string();
                }
                if let Some(function) = call.get("function") {
                    if let Some(name) = function.get("name").and_then(Value::as_str) {
                        entry.name.push_str(name);
                    }
                    match function.get("arguments") {
                        Some(Value::String(fragment)) => entry.arguments.push_str(fragment),
                        Some(Value::Object(object)) => {
                            entry.arguments = Value::Object(object.clone()).to_string();
                        }
                        _ => {}
                    }
                }
            }
        }
        let text = delta.get("content").and_then(Value::as_str)?;
        self.text.push_str(text);
        Some(text.to_string())
    }

    pub(super) fn into_result(self, selection: &ProviderSelection) -> LlmResult {
        let calls: Vec<Value> = self
            .calls
            .into_values()
            .filter(|call| !call.name.is_empty())
            .map(|call| {
                json!({
                    "id": call.id,
                    "type": "function",
                    "function": { "name": call.name, "arguments": call.arguments },
                })
            })
            .collect();
        LlmResult {
            text: self.text,
            tool_calls: parse_openai_tool_calls(Some(&Value::Array(calls))),
            provider_data: (!self.reasoning.is_empty()).then_some(Value::String(self.reasoning)),
            prompt_tokens: self.prompt_tokens,
            completion_tokens: self.completion_tokens,
            cached_prompt_tokens: self.cached_prompt_tokens,
            duration_ms: 0,
            provider: selection.name.clone(),
            model: selection.model.clone(),
        }
    }
}

/// Pulls every complete `data:` payload out of an SSE byte buffer, leaving
/// a trailing partial line (or a multi-byte character cut in half) behind.
pub(super) fn drain_sse_payloads(buffer: &mut Vec<u8>) -> Vec<String> {
    let mut payloads = Vec::new();
    while let Some(end) = buffer.iter().position(|byte| *byte == b'\n') {
        let line: Vec<u8> = buffer.drain(..=end).collect();
        let line = String::from_utf8_lossy(&line);
        if let Some(payload) = line.trim().strip_prefix("data:") {
            let payload = payload.trim();
            if !payload.is_empty() {
                payloads.push(payload.to_string());
            }
        }
    }
    payloads
}

pub(super) async fn stream_openai_response(
    response: reqwest::Response,
    selection: &ProviderSelection,
    sink: &TextSink,
) -> Result<LlmResult, LlmError> {
    let mut stream = response.bytes_stream();
    let mut buffer: Vec<u8> = Vec::new();
    let mut accumulator = StreamAccumulator::default();
    let mut finished = false;
    while let Some(bytes) = stream.next().await {
        buffer.extend_from_slice(&bytes?);
        for payload in drain_sse_payloads(&mut buffer) {
            if payload == "[DONE]" {
                finished = true;
                continue;
            }
            let Ok(chunk) = serde_json::from_str::<Value>(&payload) else {
                continue;
            };
            if let Some(text) = accumulator.apply(&chunk) {
                sink.emit(&text);
            }
        }
        if finished {
            break;
        }
    }
    if accumulator.text.is_empty()
        && accumulator.calls.is_empty()
        && accumulator.reasoning.is_empty()
    {
        return Err(LlmError::InvalidResponse(selection.name.clone()));
    }
    Ok(accumulator.into_result(selection))
}

pub(super) fn parse_openai_tool_calls(value: Option<&Value>) -> Vec<LlmToolCall> {
    value
        .and_then(Value::as_array)
        .map(|calls| {
            calls
                .iter()
                .enumerate()
                .filter_map(|(index, value)| {
                    let function = value.get("function")?;
                    let name = from_wire_name(function.get("name").and_then(Value::as_str)?);
                    let arguments = function
                        .get("arguments")
                        .and_then(Value::as_str)
                        .and_then(|raw| serde_json::from_str(raw).ok())
                        .unwrap_or_else(|| {
                            function
                                .get("arguments")
                                .cloned()
                                .unwrap_or_else(|| json!({}))
                        });
                    let id = value
                        .get("id")
                        .and_then(Value::as_str)
                        .filter(|id| !id.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("tool-{index}"));
                    Some(LlmToolCall {
                        id,
                        name,
                        arguments,
                        provider_call_id: None,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}
