use lumard_language::{tr, trf};
use std::collections::HashMap;

use rustpotter::{
    ModelType, WakewordModel, WakewordModelTrain, WakewordModelTrainOptions, WakewordSave,
};

use crate::audio::encode_wav;
use crate::config::EarConfig;
use crate::negatives::negatives_dir;
use crate::train::{read_wav_samples, trim_to_voice};
use crate::wake::WAKEWORD_NAME;

const MIN_NEGATIVES: usize = 20;
const NEGATIVE_CHUNK: usize = 25_600;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn unit(&mut self) -> f32 {
        (self.next() % 10_000) as f32 / 10_000.0
    }
}

fn rms(samples: &[i16]) -> f32 {
    let energy: f64 = samples
        .iter()
        .map(|sample| f64::from(*sample).powi(2))
        .sum();
    (energy / samples.len().max(1) as f64).sqrt() as f32
}

fn gain(samples: &[i16], factor: f32) -> Vec<i16> {
    samples
        .iter()
        .map(|sample| (f32::from(*sample) * factor).clamp(-32_768.0, 32_767.0) as i16)
        .collect()
}

fn shifted(samples: &[i16], silence: usize) -> Vec<i16> {
    let mut output = vec![0i16; silence];
    output.extend_from_slice(samples);
    output
}

/// Lays room sound under the word at `ratio` of the word's own loudness, so
/// the model learns the word survives music and chatter.
fn mixed(word: &[i16], noise: &[i16], ratio: f32) -> Vec<i16> {
    if noise.is_empty() {
        return word.to_vec();
    }
    let scale = ratio * rms(word) / rms(noise).max(1.0);
    word.iter()
        .enumerate()
        .map(|(index, sample)| {
            let extra = f32::from(noise[index % noise.len()]) * scale;
            (f32::from(*sample) + extra).clamp(-32_768.0, 32_767.0) as i16
        })
        .collect()
}

fn wav_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|extension| extension == "wav"))
                .collect()
        })
        .unwrap_or_default();
    paths.sort();
    paths
}

fn load(paths: &[std::path::PathBuf]) -> Result<Vec<Vec<i16>>, String> {
    paths
        .iter()
        .map(|path| {
            std::fs::read(path)
                .map(|bytes| read_wav_samples(&bytes))
                .map_err(|error| format!("{}: {error}", path.display()))
        })
        .collect()
}

