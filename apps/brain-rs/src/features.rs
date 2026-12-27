use std::collections::HashMap;

pub const DIM: usize = 1 << 16;

fn fold(character: char) -> char {
    match character {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
        'é' | 'ê' | 'è' | 'ë' => 'e',
        'í' | 'î' | 'ì' | 'ï' => 'i',
        'ó' | 'ô' | 'õ' | 'ò' | 'ö' => 'o',
        'ú' | 'û' | 'ù' | 'ü' => 'u',
        'ç' => 'c',
        other => other,
    }
}

pub fn normalize(text: &str) -> String {
    let folded: String = text
        .to_lowercase()
        .chars()
        .map(|character| {
            let character = fold(character);
            if character.is_alphanumeric() {
                character
            } else {
                ' '
            }
        })
        .collect();
    folded.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn hash(feature: &str) -> u32 {
    let mut value: u32 = 0x811c_9dc5;
    for byte in feature.bytes() {
        value ^= u32::from(byte);
        value = value.wrapping_mul(0x0100_0193);
    }
    value
}

/// Hashed bag of word unigrams, word bigrams and boundary-marked char 3-5
/// grams: char grams are what survive a transcript like "perliste" for
/// "playlist". Counts are log-scaled and L2-normalised.
pub fn extract(text: &str) -> Vec<(u32, f32)> {
    let normalized = normalize(text);
    let words: Vec<&str> = normalized
        .split(' ')
        .filter(|word| !word.is_empty())
        .collect();
    let mut counts: HashMap<u32, f32> = HashMap::new();
    let mut add = |feature: String| {
        *counts.entry(hash(&feature) % DIM as u32).or_insert(0.0) += 1.0;
    };
    for (index, word) in words.iter().enumerate() {
        add(format!("w:{word}"));
        if let Some(next) = words.get(index + 1) {
            add(format!("b:{word} {next}"));
        }
        let marked: Vec<char> = format!("^{word}$").chars().collect();
        for size in 3..=5 {
            for window in marked.windows(size) {
                add(format!("c:{}", window.iter().collect::<String>()));
            }
        }
    }
    let mut features: Vec<(u32, f32)> = counts
        .into_iter()
        .map(|(index, count)| (index, 1.0 + count.ln()))
        .collect();
    features.sort_by_key(|(index, _)| *index);
    let norm = features
        .iter()
        .map(|(_, value)| value * value)
        .sum::<f32>()
        .sqrt();
    if norm > 0.0 {
        for (_, value) in &mut features {
            *value /= norm;
        }
    }
    features
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_accents_case_and_punctuation() {
        assert_eq!(normalize("Pazar a MÚSICA, aí!"), "pazar a musica ai");
    }

    #[test]
    fn similar_misheard_words_share_char_grams() {
        let a: Vec<u32> = extract("playlist")
            .into_iter()
            .map(|(index, _)| index)
            .collect();
        let b: Vec<u32> = extract("perliste")
            .into_iter()
            .map(|(index, _)| index)
            .collect();
        assert!(a.iter().any(|index| b.contains(index)));
    }

    #[test]
    fn features_are_unit_length() {
        let norm: f32 = extract("toca back in black")
            .iter()
            .map(|(_, v)| v * v)
            .sum();
        assert!((norm - 1.0).abs() < 1e-4);
    }
}
