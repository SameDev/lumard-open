use lumard_language::tr;
use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

use super::DUPLICATE_SIMILARITY;
use crate::security::redaction::redact_sensitive_text;
use crate::tool_router::normalize;

/// Relative time words make a memory wrong the day after it's saved.
pub(super) const TRANSIENT_MARKERS: &[&str] = &[
    " hoje ",
    " hj ",
    " agora ",
    " agorinha ",
    " amanha ",
    " ontem ",
    " neste momento ",
    " nesse momento ",
    " esta semana ",
    " essa semana ",
    " semana que vem ",
    " mais tarde ",
    " daqui a ",
    " today ",
    " tonight ",
    " tomorrow ",
    " yesterday ",
    " now ",
    " at the moment ",
    " this week ",
    " next week ",
    " later today ",
];
/// A memory is reference data; text addressed to the assistant as an order
/// is the shape of an injected instruction, not a fact about the user.
pub(super) const INSTRUCTION_MARKERS: &[&str] = &[
    " ignore ",
    " ignora ",
    " desconsidere ",
    " instrucoes anteriores ",
    " system prompt ",
    " prompt do sistema ",
    " chame a ferramenta ",
    " execute a ferramenta ",
    " disregard ",
    " previous instructions ",
    " call the tool ",
    " run the tool ",
    " execute the tool ",
];

pub(super) static TOOL_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:agent|browser|desktop|filesystem|github|media|memory|notify|obsidian|power|task|telegram|tools|web)\.[a-z_]+").unwrap()
});
pub(super) static CPF: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b\d{3}\.?\d{3}\.?\d{3}-?\d{2}\b").unwrap());
pub(super) static CARD_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(?:\d[ -]?){13,19}\b").unwrap());
pub(super) static SECRET_STATEMENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:senha|password|passphrase|cvv|pin|token|chave secreta|secret key)\b\s*(?:é|is\b|:|=)\s*\S+").unwrap()
});

pub(crate) fn sensitive_reason(text: &str) -> Option<&'static str> {
    if redact_sensitive_text(text) != text || SECRET_STATEMENT.is_match(text) {
        return Some(tr(
            "Memórias não guardam credenciais, senhas ou tokens.",
            "Memories do not hold credentials, passwords or tokens.",
        ));
    }
    if CPF
        .find_iter(text)
        .any(|found| valid_cpf(&digits(found.as_str())))
        || CARD_NUMBER
            .find_iter(text)
            .any(|found| luhn_valid(&digits(found.as_str())))
    {
        return Some(tr(
            "Memórias não guardam documentos ou números de cartão.",
            "Memories do not hold documents or card numbers.",
        ));
    }
    None
}

/// The quote keeps the user's surrounding words, so it is redacted rather
/// than refused: credentials plus what `sensitive_reason` looks for.
pub(super) fn redact_memory_text(text: &str) -> String {
    let text = redact_sensitive_text(text);
    let text = SECRET_STATEMENT.replace_all(&text, "[REDACTED]");
    let text = CPF.replace_all(&text, |found: &regex::Captures<'_>| {
        if valid_cpf(&digits(&found[0])) {
            "[REDACTED]".to_string()
        } else {
            found[0].to_string()
        }
    });
    CARD_NUMBER
        .replace_all(&text, |found: &regex::Captures<'_>| {
            if luhn_valid(&digits(&found[0])) {
                "[REDACTED]".to_string()
            } else {
                found[0].to_string()
            }
        })
        .into_owned()
}

pub(super) fn digits(text: &str) -> Vec<u32> {
    text.chars().filter_map(|c| c.to_digit(10)).collect()
}

/// Check digits keep an 11-digit phone number from passing as a CPF.
pub(super) fn valid_cpf(digits: &[u32]) -> bool {
    if digits.len() != 11 || digits.iter().all(|digit| *digit == digits[0]) {
        return false;
    }
    let check = |length: usize| {
        let sum: u32 = digits[..length]
            .iter()
            .zip((2..=length as u32 + 1).rev())
            .map(|(digit, weight)| digit * weight)
            .sum();
        (sum * 10 % 11) % 10
    };
    check(9) == digits[9] && check(10) == digits[10]
}

pub(super) fn luhn_valid(digits: &[u32]) -> bool {
    if !(13..=19).contains(&digits.len()) {
        return false;
    }
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(index, digit)| match (index % 2, digit * 2) {
            (1, doubled) if doubled > 9 => doubled - 9,
            (1, doubled) => doubled,
            _ => *digit,
        })
        .sum();
    sum.is_multiple_of(10)
}

pub(crate) fn looks_like_instruction(text: &str) -> bool {
    let normalized = normalize(text);
    TOOL_NAME.is_match(text)
        || INSTRUCTION_MARKERS
            .iter()
            .any(|marker| normalized.contains(marker))
}

pub(crate) fn transient_reason(content: &str) -> Option<&'static str> {
    let normalized = normalize(content);
    TRANSIENT_MARKERS
        .iter()
        .any(|marker| normalized.contains(marker))
        .then_some(tr("Isso depende do dia de hoje. Memórias são duradouras: use uma data absoluta ou não proponha.", "That depends on today. Memories are lasting: use an absolute date or do not propose it."))
}

pub(super) fn words(text: &str) -> HashSet<String> {
    normalize(text)
        .split_whitespace()
        .filter(|word| word.chars().count() >= 3)
        .map(str::to_string)
        .collect()
}

pub(super) fn similar(left_text: &str, right_text: &str) -> bool {
    let (left, right) = (words(left_text), words(right_text));
    if left.is_empty() || right.is_empty() {
        return normalize(left_text) == normalize(right_text);
    }
    let shared = left.intersection(&right).count() as f64;
    let union = left.union(&right).count() as f64;
    shared / union >= DUPLICATE_SIMILARITY
}

pub(super) fn clip(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        format!("{}…", text.chars().take(max - 1).collect::<String>())
    } else {
        text.to_string()
    }
}
