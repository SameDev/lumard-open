use lumard_language::trf;
use serde_json::{json, Value};

use super::images::*;
use super::{LlmMessage, LlmToolDefinition};

/// OpenAI and Anthropic only accept `[a-zA-Z0-9_-]` in function names,
/// while Lumard's tools are dotted (`task.list`); names are
/// encoded on the way out and decoded on the way back. Ollama and Gemini
/// take the dotted names as they are.
pub(super) fn to_wire_name(name: &str) -> String {
    name.replace('.', "__")
}

pub(super) fn from_wire_name(name: &str) -> String {
    name.replace("__", ".")
}

pub(super) fn openai_tool(tool: &LlmToolDefinition, encode: bool) -> Value {
    let name = if encode {
        to_wire_name(&tool.name)
    } else {
        tool.name.clone()
    };
    json!({ "type": "function", "function": { "name": name, "description": tool.description, "parameters": tool.parameters } })
}

/// Local chat templates (Qwen3.5 on llama.cpp) reject a system message that
/// is not the first one, which Lumard emits mid-conversation; fold them all
/// into a single leading system message.
pub(super) fn hoist_system_messages(messages: &[LlmMessage]) -> Vec<LlmMessage> {
    let system = messages
        .iter()
        .filter(|message| message.role == "system")
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut hoisted = Vec::with_capacity(messages.len());
    if !system.is_empty() {
        hoisted.push(LlmMessage::text("system", system));
    }
    hoisted.extend(
        messages
            .iter()
            .filter(|message| message.role != "system")
            .cloned(),
    );
    hoisted
}

pub(super) fn openai_messages(messages: &[LlmMessage], ollama: bool) -> Vec<Value> {
    messages.iter().map(|message| {
        if message.role == "tool" {
            return json!({ "role": "tool", "tool_call_id": message.tool_call_id, "content": message.content });
        }
        if message.role == "assistant" && !message.tool_calls.is_empty() {
            let mut object = json!({
                "role": "assistant",
                "content": if message.content.is_empty() { Value::Null } else { json!(message.content) },
                "tool_calls": message.tool_calls.iter().map(|call| json!({
                    "id": call.id,
                    "type": "function",
                    "function": { "name": if ollama { call.name.clone() } else { to_wire_name(&call.name) }, "arguments": call.arguments.to_string() }
                })).collect::<Vec<_>>()
            });
            if ollama {
                if let Some(provider_data) = message.provider_data.as_ref().and_then(Value::as_object) {
                    for key in ["reasoning", "thinking", "reasoning_content"] {
                        if let Some(value) = provider_data.get(key) {
                            object[key] = value.clone();
                        }
                    }
                }
            }
            return object;
        }
        if message.role == "user" && !message.images.is_empty() {
            let mut content = Vec::new();
            if !message.content.is_empty() {
                content.push(json!({ "type": "text", "text": message.content }));
            }
            for image in &message.images {
                if is_openai_supported_mime(&image.mime_type) {
                    content.push(json!({ "type": "image_url", "image_url": { "url": image_data_url(image) } }));
                } else if let Some(png) = rasterize_svg_to_png(image) {
                    content.push(json!({ "type": "image_url", "image_url": { "url": image_data_url(&png) } }));
                    if let Some(svg_text) = extract_svg_text(image) {
                        content.push(json!({ "type": "text", "text": trf!("\n\n[Código do SVG anexado:\n```xml\n{}\n```]", "\n\n[Attached SVG code:\n```xml\n{}\n```]", svg_text) }));
                    }
                } else if let Some(svg_text) = extract_svg_text(image) {
                    content.push(json!({ "type": "text", "text": trf!("\n\n[Anexo SVG recebido:\n```xml\n{}\n```]", "\n\n[SVG attachment received:\n```xml\n{}\n```]", svg_text) }));
                } else {
                    content.push(json!({ "type": "text", "text": trf!("\n\n[Anexo de imagem ignorado: formato '{}' não suportado pelo provedor]", "\n\n[Image attachment ignored: format '{}' not supported by the provider]", image.mime_type) }));
                }
            }
            return json!({ "role": "user", "content": content });
        }
        json!({ "role": message.role, "content": message.content })
    }).collect()
}

