const FIRST_CHUNK_MIN_CHARS: usize = 50;
const REST_CHUNK_TARGET_CHARS: usize = 220;
const TINY_TAIL_CHARS: usize = 30;

fn sentences(text: &str) -> Vec<String> {
    let mut sentences = Vec::new();
    let mut current = String::new();
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '\n' {
            if !current.trim().is_empty() {
                sentences.push(current.trim().to_string());
            }
            current.clear();
            continue;
        }
        current.push(character);
        let ends = matches!(character, '.' | '!' | '?' | '…')
            && characters.peek().is_none_or(|next| next.is_whitespace());
        if ends {
            sentences.push(current.trim().to_string());
            current.clear();
        }
    }
    if !current.trim().is_empty() {
        sentences.push(current.trim().to_string());
    }
    sentences
}

/// Splits a reply so the first sentence can start playing while the rest
/// is still being synthesized: a short first chunk (low time-to-first-audio),
/// then larger ones so the gaps between separately played clips stay rare.
pub fn split_for_speech(text: &str) -> Vec<String> {
    let mut chunks: Vec<String> = Vec::new();
    let mut current = String::new();
    for sentence in sentences(text) {
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(&sentence);
        let target = if chunks.is_empty() {
            FIRST_CHUNK_MIN_CHARS
        } else {
            REST_CHUNK_TARGET_CHARS
        };
        if current.chars().count() >= target {
            chunks.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        match chunks.last_mut() {
            Some(last) if current.chars().count() < TINY_TAIL_CHARS => {
                last.push(' ');
                last.push_str(&current);
            }
            _ => chunks.push(current),
        }
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_a_short_reply_in_one_chunk() {
        assert_eq!(split_for_speech("São três horas."), vec!["São três horas."]);
    }

    #[test]
    fn starts_with_a_short_first_chunk() {
        let text = "Hoje você tem duas reuniões e uma entrega marcada. A primeira é às 10 e 30. A segunda é depois do almoço, com o time de produto. Depois disso o resto do dia está livre para focar no que importa.";
        let chunks = split_for_speech(text);
        assert!(chunks.len() >= 2);
        assert_eq!(
            chunks[0],
            "Hoje você tem duas reuniões e uma entrega marcada."
        );
        assert_eq!(chunks.join(" "), text);
    }

    #[test]
    fn does_not_split_decimals_or_abbreviated_numbers() {
        let chunks = split_for_speech("A taxa é de 3.5 por cento ao mês.");
        assert_eq!(chunks.len(), 1);
    }

    #[test]
    fn treats_line_breaks_as_boundaries_and_drops_empty_ones() {
        let chunks = split_for_speech(
            "Primeira linha bem longa para passar do mínimo de caracteres aqui\n\n\nSegunda linha.",
        );
        assert!(chunks.iter().all(|chunk| !chunk.is_empty()));
        assert_eq!(
            chunks.join(" "),
            "Primeira linha bem longa para passar do mínimo de caracteres aqui Segunda linha."
        );
    }

    #[test]
    fn merges_a_tiny_tail_into_the_previous_chunk() {
        let text =
            "Esta é uma primeira frase suficientemente comprida para virar o primeiro bloco. Ok.";
        let chunks = split_for_speech(text);
        assert_eq!(chunks.len(), 1);
    }

    #[test]
    fn empty_text_gives_no_chunks() {
        assert!(split_for_speech("  \n ").is_empty());
    }
}
