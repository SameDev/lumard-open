use lumard_language::{is_english, tr};
use std::sync::LazyLock;

use regex::{Captures, Regex};

use crate::reminders::spoken_time;

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("static speech pattern")
}

static CODE_FENCE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?s)```.*?```"));
static LINK: LazyLock<Regex> = LazyLock::new(|| pattern(r"\[([^\]]+)\]\([^)]*\)"));
static BARE_URL: LazyLock<Regex> = LazyLock::new(|| pattern(r"https?://\S+"));
static LIST_MARKER: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^\s*(?:[-*•]|\d+[.)])\s+"));
static CLOCK: LazyLock<Regex> = LazyLock::new(|| pattern(r"\b(\d{1,2}):(\d{2})\b"));
static HOUR_H: LazyLock<Regex> = LazyLock::new(|| pattern(r"\b(\d{1,2})h(\d{2})?\b"));
static MONEY: LazyLock<Regex> = LazyLock::new(|| pattern(r"R\$\s*(\d+(?:[.,]\d+)?)"));

fn clock(hour: &str, minute: &str, whole: &str) -> String {
    match (hour.parse::<u32>(), minute.parse::<u32>()) {
        // "3:30 pm" already reads well; only the 24-hour form needs help.
        (Ok(1..=12), _) if is_english() => whole.to_string(),
        (Ok(hour), Ok(minute)) if hour < 24 && minute < 60 => spoken_time(hour, minute),
        _ => whole.to_string(),
    }
}

fn is_decoration(character: char) -> bool {
    matches!(character as u32, 0x1F000..=0x1FFFF | 0x2600..=0x27BF | 0xFE0F | 0x200D)
}

/// Turns a written reply into text the TTS reads fluidly: no markdown or
/// emoji noise, URLs as "link", clock times in spoken form, and line breaks
/// as sentence pauses.
pub fn for_speech(text: &str) -> String {
    let text = CODE_FENCE.replace_all(text, " ");
    let text = LINK.replace_all(&text, "$1");
    let text = BARE_URL.replace_all(&text, "link");
    let text = LIST_MARKER.replace_all(&text, "");
    let text = CLOCK.replace_all(&text, |caps: &Captures| clock(&caps[1], &caps[2], &caps[0]));
    let text = if is_english() {
        text
    } else {
        HOUR_H
            .replace_all(&text, |caps: &Captures| {
                clock(&caps[1], caps.get(2).map_or("0", |m| m.as_str()), &caps[0])
            })
            .into_owned()
            .into()
    };
    let text = MONEY.replace_all(&text, "$1 reais");
    let text = text
        .replace('%', tr(" por cento ", " percent "))
        .replace('&', tr(" e ", " and "));
    let text: String = text
        .chars()
        .filter(|c| !is_decoration(*c))
        .map(|c| match c {
            '*' | '#' | '`' | '~' | '_' | '>' => ' ',
            other => other,
        })
        .collect();
    let mut spoken = String::new();
    for line in text.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            continue;
        }
        if !spoken.is_empty() && !spoken.ends_with(['.', '!', '?', ':', ';', ',']) {
            spoken.push('.');
        }
        if !spoken.is_empty() {
            spoken.push(' ');
        }
        spoken.push_str(&line);
    }
    spoken
}

const MIN_SENTENCE_CHARS: usize = 12;

/// Cuts streamed model text into speakable sentences as it arrives, so the
/// first one can be synthesized while the model is still writing the rest.
/// A sentence ends at `.`/`!`/`?`/`…` followed by whitespace (so "3.5" and
/// "R$ 1.200,00" stay whole) or at a line break; fragments shorter than
/// `MIN_SENTENCE_CHARS` ("Ok.", "Sim.") wait for the next sentence.
#[derive(Default)]
pub struct SentenceSplitter {
    buffer: String,
}

impl SentenceSplitter {
    pub fn push(&mut self, text: &str) -> Vec<String> {
        self.buffer.push_str(text);
        let mut sentences = Vec::new();
        let mut start = 0;
        let mut after_terminal = false;
        for (position, character) in self.buffer.char_indices() {
            if (after_terminal && character.is_whitespace()) || character == '\n' {
                let candidate = self.buffer[start..position].trim();
                if candidate.chars().count() >= MIN_SENTENCE_CHARS {
                    sentences.push(candidate.to_string());
                    start = position + character.len_utf8();
                }
            }
            after_terminal = matches!(character, '.' | '!' | '?' | '…');
        }
        self.buffer.drain(..start);
        sentences
    }

