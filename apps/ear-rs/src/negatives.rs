use lumard_language::{tr, trf};
use tokio::sync::mpsc;

use crate::audio::{encode_wav, Mic, FRAME_SAMPLES};
use crate::config::EarConfig;

const CHUNK_FRAMES: usize = 100;
const MIN_PEAK_RMS: f32 = 250.0;

pub fn negatives_dir(config: &EarConfig) -> std::path::PathBuf {
    config.data_dir.join("wakeword-negatives")
}

fn frame_rms(frame: &[i16]) -> f32 {
    let energy: f64 = frame.iter().map(|sample| f64::from(*sample).powi(2)).sum();
    (energy / frame.len().max(1) as f64).sqrt() as f32
}

fn next_number(dir: &std::path::Path, label: &str) -> usize {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter_map(|entry| {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    name.strip_prefix(label)?
                        .strip_prefix('-')?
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

/// Records sounds that must NOT wake the assistant (music, claps, other
/// people talking…) as 1.6 s clips; quiet clips are dropped. Everything stays
/// on this machine, only when you run the command.
pub async fn run(config: &EarConfig, seconds: u64, label: &str) -> Result<(), String> {
    let label: String = label
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .collect::<String>()
        .to_lowercase();
    let label = if label.is_empty() {
        "ambiente".to_string()
    } else {
        label
    };
    let dir = negatives_dir(config);
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let mut number = next_number(&dir, &label);
    let (frames_tx, mut frames) = mpsc::channel::<Vec<i16>>(512);
    let _mic = Mic::start(frames_tx)?;
    println!("{}", trf!("Gravando {seconds} s de \"{label}\" (isto NÃO deve chamar o Lumard). Faça o som de verdade: música tocando, palmas, estalos, conversa com outra pessoa, TV…", "Recording {seconds} s of \"{label}\" (this must NOT call Lumard). Make the real sound: music playing, claps, snaps, talking to someone else, TV…"));
    let total_frames = (seconds * 1_000 / 16) as usize;
    let (mut seen, mut saved, mut skipped) = (0usize, 0usize, 0usize);
    let mut chunk: Vec<i16> = Vec::with_capacity(CHUNK_FRAMES * FRAME_SAMPLES);
    let mut peak = 0f32;
    let mut frames_in_chunk = 0usize;
    while seen < total_frames {
        let frame = frames.recv().await.ok_or(tr(
            "o microfone parou de enviar áudio",
            "the microphone stopped sending audio",
        ))?;
        peak = peak.max(frame_rms(&frame));
        chunk.extend_from_slice(&frame);
        frames_in_chunk += 1;
        seen += 1;
        if frames_in_chunk == CHUNK_FRAMES {
            if peak >= MIN_PEAK_RMS {
                let name = format!("{label}-{number}.wav");
                std::fs::write(dir.join(&name), encode_wav(&chunk))
                    .map_err(|error| error.to_string())?;
                number += 1;
                saved += 1;
            } else {
                skipped += 1;
            }
            chunk.clear();
            peak = 0.0;
            frames_in_chunk = 0;
        }
        if seen % 625 == 0 {
            println!(
                "{}",
                trf!(
                    "  {} s: {saved} trechos salvos, {skipped} silenciosos descartados",
                    "  {} s: {saved} excerpts saved, {skipped} silent ones dropped",
                    seen / 62
                )
            );
        }
    }
    println!(
        "{}",
        trf!(
            "Pronto: {saved} trechos de \"{label}\" em {} ({skipped} descartados por silêncio).",
            "Done: {saved} excerpts of \"{label}\" in {} ({skipped} dropped because of silence).",
            dir.display()
        )
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_continue_per_label() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(next_number(dir.path(), "musica"), 1);
        for name in ["musica-1.wav", "musica-7.wav", "palmas-9.wav"] {
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        assert_eq!(next_number(dir.path(), "musica"), 8);
        assert_eq!(next_number(dir.path(), "palmas"), 10);
    }

    #[test]
    fn rms_separates_silence_from_a_clap() {
        assert!(frame_rms(&[3; 256]) < MIN_PEAK_RMS);
        assert!(frame_rms(&[4_000; 256]) > MIN_PEAK_RMS);
    }
}
