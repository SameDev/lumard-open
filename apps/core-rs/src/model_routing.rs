use std::collections::BTreeSet;

use crate::llm::LlmMode;
use crate::tool_router::normalize;

const THINK_MIN_CHARS: usize = 400;
const FAST_MAX_CHARS: usize = 160;

/// Matched at the start of a word (see `mentions`), never anywhere inside
/// one: as bare substrings "revis" hit "previsão"/"entrevista" and "compar"
/// hit "compartilhar", sending everyday requests to the expensive model.
const COMPLEX_KEYWORDS: &[&str] = &[
    "analis",
    "planej",
    "arquitet",
    "refator",
    "depur",
    "debug",
    "compara",
    "compare ",
    "estrateg",
    "implement",
    "revisa",
    "revise",
    "otimiz",
    "investig",
    "por que",
    "porque",
    "pros e contras",
    "passo a passo",
    "diagnostic",
    "documento",
    "analyz",
    "analys",
    "architect",
    "refactor",
    "strateg",
    "review",
    "optimiz",
    "diagnos",
    "why ",
    "pros and cons",
    "step by step",
];

/// Picks fast/think for an `Auto` request from the request itself, so a
/// quick question doesn't pay for the strong model and a design question
/// doesn't get the cheap one. Anything that may need several tool rounds or
/// carries images stays `Auto`: `Fast` has a smaller tool budget and the
/// default model is the safe choice for what this can't classify.
pub fn resolve_mode(
    mode: LlmMode,
    request_text: &str,
    groups: &BTreeSet<&'static str>,
    has_images: bool,
    voice: bool,
) -> LlmMode {
    if !matches!(mode, LlmMode::Auto) || has_images {
        return mode;
    }
    let text = normalize(request_text);
    let chars = text.chars().count();
    if chars >= THINK_MIN_CHARS
        || COMPLEX_KEYWORDS
            .iter()
            .any(|keyword| mentions(&text, keyword))
    {
        return LlmMode::Think;
    }
    if groups.is_empty() && (voice || chars <= FAST_MAX_CHARS) {
        return LlmMode::Fast;
    }
    mode
}

pub fn request_type(text: &str, groups: &BTreeSet<&'static str>, has_images: bool) -> &'static str {
    if has_images {
        return "image";
    }
    let normalized = normalize(text);
    if normalized.chars().count() >= THINK_MIN_CHARS
        || COMPLEX_KEYWORDS
            .iter()
            .any(|word| mentions(&normalized, word))
    {
        "analysis"
    } else if !groups.is_empty() {
        "tools"
    } else if normalized.chars().count() <= FAST_MAX_CHARS {
        "short_chat"
    } else {
        "conversation"
    }
}

/// `normalize` pads the text with spaces and collapses everything else to
/// single spaces, so a leading space marks the start of a word.
fn mentions(normalized: &str, keyword: &str) -> bool {
    normalized.contains(&format!(" {keyword}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(text: &str, groups: &[&'static str], voice: bool) -> LlmMode {
        let groups = groups.iter().copied().collect();
        resolve_mode(LlmMode::Auto, text, &groups, false, voice)
    }

    #[test]
    fn short_chat_goes_fast() {
        assert!(matches!(
            resolve("e aí, tudo bem?", &[], false),
            LlmMode::Fast
        ));
    }

    #[test]
    fn complex_request_goes_think() {
        assert!(matches!(
            resolve("Analise a arquitetura do módulo de voz", &[], false),
            LlmMode::Think
        ));
    }

    #[test]
    fn complex_stems_still_match_their_inflections() {
        for text in [
            "compara essas duas opções",
            "faz uma comparação rápida",
            "revisa meu texto",
            "preciso de uma revisão disso",
            "revise o PR",
        ] {
            assert!(
                matches!(resolve(text, &[], false), LlmMode::Think),
                "{text}"
            );
        }
    }

    #[test]
    fn words_that_merely_contain_a_stem_stay_fast() {
        for text in [
            "qual a previsão do tempo amanhã?",
            "tenho uma entrevista às 15h",
            "comprei uma revista nova",
            "pode compartilhar o link?",
            "vamos comparecer na festa",
        ] {
            assert!(matches!(resolve(text, &[], false), LlmMode::Fast), "{text}");
        }
    }

    #[test]
    fn long_request_goes_think() {
        assert!(matches!(
            resolve(&"a".repeat(450), &[], false),
            LlmMode::Think
        ));
    }

    #[test]
    fn tool_requests_stay_auto() {
        assert!(matches!(
            resolve("quais tarefas tenho hoje?", &["tasks"], false),
            LlmMode::Auto
        ));
    }

    #[test]
    fn voice_without_tools_goes_fast() {
        let long_spoken = "me conta com calma como foi o dia de hoje e o que mais você acha importante eu lembrar antes de dormir, estou meio cansado";
        assert!(matches!(resolve(long_spoken, &[], true), LlmMode::Fast));
    }

    #[test]
    fn explicit_modes_are_kept() {
        let groups = BTreeSet::new();
        assert!(matches!(
            resolve_mode(LlmMode::Private, "oi", &groups, false, false),
            LlmMode::Private
        ));
        assert!(matches!(
            resolve_mode(LlmMode::Think, "oi", &groups, false, false),
            LlmMode::Think
        ));
    }

    #[test]
    fn images_keep_auto() {
        let groups = BTreeSet::new();
        assert!(matches!(
            resolve_mode(LlmMode::Auto, "oi", &groups, true, false),
            LlmMode::Auto
        ));
    }
}
