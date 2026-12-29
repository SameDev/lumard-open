use crate::llm::LlmMessage;
use crate::tool_router::normalize;
use lumard_language::tr;

pub(super) const PRISMA_INSTRUCTIONS: &str = include_str!("../../../../PRISMA.md");
const PRISMA_INSTRUCTIONS_EN: &str = include_str!("../../../../PRISMA.en.md");

pub(super) fn instructions_message(messages: &[LlmMessage]) -> Option<LlmMessage> {
    is_active(messages).then(|| {
        LlmMessage::text(
            "system",
            tr(PRISMA_INSTRUCTIONS, PRISMA_INSTRUCTIONS_EN).trim(),
        )
    })
}

const STRONG_CUES: &[&str] = &[
    "matematica",
    "aritmetica",
    "algebra",
    "equacao",
    "equacoes",
    "inequacao",
    "inequacoes",
    "fracao",
    "fracoes",
    "derivada",
    "derivadas",
    "integral",
    "integrais",
    "logaritmo",
    "logaritmos",
    "trigonometria",
    "geometria",
    "probabilidade",
    "estatistica",
    "teorema",
    "porcentagem",
    "raiz quadrada",
    "mathematics",
    "arithmetic",
    "math problem",
    "math question",
    "math homework",
    "help with math",
    "equation",
    "equations",
    "inequality",
    "fraction",
    "fractions",
    "derivative",
    "derivatives",
    "integrals",
    "logarithm",
    "logarithms",
    "trigonometry",
    "geometry",
    "probability",
    "theorem",
    "percentage",
    "square root",
];

const WEAK_CUES: &[&str] = &[
    "quanto e",
    "quanto da",
    "quanto fica",
    "calcule",
    "calcular",
    "como calculo",
    "resolva",
    "resolver",
    "como resolvo",
    "how much is",
    "calculate",
    "compute",
    "solve",
    "how do i calculate",
    "how do i solve",
];

const ADDRESSING_CUES: &[&str] = &[
    " a prisma ",
    " modo prisma ",
    " tutora prisma ",
    " professora prisma ",
    " pra prisma ",
    " para a prisma ",
    " prisma mode ",
    " ask prisma ",
    " tutor prisma ",
    " to prisma ",
    " hey prisma ",
];

const ORM_CUES: &[&str] = &[
    " schema ",
    " migrate ",
    " migration ",
    " migrations ",
    " orm ",
    " client ",
    " studio ",
    " db ",
    " seed ",
    " generate ",
    " npx ",
    " pnpm ",
    " typescript ",
    " nest ",
    " nestjs ",
    " banco ",
    " tabela ",
    " query ",
    " push ",
    " model ",
    " models ",
    " postgres ",
    " sqlite ",
    " table ",
    " tables ",
    " database ",
];

const FOLLOW_UP_MAX_CHARS: usize = 60;

/// Enables the specialist for an explicit call or a math-focused user turn.
/// A short follow-up keeps the mode only while the previous user turn was
/// itself math and the assistant's reply in between was mathematical, so a
/// stray "função" or "limite" in a coding conversation never turns it on.
pub(super) fn is_active(messages: &[LlmMessage]) -> bool {
    let user_indexes: Vec<usize> = messages
        .iter()
        .enumerate()
        .filter(|(_, message)| message.role == "user")
        .map(|(index, _)| index)
        .collect();
    let Some(&latest_index) = user_indexes.last() else {
        return false;
    };
    let latest = &messages[latest_index].content;
    if is_direct_request(latest) {
        return true;
    }
    if latest.chars().count() > FOLLOW_UP_MAX_CHARS || has_orm_context(latest) {
        return false;
    }
    let Some(&previous_index) = user_indexes.iter().rev().nth(1) else {
        return false;
    };
    let answered_with_math = messages[previous_index + 1..latest_index]
        .iter()
        .rev()
        .find(|message| message.role == "assistant")
        .is_some_and(|message| {
            has_strong_cue(&message.content) || has_numeric_expression(&message.content)
        });
    answered_with_math && is_active(&messages[..=previous_index])
}