/// Trains a neural wake word model from the recordings `train` saved plus the
/// negatives `negatives` collected. Held-out clips (every 5th) test it.
pub fn run(config: &EarConfig, epochs: usize) -> Result<(), String> {
    let positives_dir = config.data_dir.join("wakeword-samples");
    let positive_paths = wav_files(&positives_dir);
    let negative_paths = wav_files(&negatives_dir(config));
    if positive_paths.len() < 10 {
        return Err(trf!(
            "poucas gravações de \"Lumard\" em {} ({}); rode `lumard-ear train add 10`.",
            "too few recordings of \"Lumard\" in {} ({}); run `lumard-ear train add 10`.",
            positives_dir.display(),
            positive_paths.len()
        ));
    }
    if negative_paths.len() < MIN_NEGATIVES {
        return Err(trf!("faltam sons que NÃO devem chamar o Lumard ({} de pelo menos {MIN_NEGATIVES}). Grave com `lumard-ear negatives 120 musica`, `... palmas`, `... conversa`, `... ambiente`.", "sounds that must NOT call Lumard are missing ({} of at least {MIN_NEGATIVES}). Record with `lumard-ear negatives 120 musica`, `... palmas`, `... conversa`, `... ambiente`.",
            negative_paths.len()
        ));
    }
    let positives: Vec<Vec<i16>> = load(&positive_paths)?
        .iter()
        .map(|raw| trim_to_voice(raw, config.vad_threshold))
        .collect();
    let negatives = load(&negative_paths)?;

    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut train: HashMap<String, Vec<u8>> = HashMap::new();
    let mut test: HashMap<String, Vec<u8>> = HashMap::new();

    for (index, word) in positives.iter().enumerate() {
        if index % 5 == 0 {
            test.insert(
                format!("pos-{index} [{WAKEWORD_NAME}].wav"),
                encode_wav(word),
            );
            continue;
        }
        let mut variant = 0;
        let mut add = |samples: Vec<i16>| {
            train.insert(
                format!("pos-{index}-{variant} [{WAKEWORD_NAME}].wav"),
                encode_wav(&samples),
            );
            variant += 1;
        };
        for factor in [1.0, 0.6, 0.35, 1.5] {
            for silence in [0, 640, 1_920] {
                add(shifted(&gain(word, factor), silence));
            }
        }
        for _ in 0..6 {
            let noise = &negatives[(rng.next() as usize) % negatives.len()];
            let ratio = 0.15 + 0.45 * rng.unit();
            add(mixed(word, noise, ratio));
        }
    }
    for (index, clip) in negatives.iter().enumerate() {
        let clip: Vec<i16> = clip.iter().copied().take(NEGATIVE_CHUNK).collect();
        if index % 5 == 0 {
            test.insert(format!("neg-{index}.wav"), encode_wav(&clip));
            continue;
        }
        for (variant, factor) in [1.0, 0.5, 1.6].iter().enumerate() {
            train.insert(
                format!("neg-{index}-{variant}.wav"),
                encode_wav(&gain(&clip, *factor)),
            );
        }
    }
    for index in 0..30 {
        let level = 20.0 + 120.0 * rng.unit();
        let hiss: Vec<i16> = (0..NEGATIVE_CHUNK)
            .map(|_| ((rng.unit() - 0.5) * 2.0 * level) as i16)
            .collect();
        train.insert(format!("hiss-{index}.wav"), encode_wav(&hiss));
    }

    println!(
        "{}",
        trf!(
            "Treinando com {} clipes ({} positivos originais, {} negativos) e testando com {}.",
            "Training with {} clips ({} original positives, {} negatives) and testing with {}.",
            train.len(),
            positives.len(),
            negatives.len(),
            test.len()
        )
    );
    let model = WakewordModel::train_from_buffers(
        WakewordModelTrainOptions::new(ModelType::Small, 0.001, epochs, 10, 16),
        train,
        test,
        None,
    )
    .map_err(|error| error.to_string())?;

    // Never goes live by itself: an unvalidated model can fire on everything.
    let path = config.wakeword_model_path.with_extension("rpw.candidate");
    model
        .save_to_file(
            path.to_str()
                .ok_or(tr("caminho do modelo inválido", "invalid model path"))?,
        )
        .map_err(|error| error.to_string())?;
    println!(
        "{}", trf!("Candidato salvo em {}.\nNada foi ativado. Para medir: EAR_WAKEWORD_MODEL={} lumard-ear calibrate; só ative (renomeie para {}) se os falsos alarmes caírem sem perder acertos.", "Candidate saved to {}.\nNothing was activated. To measure: EAR_WAKEWORD_MODEL={} lumard-ear calibrate; only activate it (rename to {}) if the false alarms drop without losing hits.",
        path.display(),
        path.display(),
        config.wakeword_model_path.display()
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixing_keeps_the_word_audible_and_respects_the_ratio() {
        let word = vec![1_000i16; 1_000];
        let noise = vec![500i16, -500];
        let output = mixed(&word, &noise, 0.5);
        assert_eq!(output.len(), word.len());
        assert!((rms(&output) / rms(&word) - 1.0).abs() < 0.6);
    }

    #[test]
    fn gain_clamps_instead_of_wrapping() {
        assert_eq!(gain(&[30_000], 2.0), vec![32_767]);
    }

    #[test]
    fn shifting_prepends_silence() {
        assert_eq!(shifted(&[5, 6], 3), vec![0, 0, 0, 5, 6]);
    }
}
