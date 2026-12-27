use serde_json::json;

pub(super) struct TurnUsage {
    turn_id: String,
    prompt_tokens: u64,
    completion_tokens: u64,
    cached_prompt_tokens: u64,
    llm_calls: u64,
    duration_ms: u64,
    max_tools_offered: usize,
    measured: bool,
    request_type: &'static str,
    requested_mode: &'static str,
    resolved_mode: &'static str,
    channel: String,
    started: std::time::Instant,
    first_provider_model: Option<(String, String)>,
    mixed_models: bool,
}

impl TurnUsage {
    pub(super) fn new(
        turn_id: String,
        request_type: &'static str,
        requested_mode: &'static str,
        resolved_mode: &'static str,
        channel: String,
        started: std::time::Instant,
    ) -> Self {
        Self {
            turn_id,
            prompt_tokens: 0,
            completion_tokens: 0,
            cached_prompt_tokens: 0,
            llm_calls: 0,
            duration_ms: 0,
            max_tools_offered: 0,
            measured: false,
            request_type,
            requested_mode,
            resolved_mode,
            channel,
            started,
            first_provider_model: None,
            mixed_models: false,
        }
    }

    pub(super) fn add(&mut self, result: &crate::llm::LlmResult, tools_offered: usize) {
        let current = (result.provider.clone(), result.model.clone());
        if let Some(first) = &self.first_provider_model {
            self.mixed_models |= first != &current;
        } else {
            self.first_provider_model = Some(current);
        }
        self.llm_calls += 1;
        self.duration_ms += result.duration_ms;
        self.max_tools_offered = self.max_tools_offered.max(tools_offered);
        if result.prompt_tokens.is_some() || result.completion_tokens.is_some() {
            self.measured = true;
        }
        self.prompt_tokens += result.prompt_tokens.unwrap_or(0);
        self.completion_tokens += result.completion_tokens.unwrap_or(0);
        self.cached_prompt_tokens += result.cached_prompt_tokens.unwrap_or(0);
    }

    pub(super) fn to_json(
        &self,
        provider: &str,
        model: &str,
        agent: Option<&str>,
    ) -> Option<String> {
        if self.llm_calls == 0 {
            return None;
        }
        let tokens = self.measured.then(|| {
            json!({
                "prompt": self.prompt_tokens,
                "completion": self.completion_tokens,
                "cachedPrompt": self.cached_prompt_tokens,
            })
        });
        Some(
            json!({
                "turnId": self.turn_id,
                "requestType": self.request_type,
                "requestedMode": self.requested_mode,
                "resolvedMode": self.resolved_mode,
                "channel": self.channel,
                "turnDurationMs": self.started.elapsed().as_millis() as u64,
                "mixedModels": self.mixed_models,
                "provider": provider,
                "model": model,
                "agent": agent,
                "llmCalls": self.llm_calls,
                "durationMs": self.duration_ms,
                "toolsOffered": self.max_tools_offered,
                "tokens": tokens,
            })
            .to_string(),
        )
    }
}