fn is_direct_request(text: &str) -> bool {
    if has_orm_context(text) {
        return false;
    }
    let normalized = words(text);
    names_prisma(&normalized)
        || has_strong_cue(text)
        || has_numeric_expression(text)
        || (WEAK_CUES
            .iter()
            .any(|cue| contains_phrase(&normalized, cue))
            && has_number_token(&normalized))
}

fn names_prisma(normalized: &str) -> bool {
    normalized.starts_with(" prisma ") || ADDRESSING_CUES.iter().any(|cue| normalized.contains(cue))
}

fn has_orm_context(text: &str) -> bool {
    let lowered = text.to_lowercase();
    if lowered.contains(".prisma") || lowered.contains("@prisma") || lowered.contains("prisma/") {
        return true;
    }
    let normalized = words(text);
    normalized.contains(" prisma ") && ORM_CUES.iter().any(|cue| normalized.contains(cue))
}

fn has_strong_cue(text: &str) -> bool {
    let normalized = words(text);
    STRONG_CUES
        .iter()
        .any(|cue| contains_phrase(&normalized, cue))
}

fn words(text: &str) -> String {
    let separated = normalize(text).replace(['.', ':', '/', '~'], " ");
    format!(
        " {} ",
        separated.split_whitespace().collect::<Vec<_>>().join(" ")
    )
}

fn contains_phrase(normalized: &str, phrase: &str) -> bool {
    normalized.contains(&format!(" {phrase} "))
}

fn has_number_token(normalized: &str) -> bool {
    normalized.split_whitespace().any(|token| {
        token
            .chars()
            .all(|character| character.is_ascii_digit() || character == '.')
            && token.chars().any(|character| character.is_ascii_digit())
    })
}

/// Digit-operator-digit (`2+2`, `7 * 8`, `10 / 2`) or `15% de 80`. `-` and
/// `/` only count when spaced, so dates, ranges and paths stay out.
fn has_numeric_expression(text: &str) -> bool {
    let characters: Vec<char> = text.to_lowercase().chars().collect();
    characters.iter().enumerate().any(|(index, &character)| {
        let before = characters[..index]
            .iter()
            .rev()
            .find(|c| **c != ' ')
            .copied();
        let after = characters[index + 1..].iter().find(|c| **c != ' ').copied();
        let spaced =
            index > 0 && characters.get(index + 1) == Some(&' ') && characters[index - 1] == ' ';
        match character {
            '+' | '*' | '×' | '÷' | '^' | '=' => digits(before, after),
            '-' | '/' | '−' => spaced && digits(before, after),
            '%' => {
                before.is_some_and(|c| c.is_ascii_digit())
                    && percent_of_number(&characters[index + 1..])
            }
            _ => false,
        }
    })
}

fn digits(before: Option<char>, after: Option<char>) -> bool {
    before.is_some_and(|c| c.is_ascii_digit()) && after.is_some_and(|c| c.is_ascii_digit())
}

