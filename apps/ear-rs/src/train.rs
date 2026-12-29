use lumard_language::{tr, trf};
use std::collections::HashMap;

use tokio::sync::mpsc;

use crate::audio::{encode_wav, Mic, FRAME_SAMPLES};
use crate::config::EarConfig;
use crate::segmenter::{SegmentStep, Segmenter, SegmenterConfig};
use crate::wake::build_reference;

const MARGIN_FRAMES: usize = 3;

/// First and last voiced frame, widened by a small margin.
fn voiced_range(voiced: &[bool]) -> Option<(usize, usize)> {
    let first = voiced.iter().position(|flag| *flag)?;
    let last = voiced.iter().rposition(|flag| *flag)?;
    Some((
        first.saturating_sub(MARGIN_FRAMES),
        (last + 1 + MARGIN_FRAMES).min(voiced.len()),
    ))
}

/// A wake word reference must be the word itself: silence or room noise
/// around it (the recorder keeps a pre-roll) makes every live comparison
/// score lower.
pub(crate) fn trim_to_voice(samples: &[i16], threshold: f32) -> Vec<i16> {
    let mut vad = earshot::Detector::default();
    let frames: Vec<&[i16]> = samples
        .as_chunks::<FRAME_SAMPLES>()
        .0
        .iter()
        .map(|frame| frame.as_slice())
        .collect();
    let voiced: Vec<bool> = frames
        .iter()
        .map(|frame| vad.predict_i16(frame) >= threshold)
        .collect();
    match voiced_range(&voiced) {
        Some((start, end)) => frames[start..end].concat(),
        None => samples.to_vec(),
    }
}

pub(crate) fn read_wav_samples(bytes: &[u8]) -> Vec<i16> {
    bytes
        .get(44..)
        .unwrap_or_default()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| i16::from_le_bytes(*pair))
        .collect()
}

fn save_reference(config: &EarConfig, samples: HashMap<String, Vec<u8>>) -> Result<(), String> {
    build_reference(samples, &config.wakeword_path)?;
    println!(
        "{}",
        trf!(
            "Wake word salva em {}.\nReinicie o ouvido: systemctl --user restart lumard-ear",
            "Wake word saved to {}.\nRestart the ear: systemctl --user restart lumard-ear",
            config.wakeword_path.display()
        )
    );
    Ok(())
}

/// Rebuilds the reference from the recordings `train` already saved,
/// trimming each to its voiced part — no need to record again.
pub fn rebuild(config: &EarConfig) -> Result<(), String> {
    let samples_dir = config.data_dir.join("wakeword-samples");
    let mut paths: Vec<_> = std::fs::read_dir(&samples_dir)
        .map_err(|error| {
            trf!(
                "sem gravações em {}: {error}",
                "no recordings in {}: {error}",
                samples_dir.display()
            )
        })?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "wav"))
        .collect();
    paths.sort();
    let mut samples = HashMap::new();
    for path in &paths {
        let raw = read_wav_samples(&std::fs::read(path).map_err(|error| error.to_string())?);
        let trimmed = trim_to_voice(&raw, config.vad_threshold);
        println!(
            "{}: {:.1}s -> {:.1}s",
            path.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("?"),
            raw.len() as f32 / 16_000.0,
            trimmed.len() as f32 / 16_000.0
        );
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("amostra.wav");
        samples.insert(name.to_string(), encode_wav(&trimmed));
    }
    if samples.len() < 3 {
        return Err(tr(
            "são necessárias pelo menos 3 gravações; rode `lumard-ear train`.",
            "at least 3 recordings are needed; run `lumard-ear train`.",
        )
        .to_string());
    }
    save_reference(config, samples)
}

/// Next free `lumard-N.wav` number, so recordings added later never
/// overwrite the ones already there.
fn next_sample_number(samples_dir: &std::path::Path) -> usize {
    std::fs::read_dir(samples_dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter_map(|entry| {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    name.strip_prefix("lumard-")?
                        .strip_suffix(".wav")?
                        .parse::<usize>()
                        .ok()
                })
                .max()
                .unwrap_or(0)
                + 1
        })
        .unwrap_or(1)
}

