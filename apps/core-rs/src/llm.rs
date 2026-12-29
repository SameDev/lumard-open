mod anthropic;
mod catalog;
mod gemini;
mod helpers;
mod images;
mod messages;
mod openai;
mod policy;
mod responses;
mod streaming;
#[cfg(test)]
mod tests;
mod types;

pub use self::images::{
    extract_svg_text, is_anthropic_supported_mime, is_gemini_supported_mime,
    is_openai_supported_mime, rasterize_svg_to_png,
};
pub use self::types::*;

use self::helpers::unique;
use self::policy::{cooldown_for, fallback_order, is_retryable};
use lumard_language::{tr, trf};

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::Client;
use serde_json::Value;

use crate::config::Config;

fn token_count(payload: &Value, container: &str, field: &str) -> Option<u64> {
    payload.get(container)?.get(field)?.as_u64()
}

fn openai_cached_tokens(usage: Option<&Value>) -> Option<u64> {
    usage?
        .get("prompt_tokens_details")?
        .get("cached_tokens")?
        .as_u64()
}

/// A local model cold-loading and reading a ~6k-token prompt for the first
/// time takes well over the hosted providers' 45 s; that is slowness, not an
/// outage, and costs nothing to wait for.
const OLLAMA_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Clone)]
pub struct LlmRouter {
    config: Config,
    client: Client,
    usage: Arc<Mutex<HashMap<String, LlmProviderUsage>>>,
    models: Arc<Mutex<HashMap<String, Vec<String>>>>,
    cooldowns: Arc<Mutex<HashMap<String, Instant>>>,
}