pub(super) fn anthropic_messages(messages: &[LlmMessage]) -> Vec<Value> {
    let mut output = Vec::new();
    let mut index = 0;
    while index < messages.len() {
        let message = &messages[index];
        if message.role == "system" {
            index += 1;
            continue;
        }
        if message.role == "tool" {
            let mut results = Vec::new();
            while index < messages.len() && messages[index].role == "tool" {
                let result = &messages[index];
                results.push(json!({ "type": "tool_result", "tool_use_id": result.tool_call_id, "content": result.content }));
                index += 1;
            }
            output.push(json!({ "role": "user", "content": results }));
            continue;
        }
        if message.role == "assistant" && !message.tool_calls.is_empty() {
            let mut content = Vec::new();
            if !message.content.is_empty() {
                content.push(json!({ "type": "text", "text": message.content }));
            }
            content.extend(message.tool_calls.iter().map(|call| json!({ "type": "tool_use", "id": call.id, "name": to_wire_name(&call.name), "input": call.arguments })));
            output.push(json!({ "role": "assistant", "content": content }));
            index += 1;
            continue;
        }
        if message.role == "user" && !message.images.is_empty() {
            let mut content = Vec::new();
            if !message.content.is_empty() {
                content.push(json!({ "type": "text", "text": message.content }));
            }
            for image in &message.images {
                if is_anthropic_supported_mime(&image.mime_type) {
                    content.push(json!({
                        "type": "image",
                        "source": {
                            "type": "base64",
                            "media_type": image.mime_type,
                            "data": image.data.trim_start_matches("data:").split_once(',').map(|(_, data)| data).unwrap_or(&image.data)
                        }
                    }));
                } else if let Some(png) = rasterize_svg_to_png(image) {
                    content.push(json!({
                        "type": "image",
                        "source": {
                            "type": "base64",
                            "media_type": "image/png",
                            "data": png.data.trim_start_matches("data:").split_once(',').map(|(_, data)| data).unwrap_or(&png.data)
                        }
                    }));
                    if let Some(svg_text) = extract_svg_text(image) {
                        content.push(json!({ "type": "text", "text": trf!("\n\n[Código do SVG anexado:\n```xml\n{}\n```]", "\n\n[Attached SVG code:\n```xml\n{}\n```]", svg_text) }));
                    }
                } else if let Some(svg_text) = extract_svg_text(image) {
                    content.push(json!({ "type": "text", "text": trf!("\n\n[Anexo SVG recebido:\n```xml\n{}\n```]", "\n\n[SVG attachment received:\n```xml\n{}\n```]", svg_text) }));
                } else {
                    content.push(json!({ "type": "text", "text": trf!("\n\n[Anexo de imagem ignorado: formato '{}' não suportado pelo provedor]", "\n\n[Image attachment ignored: format '{}' not supported by the provider]", image.mime_type) }));
                }
            }
            output.push(json!({ "role": "user", "content": content }));
            index += 1;
            continue;
        }
        output.push(json!({ "role": if message.role == "assistant" { "assistant" } else { "user" }, "content": message.content }));
        index += 1;
    }
    output
}

pub(super) fn gemini_messages(messages: &[LlmMessage]) -> Vec<Value> {
    let mut output = Vec::new();
    let mut index = 0;
    while index < messages.len() {
        let message = &messages[index];
        if message.role == "system" {
            index += 1;
            continue;
        }
        if message.role == "tool" {
            let mut parts = Vec::new();
            while index < messages.len() && messages[index].role == "tool" {
                let result = &messages[index];
                let response = serde_json::from_str::<Value>(&result.content)
                    .unwrap_or_else(|_| json!({ "result": result.content }));
                parts.push(json!({ "functionResponse": { "name": result.tool_name, "response": response, "id": result.provider_call_id } }));
                index += 1;
            }
            output.push(json!({ "role": "user", "parts": parts }));
            continue;
        }
        if message.role == "assistant"
            && message
                .provider_data
                .as_ref()
                .and_then(Value::as_array)
                .is_some()
        {
            output.push(json!({ "role": "model", "parts": message.provider_data }));
            index += 1;
            continue;
        }
        if message.role == "assistant" && !message.tool_calls.is_empty() {
            let mut parts = Vec::new();
            if !message.content.is_empty() {
                parts.push(json!({ "text": message.content }));
            }
            parts.extend(message.tool_calls.iter().map(|call| json!({ "functionCall": { "name": call.name, "args": call.arguments, "id": call.provider_call_id } })));
            output.push(json!({ "role": "model", "parts": parts }));
            index += 1;
            continue;
        }
        if message.role == "user" && !message.images.is_empty() {
            let mut parts = Vec::new();
            if !message.content.is_empty() {
                parts.push(json!({ "text": message.content }));
            }
            for image in &message.images {
                if is_gemini_supported_mime(&image.mime_type) {
                    parts.push(json!({
                        "inlineData": {
                            "mimeType": image.mime_type,
                            "data": image.data.trim_start_matches("data:").split_once(',').map(|(_, data)| data).unwrap_or(&image.data)
                        }
                    }));
                } else if let Some(png) = rasterize_svg_to_png(image) {
                    parts.push(json!({
                        "inlineData": {
                            "mimeType": "image/png",
                            "data": png.data.trim_start_matches("data:").split_once(',').map(|(_, data)| data).unwrap_or(&png.data)
                        }
                    }));
                    if let Some(svg_text) = extract_svg_text(image) {
                        parts.push(json!({ "text": trf!("\n\n[Código do SVG anexado:\n```xml\n{}\n```]", "\n\n[Attached SVG code:\n```xml\n{}\n```]", svg_text) }));
                    }
                } else if let Some(svg_text) = extract_svg_text(image) {
                    parts.push(json!({ "text": trf!("\n\n[Anexo SVG recebido:\n```xml\n{}\n```]", "\n\n[SVG attachment received:\n```xml\n{}\n```]", svg_text) }));
                } else {
                    parts.push(json!({ "text": trf!("\n\n[Anexo de imagem ignorado: formato '{}' não suportado pelo provedor]", "\n\n[Image attachment ignored: format '{}' not supported by the provider]", image.mime_type) }));
                }
            }
            output.push(json!({ "role": "user", "parts": parts }));
            index += 1;
            continue;
        }
        output.push(json!({ "role": if message.role == "assistant" { "model" } else { "user" }, "parts": [{ "text": message.content }] }));
        index += 1;
    }
    output
}

pub(super) fn sanitize_gemini_schema(value: &Value) -> Value {
    match value {
        Value::Array(values) => Value::Array(values.iter().map(sanitize_gemini_schema).collect()),
        Value::Object(object) => Value::Object(
            object
                .iter()
                .filter(|(key, _)| {
                    !["additionalProperties", "minLength", "maxLength"].contains(&key.as_str())
                })
                .map(|(key, value)| (key.clone(), sanitize_gemini_schema(value)))
                .collect(),
        ),
        _ => value.clone(),
    }
}
