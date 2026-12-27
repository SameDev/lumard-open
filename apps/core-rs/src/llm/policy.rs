use std::time::Duration;

use super::{LlmError, LlmMode};

/// The order `generate` walks after the primary provider's own call fails.
/// `Private` gets none at all — Ollama is the only provider allowed to see
/// the conversation in that mode, so there is nothing safe to fall back to.
/// `Fast`/`Think` keep preferring OpenAI's dedicated fast/think models, same
/// as `select`'s own default; `Fast` then goes to hosted models before a
/// local Ollama that may be running on CPU, since it is the mode voice turns
/// use; `Auto` also goes hosted-first now (see below).
pub(super) fn fallback_order(mode: LlmMode) -> &'static [&'static str] {
    match mode {
        LlmMode::Private => &[],
        LlmMode::Fast => &["openai", "gemini", "anthropic", "ollama"],
        LlmMode::Think => &["openai", "anthropic", "gemini", "ollama"],
        // Hosted first: the local model on this iGPU needs 15-60 s per call,
        // so it stays the fallback (and the only option in Private mode).
        LlmMode::Auto => &["openai", "gemini", "anthropic", "ollama"],
    }
}

/// A rate limit or server-side hiccup is worth retrying against the same
/// provider; a bad request, an auth failure, or a response this code can't
/// parse will fail identically every time, so those go straight to the next
/// fallback provider instead of wasting the retry budget on a dead end.
pub(super) fn is_retryable(error: &LlmError) -> bool {
    match error {
        LlmError::Http(body, status) => {
            if status.as_u16() == 429 {
                return !is_out_of_credit(body);
            }
            status.is_server_error()
        }
        LlmError::Request(source) => source.is_connect(),
        LlmError::InvalidResponse(detail) => detail.contains("MALFORMED_FUNCTION_CALL"),
        LlmError::Message(_) => false,
    }
}

/// Gemini 2.5 Flash reasons by default, which costs a spoken `Fast` turn
/// tens of seconds; Flash (unlike Pro) accepts a zero thinking budget.
pub(super) fn skips_gemini_thinking(mode: LlmMode, model: &str) -> bool {
    matches!(mode, LlmMode::Fast) && model.starts_with("gemini-2.5-flash")
}

/// OpenAI's "luna" models reject function tools on /v1/chat/completions
/// unless reasoning is off ("…use /v1/responses or set reasoning_effort to
/// 'none'"); off is also what a spoken turn wants anyway.
pub(super) fn needs_reasoning_off_for_tools(provider_id: &str, model: &str) -> bool {
    provider_id == "openai" && model.contains("-luna")
}

pub(super) fn is_out_of_credit(label: &str) -> bool {
    let lower = label.to_ascii_lowercase();
    ["quota", "credit", "billing", "exceeded"]
        .iter()
        .any(|word| lower.contains(word))
}

/// How long `generate` should skip a provider after this failure. Request
/// specific errors (a 400 for this payload) don't pause the provider.
pub(super) fn cooldown_for(error: &LlmError) -> Option<Duration> {
    match error {
        LlmError::Http(label, status) => match status.as_u16() {
            401 | 403 => Some(Duration::from_secs(15 * 60)),
            429 if is_out_of_credit(label) => Some(Duration::from_secs(2 * 60)),
            429 => Some(Duration::from_secs(30)),
            _ if status.is_server_error() => Some(Duration::from_secs(60)),
            _ => None,
        },
        LlmError::Request(source) if source.is_timeout() => Some(Duration::from_secs(3 * 60)),
        LlmError::Request(source) if source.is_connect() => Some(Duration::from_secs(2 * 60)),
        _ => None,
    }
}
