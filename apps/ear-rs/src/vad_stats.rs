use crate::audio::FRAME_SAMPLES;
use crate::config::EarConfig;
use crate::negatives::negatives_dir;
use crate::train::read_wav_samples;
use lumard_language::trf;

/// Peak VAD score of a clip, and how many frames pass `threshold`.
fn peak_and_voiced(samples: &[i16], threshold: f32) -> (f32, usize) {
    let mut vad = earshot::Detector::default();
    let mut peak = 0f32;
    let mut voiced = 0;
    for frame in samples.as_chunks::<FRAME_SAMPLES>().0 {
        let score = vad.predict_i16(frame);
        peak = peak.max(score);
        if score >= threshold {
            voiced += 1;
        }
    }
    (peak, voiced)
}

fn percentile(sorted: &[f32], fraction: f32) -> f32 {
    sorted
        .get(((sorted.len().saturating_sub(1)) as f32 * fraction) as usize)
        .copied()
        .unwrap_or(0.0)
}

/// How the VAD sees your recordings of the word versus each kind of
/// negative, to pick a gate threshold from data instead of a guess.
pub fn run(config: &EarConfig) -> Result<(), String> {
    let mut groups: Vec<(String, Vec<std::path::PathBuf>)> = Vec::new();
    let collect = |dir: std::path::PathBuf| -> Vec<std::path::PathBuf> {
        let mut paths: Vec<_> = std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .map(|entry| entry.path())
                    .collect()
            })
            .unwrap_or_default();
        paths.retain(|path| path.extension().is_some_and(|extension| extension == "wav"));
        paths
    };
    groups.push((
        "lumard (positivos)".into(),
        collect(config.data_dir.join("wakeword-samples")),
    ));
    for label in ["musica", "palmas", "conversa", "ambiente"] {
        let paths = collect(negatives_dir(config))
            .into_iter()
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with(&format!("{label}-")))
            })
            .collect();
        groups.push((label.to_string(), paths));
    }
    println!("{}", trf!("pico do VAD por clipe (limiar atual {:.2}); % de clipes com ao menos N quadros de voz acima de 0.25:", "VAD peak per clip (current threshold {:.2}); % of clips with at least N voice frames above 0.25:", config.vad_threshold));
    for (name, paths) in groups {
        let mut peaks = Vec::new();
        let mut voiced_quarter = Vec::new();
        for path in &paths {
            let samples =
                read_wav_samples(&std::fs::read(path).map_err(|error| error.to_string())?);
            peaks.push(peak_and_voiced(&samples, 0.5).0);
            voiced_quarter.push(peak_and_voiced(&samples, 0.25).1);
        }
        peaks.sort_by(f32::total_cmp);
        let share = |minimum: usize| {
            100.0
                * voiced_quarter
                    .iter()
                    .filter(|count| **count >= minimum)
                    .count() as f32
                / voiced_quarter.len().max(1) as f32
        };
        println!(
            "{}", trf!("{name:<20} n={:<4} pico p10/p50/p90 = {:.2}/{:.2}/{:.2} | >=5 quadros: {:.0}% | >=15: {:.0}%", "{name:<20} n={:<4} peak p10/p50/p90 = {:.2}/{:.2}/{:.2} | >=5 frames: {:.0}% | >=15: {:.0}%",
            paths.len(),
            percentile(&peaks, 0.1),
            percentile(&peaks, 0.5),
            percentile(&peaks, 0.9),
            share(5),
            share(15)
        ));
    }
    Ok(())
}