/// `append` keeps the recordings already saved and adds `count` more —
/// record the same word in other situations (far from the mic, music on,
/// standing up) — then rebuilds the reference from all of them.
pub async fn run(config: &EarConfig, count: usize, append: bool) -> Result<(), String> {
    let samples_dir = config.data_dir.join("wakeword-samples");
    std::fs::create_dir_all(&samples_dir).map_err(|error| error.to_string())?;
    let first_number = if append {
        next_sample_number(&samples_dir)
    } else {
        1
    };
    let (frames_tx, mut frames) = mpsc::channel::<Vec<i16>>(512);
    let _mic = Mic::start(frames_tx)?;
    let mut vad = earshot::Detector::default();
    let mut samples = HashMap::new();

    println!("{}", trf!("Vou gravar {count} vezes. Fale \"Lumard\" no tom em que vai chamar no dia a dia, com uma pausa curta depois.", "I will record {count} times. Say \"Lumard\" in the tone you will use every day, with a short pause after it."));
    let mut recorded = 0;
    while recorded < count {
        println!(
            "{}",
            trf!(
                "[{}/{count}] Diga \"Lumard\"…",
                "[{}/{count}] Say \"Lumard\"…",
                recorded + 1
            )
        );
        while frames.try_recv().is_ok() {}
        vad.reset();
        let mut segmenter = Segmenter::new(SegmenterConfig::wake_sample());
        loop {
            let frame = frames.recv().await.ok_or(tr(
                "o microfone parou de enviar áudio",
                "the microphone stopped sending audio",
            ))?;
            let voice = vad.predict_i16(&frame) >= config.vad_threshold;
            match segmenter.push(&frame, voice) {
                SegmentStep::Done(audio) => {
                    let audio = trim_to_voice(&audio, config.vad_threshold);
                    let wav = encode_wav(&audio);
                    let name = format!("lumard-{}.wav", first_number + recorded);
                    std::fs::write(samples_dir.join(&name), &wav)
                        .map_err(|error| error.to_string())?;
                    samples.insert(name, wav);
                    recorded += 1;
                    println!("   ok ({:.1}s)", audio.len() as f32 / 16_000.0);
                    break;
                }
                SegmentStep::NoSpeech => {
                    println!(
                        "{}",
                        trf!(
                            "   não ouvi nada claro, vamos de novo.",
                            "   I heard nothing clear, let's try again."
                        )
                    );
                    break;
                }
                SegmentStep::Waiting | SegmentStep::Recording => {}
            }
        }
    }

    println!(
        "{}",
        trf!(
            "Gravações em {}.",
            "Recordings in {}.",
            samples_dir.display()
        )
    );
    if append {
        return rebuild(config);
    }
    save_reference(config, samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_the_voiced_span_with_a_margin() {
        let mut voiced = vec![false; 80];
        voiced[30..60].iter_mut().for_each(|flag| *flag = true);
        assert_eq!(voiced_range(&voiced), Some((27, 63)));
        assert_eq!(voiced_range(&[true, false]), Some((0, 2)));
        assert_eq!(voiced_range(&[false; 10]), None);
    }

    #[test]
    fn reads_back_the_wav_it_wrote() {
        let samples = vec![1i16, -2, 300, -400];
        assert_eq!(read_wav_samples(&encode_wav(&samples)), samples);
    }
}

#[cfg(test)]
mod numbering_tests {
    use super::next_sample_number;

    #[test]
    fn continues_after_the_highest_saved_recording() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(next_sample_number(dir.path()), 1);
        for name in ["lumard-1.wav", "lumard-10.wav", "lumard-3.wav", "outro.wav"] {
            std::fs::write(dir.path().join(name), b"x").expect("write");
        }
        assert_eq!(next_sample_number(dir.path()), 11);
    }
}