impl LlmRouter {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            client: Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(45))
                .build()
                .unwrap_or_else(|_| Client::new()),
            usage: Arc::new(Mutex::new(HashMap::new())),
            models: Arc::new(Mutex::new(HashMap::new())),
            cooldowns: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn cooling_down(&self, id: &str) -> bool {
        self.cooldowns
            .lock()
            .expect("llm cooldown mutex poisoned")
            .get(id)
            .is_some_and(|until| Instant::now() < *until)
    }

    /// Generates with retries and remembers how the provider fared: a
    /// provider that just ran out of credit or timed out is skipped by
    /// `generate` for a while instead of costing every following turn the
    /// same failure (an unattended voice turn would otherwise wait out a
    /// dead provider on each tool round).
    async fn attempt(
        &self,
        selection: &ProviderSelection,
        mode: LlmMode,
        messages: &[LlmMessage],
        tools: &[LlmToolDefinition],
        sink: Option<&TextSink>,
    ) -> Result<LlmResult, LlmError> {
        let started = Instant::now();
        let mut result = self
            .generate_with_retry(selection, mode, messages, tools, sink)
            .await;
        if let Ok(ok) = &mut result {
            ok.duration_ms = started.elapsed().as_millis() as u64;
        }
        tracing::info!(
            provider = %selection.name,
            model = %selection.model,
            ok = result.is_ok(),
            elapsed_ms = started.elapsed().as_millis() as u64,
            prompt_chars = messages.iter().map(|message| message.content.len()).sum::<usize>(),
            tools = tools.len(),
            "llm: chamada concluída"
        );
        let mut cooldowns = self.cooldowns.lock().expect("llm cooldown mutex poisoned");
        match &result {
            Ok(_) => {
                cooldowns.remove(&selection.id);
            }
            Err(error) => {
                if let Some(pause) = cooldown_for(error) {
                    tracing::warn!(provider = %selection.name, seconds = pause.as_secs(), "llm: provedor em pausa após falha");
                    cooldowns.insert(selection.id.clone(), Instant::now() + pause);
                }
            }
        }
        result
    }

    /// Models actually seen from a provider's own API in the last successful
    /// `refresh()`. `None` means "never discovered yet" (not "none exist"),
    /// so callers can tell that apart from a confirmed-empty catalog.
    fn cached_models(&self, id: &str) -> Option<Vec<String>> {
        self.models
            .lock()
            .expect("llm models mutex poisoned")
            .get(id)
            .cloned()
    }

    pub fn list(&self) -> Vec<LlmProviderInfo> {
        let usage = self.usage.lock().expect("llm usage mutex poisoned");
        let ollama_models = self.cached_models("ollama").unwrap_or_else(|| {
            vec![self.config.ollama_model.clone()]
                .into_iter()
                .filter(|model| !model.trim().is_empty())
                .collect()
        });
        // Unlike Ollama (always local, discovery is near-instant), OpenAI/
        // Anthropic/Gemini show only what their own /models endpoint
        // actually returned — never the raw .env string. A wrong/stale
        // OPENAI_MODEL etc. used to still show up here and only fail at
        // call time; now it just won't appear until it's a real model.
        vec![
            LlmProviderInfo {
                id: "ollama".into(),
                label: tr("Ollama local", "Local Ollama").into(),
                kind: "ollama".into(),
                configured: !self.config.ollama_model.trim().is_empty(),
                models: ollama_models,
                base_url: Some(self.config.ollama_base_url.clone()),
                usage: usage.get("ollama").cloned(),
            },
            LlmProviderInfo {
                id: "openai".into(),
                label: "GPT / OpenAI".into(),
                kind: "openai".into(),
                configured: !self.config.openai_api_key.trim().is_empty(),
                models: self.cached_models("openai").unwrap_or_default(),
                base_url: Some(self.config.openai_base_url.clone()),
                usage: usage.get("openai").cloned(),
            },
            LlmProviderInfo {
                id: "anthropic".into(),
                label: "Claude / Anthropic".into(),
                kind: "anthropic".into(),
                configured: !self.config.anthropic_api_key.trim().is_empty(),
                models: self.cached_models("anthropic").unwrap_or_default(),
                base_url: Some(self.config.anthropic_base_url.clone()),
                usage: usage.get("anthropic").cloned(),
            },
            LlmProviderInfo {
                id: "gemini".into(),
                label: "Gemini / Google".into(),
                kind: "gemini".into(),
                configured: !self.config.gemini_api_key.trim().is_empty(),
                models: self.cached_models("gemini").unwrap_or_default(),
                base_url: Some(self.config.gemini_base_url.clone()),
                usage: usage.get("gemini").cloned(),
            },
        ]
    }

    pub(crate) fn select(
        &self,
        mode: LlmMode,
        provider_id: Option<&str>,
        model: Option<&str>,
    ) -> Result<ProviderSelection, LlmError> {
        if matches!(mode, LlmMode::Private) {
            if self.config.ollama_model.trim().is_empty() {
                return Err(LlmError::Message(
                    tr(
                        "Nenhum modelo local do Ollama está configurado.",
                        "No local Ollama model is configured.",
                    )
                    .into(),
                ));
            }
            return Ok(ProviderSelection {
                id: "ollama".into(),
                name: "Ollama".into(),
                model: self.config.ollama_model.clone(),
            });
        }

        let requested_id = provider_id.unwrap_or("");
        let selected_id = if !requested_id.is_empty() {
            requested_id
        } else if !self.config.openai_api_key.is_empty() {
            "openai"
        } else {
            "ollama"
        };
        if !matches!(selected_id, "openai" | "anthropic" | "gemini" | "ollama") {
            return Err(LlmError::Message(trf!(
                "Provedor LLM desconhecido: {selected_id}",
                "Unknown LLM provider: {selected_id}"
            )));
        }
        let candidate = self.candidate_for(selected_id, mode, model);
        if let Some(requested) = model {
            if candidate
                .as_ref()
                .is_none_or(|candidate| candidate.model != requested)
            {
                return Err(LlmError::Message(trf!("O modelo selecionado {selected_id}/{requested} não está disponível para conversa. Atualize o catálogo ou selecione outro modelo.", "The selected model {selected_id}/{requested} is not available for conversation. Refresh the catalog or pick another model.")));
            }
        }
        candidate
            .map(Ok)
            .unwrap_or_else(|| self.select_fallback(mode))
    }

    /// Builds a usable selection for `id` against the live model catalog
    /// (falling back to the configured default list when nothing has been
    /// discovered yet), or `None` when that provider has no key/model
    /// configured or its catalog is confirmed empty. Shared by `select`
    /// (the first choice for a call) and `generate`'s runtime fallback (a
    /// different provider to try once the first choice's actual call fails).
    fn candidate_for(
        &self,
        id: &str,
        mode: LlmMode,
        model: Option<&str>,
    ) -> Option<ProviderSelection> {
        let (name, configured, default_model, models): (&str, bool, &String, Vec<String>) = match id
        {
            "openai" => (
                "OpenAI",
                !self.config.openai_api_key.is_empty(),
                // An unset OPENAI_MODEL_FAST/THINK means "use OPENAI_MODEL",
                // not "whatever the catalog lists first" (babbage-002 isn't
                // even a chat model).
                match mode {
                    LlmMode::Fast if !self.config.openai_model_fast.is_empty() => {
                        &self.config.openai_model_fast
                    }
                    LlmMode::Think if !self.config.openai_model_think.is_empty() => {
                        &self.config.openai_model_think
                    }
                    _ => &self.config.openai_model,
                },
                unique(vec![
                    self.config.openai_model.clone(),
                    self.config.openai_model_fast.clone(),
                    self.config.openai_model_think.clone(),
                ]),
            ),
            "anthropic" => (
                "Claude",
                !self.config.anthropic_api_key.is_empty(),
                &self.config.anthropic_model,
                unique(vec![self.config.anthropic_model.clone()]),
            ),
            "gemini" => (
                "Gemini",
                !self.config.gemini_api_key.is_empty(),
                &self.config.gemini_model,
                unique(vec![self.config.gemini_model.clone()]),
            ),
            "ollama" => (
                "Ollama",
                true,
                &self.config.ollama_model,
                unique(vec![self.config.ollama_model.clone()]),
            ),
            _ => return None,
        };
        let models: Vec<String> = self
            .cached_models(id)
            .unwrap_or(models)
            .into_iter()
            .filter(|model| crate::media_generation::is_conversation_model(id, model))
            .collect();
        if !configured || models.is_empty() {
            return None;
        }
        let preferred = default_model.trim();
        let selected_model = model
            .filter(|candidate| models.iter().any(|known| known == *candidate))
            .map(str::to_string)
            // Only honor OPENAI_MODEL/ANTHROPIC_MODEL/GEMINI_MODEL when the
            // provider's own API actually lists that model — a stale/typo'd
            // .env value falls through to models.first() instead of being
            // sent to the provider and failing at call time.
            .or_else(|| {
                (!preferred.is_empty() && models.iter().any(|known| known == preferred))
                    .then(|| preferred.to_string())
            })
            .or_else(|| models.first().cloned())?;
        Some(ProviderSelection {
            id: id.to_string(),
            name: name.to_string(),
            model: selected_model,
        })
    }

    fn select_fallback(&self, mode: LlmMode) -> Result<ProviderSelection, LlmError> {
        if matches!(mode, LlmMode::Fast)
            && !self.config.openai_api_key.is_empty()
            && !self.config.openai_model_fast.is_empty()
        {
            return Ok(ProviderSelection {
                id: "openai".into(),
                name: "OpenAI".into(),
                model: self.config.openai_model_fast.clone(),
            });
        }
        if matches!(mode, LlmMode::Think)
            && !self.config.openai_api_key.is_empty()
            && !self.config.openai_model_think.is_empty()
        {
            return Ok(ProviderSelection {
                id: "openai".into(),
                name: "OpenAI".into(),
                model: self.config.openai_model_think.clone(),
            });
        }
        if !self.config.ollama_model.is_empty() {
            return Ok(ProviderSelection {
                id: "ollama".into(),
                name: "Ollama".into(),
                model: self.config.ollama_model.clone(),
            });
        }
        Err(LlmError::Message(
            tr(
                "Nenhum provedor LLM configurado.",
                "No LLM provider configured.",
            )
            .into(),
        ))
    }

    /// Tries the selected provider first (with retries on transient
    /// failures), then — unless the user pinned a specific `provider_id`, or
    /// `mode` is `Private`, where nothing but the local Ollama is ever
    /// allowed to see the conversation — walks the rest of the mode's
    /// fallback order so a single provider outage or rate limit doesn't
    /// sink the whole turn (this matters most for unattended `routines`
    /// runs, which have no one around to retry by hand).
    pub async fn generate(
        &self,
        mode: LlmMode,
        provider_id: Option<&str>,
        model: Option<&str>,
        messages: &[LlmMessage],
        tools: &[LlmToolDefinition],
    ) -> Result<LlmResult, LlmError> {
        self.generate_streaming(mode, provider_id, model, messages, tools, None)
            .await
    }

    pub async fn generate_streaming(
        &self,
        mode: LlmMode,
        provider_id: Option<&str>,
        model: Option<&str>,
        messages: &[LlmMessage],
        tools: &[LlmToolDefinition],
        sink: Option<&TextSink>,
    ) -> Result<LlmResult, LlmError> {
        let spoken = || sink.is_some_and(TextSink::has_emitted);
        let primary = self.select(mode, provider_id, model)?;
        let skip_primary = provider_id.is_none()
            && self.cooling_down(&primary.id)
            && fallback_order(mode).iter().any(|id| {
                *id != primary.id
                    && !self.cooling_down(id)
                    && self.candidate_for(id, mode, None).is_some()
            });
        let mut last_error = if skip_primary {
            LlmError::Message(trf!(
                "{} em pausa após falha recente",
                "{} paused after a recent failure",
                primary.name
            ))
        } else {
            match self.attempt(&primary, mode, messages, tools, sink).await {
                Ok(result) => return Ok(result),
                Err(error) => error,
            }
        };

        if provider_id.is_some() || model.is_some() || spoken() {
            return Err(last_error);
        }

        for id in fallback_order(mode) {
            if *id == primary.id || self.cooling_down(id) {
                continue;
            }
            let Some(candidate) = self.candidate_for(id, mode, None) else {
                continue;
            };
            tracing::warn!(
                from = %primary.name,
                to = %candidate.name,
                error = %last_error,
                "llm: provedor principal indisponível, tentando fallback"
            );
            match self.attempt(&candidate, mode, messages, tools, sink).await {
                Ok(result) => return Ok(result),
                Err(error) => last_error = error,
            }
            if spoken() {
                break;
            }
        }
        Err(last_error)
    }

    /// Up to 3 attempts with exponential backoff (300ms, 600ms), but only
    /// for errors `is_retryable` classifies as transient — a bad API key or
    /// a malformed response would just fail the same way three times in a
    /// row, so those return immediately and let `generate` move on to the
    /// next provider instead of burning the retry budget.
    async fn generate_with_retry(
        &self,
        selection: &ProviderSelection,
        mode: LlmMode,
        messages: &[LlmMessage],
        tools: &[LlmToolDefinition],
        sink: Option<&TextSink>,
    ) -> Result<LlmResult, LlmError> {
        const MAX_ATTEMPTS: u32 = 3;
        let mut delay = Duration::from_millis(300);
        for attempt in 1..=MAX_ATTEMPTS {
            match self
                .generate_once(selection, mode, messages, tools, sink)
                .await
            {
                Ok(result) => return Ok(result),
                Err(error) => {
                    if attempt == MAX_ATTEMPTS
                        || !is_retryable(&error)
                        || sink.is_some_and(TextSink::has_emitted)
                    {
                        return Err(error);
                    }
                    tracing::warn!(
                        provider = %selection.name,
                        model = %selection.model,
                        attempt,
                        error = %error,
                        "llm: tentativa transitória falhou, tentando de novo"
                    );
                    tokio::time::sleep(delay).await;
                    delay *= 2;
                }
            }
        }
        unreachable!("the loop above always returns by its last iteration")
    }

    async fn generate_once(
        &self,
        selection: &ProviderSelection,
        mode: LlmMode,
        messages: &[LlmMessage],
        tools: &[LlmToolDefinition],
        sink: Option<&TextSink>,
    ) -> Result<LlmResult, LlmError> {
        match selection.id.as_str() {
            "anthropic" => self.generate_anthropic(selection, messages, tools).await,
            "gemini" => self.generate_gemini(selection, mode, messages, tools).await,
            _ => {
                self.generate_openai_compatible(selection, messages, tools, sink)
                    .await
            }
        }
    }
}
