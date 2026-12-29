use crate::llm::LlmMode;
use lumard_language::{tr, trf};

pub(super) fn final_round_notice() -> &'static str {
    tr("O orçamento de ferramentas desta resposta acabou: responda agora só com texto, usando o que já foi obtido, sem chamar ferramentas.", "This reply's tool budget is used up: answer now with text only, using what was already obtained, without calling tools.")
}

/// Rounds of tool-calling / total tool calls allowed in one reply before
/// the agent must stop calling tools and answer in text. A single fixed
/// budget punished every mode the same way: Fast paid for Think-depth
/// headroom it never needed, and Think hit the Fast-sized ceiling on any
/// task that actually needed several steps (ClickUp sync -> check what's
/// due -> create tasks -> notify, say). Private/Auto keep the original
/// numbers; Private is capped the same as Auto since the limit is about
/// safety/latency, not about Ollama being local.
pub(super) fn tool_budget(mode: LlmMode) -> (usize, usize) {
    match mode {
        LlmMode::Fast => (2, 4),
        LlmMode::Think => (8, 16),
        LlmMode::Auto | LlmMode::Private => (6, 12),
    }
}

pub(super) fn mode_label(mode: LlmMode) -> &'static str {
    match mode {
        LlmMode::Auto => "auto",
        LlmMode::Private => "private",
        LlmMode::Fast => "fast",
        LlmMode::Think => "think",
    }
}

/// Said in place of more tool calls once the budget runs out; lists what was
/// tried so the user sees the plan instead of a bare "hit a limit".
pub(super) fn budget_exhausted_message(
    mode: LlmMode,
    max_rounds: usize,
    max_calls: usize,
    plan_trace: &[String],
) -> String {
    if plan_trace.is_empty() {
        trf!("Atingi o orçamento de ferramentas do modo {} nesta resposta ({max_rounds} rounds / {max_calls} chamadas) sem executar nada ainda; me diga para continuar se precisar.", "I used up the tool budget of {} mode in this reply ({max_rounds} rounds / {max_calls} calls) without running anything yet; tell me to continue if you need it.",
            mode_label(mode)
        )
    } else {
        trf!("Atingi o orçamento de ferramentas do modo {} nesta resposta ({max_rounds} rounds / {max_calls} chamadas). O que tentei até aqui: {}. Me diga para continuar se ainda precisar de mais passos.", "I used up the tool budget of {} mode in this reply ({max_rounds} rounds / {max_calls} calls). What I tried so far: {}. Tell me to continue if you still need more steps.",
            mode_label(mode),
            plan_trace.join("; ")
        )
    }
}

#[cfg(test)]
mod tool_budget_tests {
    use super::{mode_label, tool_budget};
    use crate::llm::LlmMode;

    #[test]
    fn think_gets_a_deeper_budget_than_fast() {
        let (fast_rounds, fast_calls) = tool_budget(LlmMode::Fast);
        let (think_rounds, think_calls) = tool_budget(LlmMode::Think);

        assert!(think_rounds > fast_rounds);
        assert!(think_calls > fast_calls);
    }

    #[test]
    fn auto_and_private_share_the_default_budget() {
        assert_eq!(tool_budget(LlmMode::Auto), (6, 12));
        assert_eq!(tool_budget(LlmMode::Private), tool_budget(LlmMode::Auto));
    }

    #[test]
    fn mode_label_is_stable_for_every_mode() {
        assert_eq!(mode_label(LlmMode::Auto), "auto");
        assert_eq!(mode_label(LlmMode::Private), "private");
        assert_eq!(mode_label(LlmMode::Fast), "fast");
        assert_eq!(mode_label(LlmMode::Think), "think");
    }
}
