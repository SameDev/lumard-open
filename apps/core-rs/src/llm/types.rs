use lumard_language::tr;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
#[derive(Default)]
pub enum LlmMode {
    #[default]
    Auto,
    Private,
    Fast,
    Think,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmImage {
    pub mime_type: String,
    pub data: String,
    #[serde(default)]
    pub file_name: Option<String>,
}

#[derive(Debug, Clone)]
pub struct LlmMessage {
    pub role: String,
    pub content: String,
    pub images: Vec<LlmImage>,
    pub tool_calls: Vec<LlmToolCall>,
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
    pub provider_call_id: Option<String>,
    pub provider_data: Option<Value>,
}

impl LlmMessage {
    pub fn text(role: &str, content: impl Into<String>) -> Self {
        Self {
            role: role.to_string(),
            content: content.into(),
            images: Vec::new(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            tool_name: None,
            provider_call_id: None,
            provider_data: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
    #[serde(default)]
    pub provider_call_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct LlmToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone)]
pub struct LlmResult {
    pub text: String,
    pub tool_calls: Vec<LlmToolCall>,
    pub provider_data: Option<Value>,
    pub provider: String,
    pub model: String,
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
    pub cached_prompt_tokens: Option<u64>,
    pub duration_ms: u64,
}

/// Receives the model's text as it is written. Only the OpenAI-compatible
/// path streams; `has_emitted` lets the retry/fallback loops refuse to
/// replay a request whose first words were already spoken.
pub struct TextSink {
    callback: Box<dyn Fn(&str) + Send + Sync>,
    emitted: AtomicBool,
}

impl TextSink {
    pub fn new(callback: impl Fn(&str) + Send + Sync + 'static) -> Self {
        TextSink {
            callback: Box::new(callback),
            emitted: AtomicBool::new(false),
        }
    }

    pub(super) fn emit(&self, text: &str) {
        if !text.is_empty() {
            self.emitted.store(true, Ordering::Relaxed);
            (self.callback)(text);
        }
    }

    pub fn has_emitted(&self) -> bool {
        self.emitted.load(Ordering::Relaxed)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmProviderUsage {
    pub requests_limit: Option<f64>,
    pub requests_remaining: Option<f64>,
    pub tokens_limit: Option<f64>,
    pub tokens_remaining: Option<f64>,
    pub captured_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmProviderInfo {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub configured: bool,
    pub models: Vec<String>,
    pub base_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<LlmProviderUsage>,
}

#[derive(Debug, Clone)]
pub(crate) struct ProviderSelection {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) model: String,
}

#[derive(Debug, thiserror::Error)]
pub enum LlmError {
    #[error("{0} {text} (HTTP {1})", text = tr("indisponível", "unavailable"))]
    Http(String, reqwest::StatusCode),
    #[error("{0}")]
    Message(String),
    #[error("{text} {0}", text = tr("resposta inválida do provedor", "invalid response from provider"))]
    InvalidResponse(String),
    #[error(transparent)]
    Request(#[from] reqwest::Error),
}
