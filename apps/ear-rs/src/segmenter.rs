use std::collections::VecDeque;

const FRAME_MS: u32 = 16;
pub const PREROLL_FRAMES: usize = 75;

pub struct SegmenterConfig {
    pub start_timeout_ms: u32,
    pub silence_end_ms: u32,
    pub max_ms: u32,
    pub min_speech_ms: u32,
}

impl SegmenterConfig {
    pub fn command(start_timeout_ms: u32) -> Self {
        Self {
            start_timeout_ms,
            silence_end_ms: 900,
            max_ms: 15_000,
            min_speech_ms: 200,
        }
    }

    pub fn wake_sample() -> Self {
        Self {
            start_timeout_ms: 8_000,
            silence_end_ms: 350,
            max_ms: 2_500,
            min_speech_ms: 200,
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum SegmentStep {
    Waiting,
    Recording,
    Done(Vec<i16>),
    NoSpeech,
}

/// Cuts one utterance out of the live 16 ms frame stream using the VAD
/// verdict per frame: waits for speech (keeping a short pre-roll so the
/// first syllable isn't clipped), then records until enough trailing
/// silence, or gives up when nobody starts talking.
pub struct Segmenter {
    config: SegmenterConfig,
    preroll: VecDeque<Vec<i16>>,
    samples: Vec<i16>,
    waited_ms: u32,
    recorded_ms: u32,
    speech_ms: u32,
    silence_ms: u32,
    started: bool,
}

impl Segmenter {
    pub fn new(config: SegmenterConfig) -> Self {
        Self {
            config,
            preroll: VecDeque::with_capacity(PREROLL_FRAMES),
            samples: Vec::new(),
            waited_ms: 0,
            recorded_ms: 0,
            speech_ms: 0,
            silence_ms: 0,
            started: false,
        }
    }

    /// Audio heard right before the segmenter existed — the wake word and
    /// whatever followed it in the same breath, since rustpotter only
    /// confirms a detection a fraction of a second after the word ends.
    pub fn seed(&mut self, frames: impl IntoIterator<Item = Vec<i16>>) {
        for frame in frames {
            if self.preroll.len() == PREROLL_FRAMES {
                self.preroll.pop_front();
            }
            self.preroll.push_back(frame);
        }
    }

    pub fn push(&mut self, frame: &[i16], is_voice: bool) -> SegmentStep {
        if !self.started {
            if !is_voice {
                self.waited_ms += FRAME_MS;
                if self.preroll.len() == PREROLL_FRAMES {
                    self.preroll.pop_front();
                }
                self.preroll.push_back(frame.to_vec());
                return if self.waited_ms >= self.config.start_timeout_ms {
                    SegmentStep::NoSpeech
                } else {
                    SegmentStep::Waiting
                };
            }
            self.started = true;
            for buffered in self.preroll.drain(..) {
                self.samples.extend(buffered);
            }
        }
        self.samples.extend_from_slice(frame);
        self.recorded_ms += FRAME_MS;
        if is_voice {
            self.speech_ms += FRAME_MS;
            self.silence_ms = 0;
        } else {
            self.silence_ms += FRAME_MS;
        }
        if self.silence_ms >= self.config.silence_end_ms || self.recorded_ms >= self.config.max_ms {
            if self.speech_ms >= self.config.min_speech_ms {
                return SegmentStep::Done(std::mem::take(&mut self.samples));
            }
            // A blip (a cough, the chime leaking into the mic) isn't the
            // request: go back to waiting for real speech until the start
            // timeout, instead of giving up while the user is about to talk.
            self.waited_ms += self.recorded_ms;
            if self.waited_ms >= self.config.start_timeout_ms {
                return SegmentStep::NoSpeech;
            }
            self.started = false;
            self.samples.clear();
            self.recorded_ms = 0;
            self.speech_ms = 0;
            self.silence_ms = 0;
            return SegmentStep::Waiting;
        }
        SegmentStep::Recording
    }
}

const HALLUCINATIONS: [&str; 14] = [
    "obrigado",
    "obrigada",
    "obrigado por assistir",
    "obrigada por assistir",
    "legendas pela comunidade amara.org",
    "tchau",
    "e aí",
    "inscreva-se no canal",
    "thank you",
    "thanks for watching",
    "thank you for watching",
    "bye",
    "you",
    "please subscribe",
];

fn edit_distance(left: &str, right: &str) -> usize {
    let right: Vec<char> = right.chars().collect();
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    for (row, left_char) in left.chars().enumerate() {
        let mut current = vec![row + 1];
        for (column, right_char) in right.iter().enumerate() {
            let substitution = previous[column] + usize::from(left_char != *right_char);
            current.push(
                substitution
                    .min(previous[column + 1] + 1)
                    .min(current[column] + 1),
            );
        }
        previous = current;
    }
    previous[right.len()]
}

/// The request audio starts with the wake word itself; drop it ("Lumard,
/// toque…" → "toque…") so the agent gets only the request. `None` means the
/// wake word was all there was.
pub fn strip_wake_word(text: &str) -> Option<String> {
    let trimmed = text.trim_start();
    let word_end = trimmed
        .find(|c: char| !c.is_alphanumeric())
        .unwrap_or(trimmed.len());
    let first = trimmed[..word_end].to_lowercase();
    if first.is_empty() || edit_distance(&first, "lumard") > 2 {
        return Some(text.trim().to_string());
    }
    let rest = trimmed[word_end..].trim_start_matches(|c: char| !c.is_alphanumeric());
    (!rest.trim().is_empty()).then(|| rest.trim().to_string())
}

/// Whisper invents text on near-silence ("Obrigado.", "[Música]"); those
/// must not become a turn the agent acts on.
pub fn meaningful_transcript(text: &str) -> Option<String> {
    let mut cleaned = String::new();
    let mut depth = 0;
    for character in text.chars() {
        match character {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = (depth - 1).max(0),
            _ if depth == 0 => cleaned.push(character),
            _ => {}
        }
    }
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let normalized = cleaned
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    if normalized.chars().filter(|c| c.is_alphabetic()).count() < 2
        || HALLUCINATIONS.contains(&normalized.as_str())
    {
        return None;
    }
    Some(cleaned)
}

/// Extracts the actual command from a raw Whisper transcript:
/// strips bracketed/parenthetical noise, removes the leading wake word if present,
/// and verifies the remaining command is meaningful (not a Whisper hallucination like
/// "obrigado", "tchau", single letters, or trailing silence artifacts).
pub fn clean_request(text: &str) -> Option<String> {
    let without_noise = meaningful_transcript(text)?;
    let command = strip_wake_word(&without_noise)?;
    meaningful_transcript(&command)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(segmenter: &mut Segmenter, pattern: &[(bool, usize)]) -> SegmentStep {
        let frame = vec![1i16; 256];
        let mut last = SegmentStep::Waiting;
        for (voice, count) in pattern {
            for _ in 0..*count {
                last = segmenter.push(&frame, *voice);
                if matches!(last, SegmentStep::Done(_) | SegmentStep::NoSpeech) {
                    return last;
                }
            }
        }
        last
    }

    #[test]
    fn records_speech_until_trailing_silence() {
        let mut segmenter = Segmenter::new(SegmenterConfig::command(3_000));
        let step = feed(&mut segmenter, &[(false, 100), (true, 60), (false, 100)]);
        let SegmentStep::Done(samples) = step else {
            panic!("expected an utterance, got {step:?}")
        };
        let frames = samples.len() / 256;
        assert_eq!(frames, PREROLL_FRAMES + 60 + (900 / 16 + 1) as usize);
    }

    #[test]
    fn gives_up_when_nobody_speaks() {
        let mut segmenter = Segmenter::new(SegmenterConfig::command(500));
        assert_eq!(feed(&mut segmenter, &[(false, 100)]), SegmentStep::NoSpeech);
    }

    #[test]
    fn discards_a_click_shorter_than_real_speech() {
        let mut segmenter = Segmenter::new(SegmenterConfig::command(3_000));
        assert_eq!(
            feed(&mut segmenter, &[(true, 3), (false, 250)]),
            SegmentStep::NoSpeech
        );
    }

    #[test]
    fn keeps_waiting_after_a_blip_and_records_the_real_request() {
        let mut segmenter = Segmenter::new(SegmenterConfig::command(5_000));
        let step = feed(
            &mut segmenter,
            &[(true, 5), (false, 70), (true, 60), (false, 100)],
        );
        assert!(matches!(step, SegmentStep::Done(_)), "got {step:?}");
    }

    #[test]
    fn stops_at_the_maximum_length() {
        let mut segmenter = Segmenter::new(SegmenterConfig::wake_sample());
        assert!(matches!(
            feed(&mut segmenter, &[(true, 1_000)]),
            SegmentStep::Done(_)
        ));
    }

    #[test]
    fn keeps_the_seeded_history_when_speech_continues() {
        let mut segmenter = Segmenter::new(SegmenterConfig::command(3_000));
        segmenter.seed((0..30).map(|_| vec![7i16; 256]));
        let step = feed(&mut segmenter, &[(true, 40), (false, 100)]);
        let SegmentStep::Done(samples) = step else {
            panic!("expected an utterance, got {step:?}")
        };
        assert_eq!(&samples[..256], &[7i16; 256][..]);
    }

    #[test]
    fn strips_the_wake_word_from_the_request() {
        assert_eq!(
            strip_wake_word("Lumard, toque Black in Black."),
            Some("toque Black in Black.".to_string())
        );
        assert_eq!(
            strip_wake_word("Lumar toca AC/DC"),
            Some("toca AC/DC".to_string())
        );
        assert_eq!(strip_wake_word("Lumard."), None);
        assert_eq!(
            strip_wake_word("Que horas são?"),
            Some("Que horas são?".to_string())
        );
    }

    #[test]
    fn filters_whisper_hallucinations() {
        assert_eq!(meaningful_transcript(" [Música] "), None);
        assert_eq!(meaningful_transcript("Obrigado."), None);
        assert_eq!(
            meaningful_transcript("(ruído) Que horas são?"),
            Some("Que horas são?".to_string())
        );
    }

    #[test]
    fn accepts_short_commands_around_200ms() {
        let mut segmenter = Segmenter::new(SegmenterConfig::command(3_000));
        // 13 frames * 16ms = 208ms of speech (e.g. "não" or "para"), followed by trailing silence
        let step = feed(&mut segmenter, &[(false, 10), (true, 13), (false, 60)]);
        assert!(
            matches!(step, SegmentStep::Done(_)),
            "expected short command to be accepted, got {step:?}"
        );
    }

    #[test]
    fn cleans_request_and_rejects_hallucinations_after_wake_word() {
        assert_eq!(
            clean_request("Lumard, que horas são?"),
            Some("que horas são?".to_string())
        );
        assert_eq!(clean_request("Lumard."), None);
        assert_eq!(clean_request("Lumard"), None);
        assert_eq!(clean_request("Lumard, obrigado."), None);
        assert_eq!(clean_request("Lumard, obrigada!"), None);
        assert_eq!(clean_request("Lumard, obrigado por assistir"), None);
        assert_eq!(clean_request("Lumard. [música]"), None);
        assert_eq!(clean_request("Lumard, e aí?"), None);
        assert_eq!(clean_request("Lumard, a"), None);
        assert_eq!(
            clean_request("Lumard, e aí, tudo bem?"),
            Some("e aí, tudo bem?".to_string())
        );
        assert_eq!(
            clean_request("Que horas são?"),
            Some("Que horas são?".to_string())
        );
    }
}