fn percent_of_number(tail: &[char]) -> bool {
    let rest: String = tail.iter().collect();
    rest.trim_start()
        .split_once(' ')
        .filter(|(word, _)| matches!(*word, "de" | "of"))
        .map(|(_, after)| after)
        .and_then(|after| after.trim_start().chars().next())
        .is_some_and(|c| c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::{instructions_message, is_active, PRISMA_INSTRUCTIONS};
    use crate::llm::LlmMessage;

    fn message(role: &str, content: &str) -> LlmMessage {
        LlmMessage::text(role, content)
    }

    #[test]
    fn activates_for_explicit_name_or_math_requests() {
        assert!(is_active(&[message(
            "user",
            "Prisma, explica equações do primeiro grau."
        )]));
        assert!(is_active(&[message("user", "Como calculo 15% de 80?")]));
        assert!(is_active(&[message("user", "Quero entender derivadas")]));
        assert!(is_active(&[message("user", "Quanto é 2+2?")]));
    }

    #[test]
    fn keeps_specialist_context_for_short_math_follow_ups() {
        let conversation = [
            message("user", "Me ajuda com uma equação?"),
            message("assistant", "Para resolver a equação, isole a variável."),
            message("user", "Por que posso fazer isso?"),
        ];
        assert!(is_active(&conversation));
    }

    #[test]
    fn does_not_activate_for_unrelated_turns_or_long_follow_ups() {
        assert!(!is_active(&[message(
            "user",
            "Abre o terminal do projeto."
        )]));
        let conversation = [
            message("assistant", "Para resolver a equação, isole a variável."),
            message("user", "Agora quero falar sobre arquitetura de software e implantação de um produto, além de organizar as tarefas que tenho para a semana e definir uma prioridade."),
        ];
        assert!(!is_active(&conversation));
    }

    #[test]
    fn stays_off_for_the_prisma_orm_and_everyday_work_talk() {
        for text in [
            "Roda o prisma migrate dev no projeto",
            "Abre o prisma studio",
            "O prisma deu erro no db push",
            "Edita o schema.prisma",
            "Abre o terminal do projeto 2",
            "Reunião 2026-11-02 às 10h - revisão",
            "O limite de avisos foi atingido",
            "Qual a função desse módulo?",
            "Me dá o número do ticket",
            "Quanto é que falta pra 18h?",
            "Resolva o bug do login",
            "Calcule o custo da infra",
            "Abre /home/usuario/projeto-2/src",
            "Bateria em 80%, avisa quando carregar",
        ] {
            assert!(!is_active(&[message("user", text)]), "{text}");
        }
    }

    #[test]
    fn needs_a_number_for_weak_cues_and_a_real_expression_for_operators() {
        assert!(is_active(&[message("user", "Calcule 7 vezes 8")]));
        assert!(is_active(&[message("user", "Quanto é 15% de 80?")]));
        assert!(is_active(&[message(
            "user",
            "resolve 2x + 3 = 7 pra mim, 5 - 3"
        )]));
        assert!(is_active(&[message("user", "Prisma, me ajuda")]));
        assert!(is_active(&[message("user", "Chama a Prisma pra mim")]));
    }

    #[test]
    fn a_stray_cue_in_the_assistant_reply_does_not_keep_the_mode_on() {
        let conversation = [
            message("user", "Abre o terminal do projeto."),
            message(
                "assistant",
                "Abri. A função principal está no módulo de rotas.",
            ),
            message("user", "E o status do git?"),
        ];
        assert!(!is_active(&conversation));
    }

    #[test]
    fn the_mode_ends_when_the_assistant_stops_talking_math() {
        let conversation = [
            message("user", "Me ajuda com uma equação?"),
            message("assistant", "Isole a variável."),
            message("user", "Entendi, valeu"),
            message("assistant", "Por nada."),
            message("user", "Que horas são?"),
        ];
        assert!(!is_active(&conversation));
    }

    #[test]
    fn prompt_covers_rigor_adaptation_and_real_memory_limits() {
        assert!(PRISMA_INSTRUCTIONS.contains("demonstração"));
        assert!(PRISMA_INSTRUCTIONS.contains("não diagnostique"));
        assert!(PRISMA_INSTRUCTIONS.contains("não mantém um perfil estruturado"));
        assert!(PRISMA_INSTRUCTIONS.contains("assistência gradual"));
    }

    #[test]
    fn normal_agent_flow_gets_a_system_instruction_only_for_math_turns() {
        let prompt = instructions_message(&[message("user", "Me explica uma fração.")])
            .expect("math request activates Prisma");
        assert_eq!(prompt.role, "system");
        assert_eq!(prompt.content, PRISMA_INSTRUCTIONS.trim());
        assert!(instructions_message(&[message("user", "Abre o terminal.")]).is_none());
    }
}
