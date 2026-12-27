use std::time::Duration;

use serde_json::Value;

use super::helpers::*;
use super::LlmRouter;

impl LlmRouter {
    pub async fn refresh(&self) {
        tokio::join!(
            self.refresh_ollama(),
            self.refresh_openai(),
            self.refresh_anthropic(),
            self.refresh_gemini(),
        );
    }

    pub(super) fn store_models(&self, provider_id: &str, discovered: Vec<String>) {
        let discovered = discovered
            .into_iter()
            .filter(|model| {
                let name = model.to_ascii_lowercase();
                !["embedding", "embed-", "moderation", "transcribe", "whisper"]
                    .iter()
                    .any(|part| name.contains(part))
            })
            .collect();
        self.models
            .lock()
            .expect("llm models mutex poisoned")
            .insert(provider_id.into(), discovered);
    }

    pub(super) async fn refresh_ollama(&self) {
        let url = format!(
            "{}/api/tags",
            trim_slash(&self.config.ollama_base_url).trim_end_matches("/v1")
        );
        let response = self
            .client
            .get(url)
            .timeout(Duration::from_millis(1500))
            .send()
            .await;
        let Ok(response) = response else {
            return;
        };
        if !response.status().is_success() {
            return;
        }
        let Ok(payload) = response.json::<Value>().await else {
            return;
        };
        let Some(models) = payload.get("models").and_then(Value::as_array) else {
            return;
        };
        let mut discovered = models
            .iter()
            .filter_map(|item| item.get("name").and_then(Value::as_str))
            .filter(|name| name.len() <= 160)
            .map(str::to_string)
            .collect::<Vec<_>>();
        discovered.sort();
        discovered.dedup();
        if !self.config.ollama_model.is_empty() {
            discovered.retain(|name| name != &self.config.ollama_model);
            discovered.insert(0, self.config.ollama_model.clone());
        }
        self.store_models("ollama", discovered);
    }

    /// `GET {base}/models`, Bearer auth — same shape OpenAI-compatible
    /// endpoints (including most local servers) expose. Lists everything
    /// the key can see (no chat/embedding/etc. filtering: the API doesn't
    /// reliably flag that, and a wrong filter would just reintroduce the
    /// same "shows a model that doesn't work" problem from another angle).
    pub(super) async fn refresh_openai(&self) {
        if self.config.openai_api_key.trim().is_empty() {
            return;
        }
        let url = format!("{}/models", trim_slash(&self.config.openai_base_url));
        let response = self
            .client
            .get(url)
            .bearer_auth(&self.config.openai_api_key)
            .timeout(Duration::from_millis(4000))
            .send()
            .await;
        let Ok(response) = response else {
            return;
        };
        if !response.status().is_success() {
            return;
        }
        let Ok(payload) = response.json::<Value>().await else {
            return;
        };
        let Some(items) = payload.get("data").and_then(Value::as_array) else {
            return;
        };
        let mut discovered = items
            .iter()
            .filter_map(|item| item.get("id").and_then(Value::as_str))
            .filter(|id| id.len() <= 160)
            .map(str::to_string)
            .collect::<Vec<_>>();
        discovered.sort();
        discovered.dedup();
        self.store_models("openai", discovered);
    }

    /// `GET {base}/v1/models` with the same headers used for `/v1/messages`.
    /// Anthropic's catalog fits on one page today, so pagination (`has_more`)
    /// is intentionally not followed.
    pub(super) async fn refresh_anthropic(&self) {
        if self.config.anthropic_api_key.trim().is_empty() {
            return;
        }
        let url = format!("{}/v1/models", trim_slash(&self.config.anthropic_base_url));
        let response = self
            .client
            .get(url)
            .header("x-api-key", &self.config.anthropic_api_key)
            .header("anthropic-version", "2023-06-01")
            .timeout(Duration::from_millis(4000))
            .send()
            .await;
        let Ok(response) = response else {
            return;
        };
        if !response.status().is_success() {
            return;
        }
        let Ok(payload) = response.json::<Value>().await else {
            return;
        };
        let Some(items) = payload.get("data").and_then(Value::as_array) else {
            return;
        };
        let mut discovered = items
            .iter()
            .filter_map(|item| item.get("id").and_then(Value::as_str))
            .filter(|id| id.len() <= 160)
            .map(str::to_string)
            .collect::<Vec<_>>();
        discovered.sort();
        discovered.dedup();
        self.store_models("anthropic", discovered);
    }

    pub(super) async fn refresh_gemini(&self) {
        if self.config.gemini_api_key.trim().is_empty() {
            return;
        }
        let url = format!("{}/v1beta/models", trim_slash(&self.config.gemini_base_url));
        let mut discovered = Vec::new();
        let mut page_token = String::new();
        let mut seen_tokens = std::collections::HashSet::new();
        loop {
            let mut request = self
                .client
                .get(&url)
                .header("x-goog-api-key", &self.config.gemini_api_key)
                .query(&[("pageSize", "1000")])
                .timeout(Duration::from_millis(4000));
            if !page_token.is_empty() {
                request = request.query(&[("pageToken", &page_token)]);
            }
            let Ok(response) = request.send().await else {
                return;
            };
            if !response.status().is_success() {
                return;
            }
            let Ok(payload) = response.json::<Value>().await else {
                return;
            };
            let Some(items) = payload.get("models").and_then(Value::as_array) else {
                return;
            };
            discovered.extend(
                items
                    .iter()
                    .filter_map(|item| item.get("name").and_then(Value::as_str))
                    .map(|name| name.strip_prefix("models/").unwrap_or(name).to_string())
                    .filter(|name| name.len() <= 160),
            );
            let Some(next) = payload
                .get("nextPageToken")
                .and_then(Value::as_str)
                .filter(|token| !token.is_empty())
            else {
                break;
            };
            if !seen_tokens.insert(next.to_string()) || seen_tokens.len() > 100 {
                return;
            }
            page_token = next.to_string();
        }
        discovered.sort();
        discovered.dedup();
        self.store_models("gemini", discovered);
    }
}
