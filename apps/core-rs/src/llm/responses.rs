use super::images::image_data_url;
use super::messages::{from_wire_name, to_wire_name};
use super::*;
use lumard_language::{tr, trf};
use serde_json::{json, Value};

fn responses_input(messages: &[LlmMessage]) -> Vec<Value> {
    let mut input = Vec::new();
    for message in messages {
        if message.role == "tool" {
            input.push(json!({"type":"function_call_output", "call_id": message.tool_call_id, "output": message.content}));
        } else if let Some(output) = message
            .provider_data
            .as_ref()
            .and_then(|p| p.get("responsesOutput"))
            .and_then(Value::as_array)
        {
            input.extend(output.iter().cloned());
        } else {
            if !message.content.is_empty() || !message.images.is_empty() {
                let mut content = vec![
                    json!({"type": if message.role == "assistant" {"output_text"} else {"input_text"}, "text": message.content}),
                ];
                content.extend(message.images.iter().map(
                    |image| json!({"type":"input_image", "image_url": image_data_url(image)}),
                ));
                input.push(json!({"role": message.role, "content":content}));
            }
            for call in &message.tool_calls {
                input.push(json!({"type":"function_call", "call_id":call.id, "name":to_wire_name(&call.name), "arguments":call.arguments.to_string()}));
            }
        }
    }
    input
}

fn parse_response(payload: &Value, selection: &ProviderSelection) -> Result<LlmResult, LlmError> {
    if payload.get("status").and_then(Value::as_str) != Some("completed") {
        return Err(LlmError::InvalidResponse(trf!(
            "{}: resposta não concluída",
            "{}: response not completed",
            selection.name
        )));
    }
    let output = payload
        .get("output")
        .and_then(Value::as_array)
        .ok_or_else(|| LlmError::InvalidResponse(selection.name.clone()))?;
    let mut text = String::new();
    let mut tool_calls = Vec::new();
    for item in output {
        match item.get("type").and_then(Value::as_str) {
            Some("message") => {
                for part in item
                    .get("content")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    if let Some(content) = part
                        .get("text")
                        .or_else(|| part.get("refusal"))
                        .and_then(Value::as_str)
                    {
                        text.push_str(content);
                    }
                }
            }
            Some("function_call") => {
                let id = item.get("call_id").and_then(Value::as_str).ok_or_else(|| {
                    LlmError::InvalidResponse(
                        tr(
                            "OpenAI: função sem call_id",
                            "OpenAI: function without call_id",
                        )
                        .into(),
                    )
                })?;
                let name = item.get("name").and_then(Value::as_str).ok_or_else(|| {
                    LlmError::InvalidResponse(
                        tr("OpenAI: função sem nome", "OpenAI: function without a name").into(),
                    )
                })?;
                let arguments = serde_json::from_str(
                    item.get("arguments")
                        .and_then(Value::as_str)
                        .unwrap_or("{}"),
                )
                .map_err(|_| {
                    LlmError::InvalidResponse(
                        tr(
                            "OpenAI: argumentos de função inválidos",
                            "OpenAI: invalid function arguments",
                        )
                        .into(),
                    )
                })?;
                tool_calls.push(LlmToolCall {
                    id: id.into(),
                    name: from_wire_name(name),
                    arguments,
                    provider_call_id: Some(id.into()),
                });
            }
            _ => (),
        }
    }
    Ok(LlmResult {
        text,
        tool_calls,
        provider_data: Some(json!({"responsesOutput":output})),
        provider: selection.name.clone(),
        model: selection.model.clone(),
        prompt_tokens: payload
            .pointer("/usage/input_tokens")
            .and_then(Value::as_u64),
        completion_tokens: payload
            .pointer("/usage/output_tokens")
            .and_then(Value::as_u64),
        cached_prompt_tokens: payload
            .pointer("/usage/input_tokens_details/cached_tokens")
            .and_then(Value::as_u64),
        duration_ms: 0,
    })
}

impl LlmRouter {
    pub(super) async fn generate_responses(
        &self,
        selection: &ProviderSelection,
        messages: &[LlmMessage],
        tools: &[LlmToolDefinition],
        sink: Option<&TextSink>,
    ) -> Result<LlmResult, LlmError> {
        let mut body = json!({"model":selection.model, "input":responses_input(messages), "store":false, "include":["reasoning.encrypted_content"]});
        if !tools.is_empty() {
            body["tools"] = json!(tools.iter().map(|tool| json!({"type":"function", "name":to_wire_name(&tool.name), "description":tool.description, "parameters":tool.parameters, "strict":false})).collect::<Vec<_>>());
        }
        let response = self
            .client
            .post(format!(
                "{}/responses",
                self.config.openai_base_url.trim_end_matches('/')
            ))
            .bearer_auth(&self.config.openai_api_key)
            .json(&body)
            .send()
            .await?;
        self.capture_usage("openai", &response);
        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            let detail = super::helpers::extract_error_detail(&body).unwrap_or_default();
            return Err(LlmError::Http(format!("OpenAI ({detail})"), status));
        }
        let payload = response.json::<Value>().await?;
        let result = parse_response(&payload, selection)?;
        if let Some(sink) = sink {
            sink.emit(&result.text);
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn responses_round_trip_keeps_reasoning_and_function_call_ids() {
        let selection = ProviderSelection {
            id: "openai".into(),
            name: "OpenAI".into(),
            model: "gpt-5.2-codex".into(),
        };
        let payload = json!({"status":"completed", "output":[{"type":"reasoning", "id":"rs_1", "encrypted_content":"opaque", "summary":[]}, {"type":"function_call", "id":"fc_1", "call_id":"call_1", "name":"task__list", "arguments":"{}"}], "usage":{"input_tokens":10,"output_tokens":4}});
        let result = parse_response(&payload, &selection).unwrap();
        assert_eq!(result.tool_calls[0].name, "task.list");
        assert_eq!(result.tool_calls[0].id, "call_1");
        let mut assistant = LlmMessage::text("assistant", "");
        assistant.provider_data = result.provider_data;
        assistant.tool_calls = result.tool_calls;
        let mut tool = LlmMessage::text("tool", "Resultado externo");
        tool.tool_call_id = Some("call_1".into());
        let input = responses_input(&[assistant, tool]);
        assert_eq!(input[0]["encrypted_content"], "opaque");
        assert_eq!(input[1]["call_id"], "call_1");
        assert_eq!(input[2]["type"], "function_call_output");
        assert_eq!(input[2]["call_id"], "call_1");
    }
}