    pub fn flush(&mut self) -> Option<String> {
        let rest = std::mem::take(&mut self.buffer);
        let rest = rest.trim();
        (!rest.is_empty()).then(|| rest.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::{for_speech, SentenceSplitter};

    #[test]
    fn strips_markdown_and_links() {
        assert_eq!(
            for_speech("**Atenção:** veja [a doc](https://x.dev/a) e https://x.dev"),
            "Atenção: veja a doc e link"
        );
    }

    #[test]
    fn reads_clock_times_the_spoken_way() {
        assert_eq!(for_speech("Reunião às 10:30"), "Reunião às 10 e 30");
        assert_eq!(for_speech("Almoço às 12h"), "Almoço às meio-dia");
        assert_eq!(for_speech("Saída 18h15"), "Saída 18 e 15");
        assert_eq!(for_speech("Código 99:99"), "Código 99:99");
    }

    #[test]
    fn turns_line_breaks_and_lists_into_pauses() {
        assert_eq!(
            for_speech("Hoje:\n- reunião\n- almoço\n\nBoa sorte"),
            "Hoje: reunião. almoço. Boa sorte"
        );
    }

    #[test]
    fn drops_emoji_and_code_blocks() {
        assert_eq!(for_speech("Pronto ✅ ```rm -rf x``` feito"), "Pronto feito");
    }

    #[test]
    fn spells_percent_and_ampersand() {
        assert_eq!(for_speech("80% e R&D"), "80 por cento e R e D");
    }

    #[test]
    fn reads_money() {
        assert_eq!(for_speech("Custa R$ 50"), "Custa 50 reais");
    }

    fn collect(pieces: &[&str]) -> (Vec<String>, Option<String>) {
        let mut splitter = SentenceSplitter::default();
        let mut sentences = Vec::new();
        for piece in pieces {
            sentences.extend(splitter.push(piece));
        }
        (sentences, splitter.flush())
    }

    #[test]
    fn emits_a_sentence_once_its_boundary_arrives() {
        let (sentences, rest) = collect(&[
            "Você tem duas reuni",
            "ões hoje. A prim",
            "eira é às 10 e 30.",
        ]);
        assert_eq!(sentences, vec!["Você tem duas reuniões hoje."]);
        assert_eq!(rest.as_deref(), Some("A primeira é às 10 e 30."));
    }

    #[test]
    fn keeps_decimals_and_money_whole() {
        let (sentences, rest) =
            collect(&["A taxa é de 3.5 por cento e custa R$ 1.200,00 por mês. Fim."]);
        assert_eq!(
            sentences,
            vec!["A taxa é de 3.5 por cento e custa R$ 1.200,00 por mês."]
        );
        assert_eq!(rest.as_deref(), Some("Fim."));
    }

    #[test]
    fn holds_tiny_fragments_for_the_next_sentence() {
        let (sentences, rest) = collect(&["Ok. Agora vou verificar o seu ponto de hoje. Pronto."]);
        assert_eq!(
            sentences,
            vec!["Ok. Agora vou verificar o seu ponto de hoje."]
        );
        assert_eq!(rest.as_deref(), Some("Pronto."));
    }

    #[test]
    fn splits_at_line_breaks_and_drops_blank_text() {
        let (sentences, rest) =
            collect(&["Primeira linha bem comprida\n\nSegunda linha também comprida\n"]);
        assert_eq!(
            sentences,
            vec![
                "Primeira linha bem comprida",
                "Segunda linha também comprida"
            ]
        );
        assert_eq!(rest, None);
        assert_eq!(collect(&["  \n "]).1, None);
    }

    #[test]
    fn never_loses_text_across_chunks() {
        let text = "Boa noite, Ana. Seu ponto ainda não foi iniciado. Quer que eu prepare a entrada? Posso fazer isso agora.";
        let pieces: Vec<String> = text
            .chars()
            .collect::<Vec<_>>()
            .chunks(5)
            .map(|chunk| chunk.iter().collect())
            .collect();
        let refs: Vec<&str> = pieces.iter().map(String::as_str).collect();
        let (sentences, rest) = collect(&refs);
        let mut all = sentences.join(" ");
        if let Some(rest) = rest {
            all.push(' ');
            all.push_str(&rest);
        }
        assert_eq!(all, text);
    }
}
