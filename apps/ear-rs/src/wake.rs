use lumard_language::{tr, trf};
use std::collections::HashMap;
use std::path::Path;

use rustpotter::{
    Rustpotter, RustpotterConfig, SampleFormat, WakewordRef, WakewordRefBuildFromBuffers,
    WakewordSave,
};

pub const WAKEWORD_NAME: &str = "lumard";
const MFCC_SIZE: u16 = 16;

pub struct WakeDetector {
    detector: Rustpotter,
    pending: Vec<i16>,
    near_miss: f32,
}

impl WakeDetector {
    pub fn load(path: &Path, threshold: f32, min_scores: usize) -> Result<Self, String> {
        let mut config = RustpotterConfig::default();
        config.fmt.sample_format = SampleFormat::I16;
        config.detector.threshold = threshold;
        config.detector.min_scores = min_scores;
        config.filters.gain_normalizer.enabled = true;
        let mut detector = Rustpotter::new(&config)?;
        let path_text = path.to_str().ok_or(tr(
            "caminho da wake word inválido",
            "invalid wake word path",
        ))?;
        detector.add_wakeword_from_file(WAKEWORD_NAME, path_text).map_err(|error| {
            trf!("não consegui carregar a wake word em {}: {error}. Rode `lumard-ear train` primeiro.", "could not load the wake word from {}: {error}. Run `lumard-ear train` first.", path.display())
        })?;
        Ok(Self {
            detector,
            pending: Vec::new(),
            near_miss: 0.0,
        })
    }

    /// Feeds one 16 ms frame; returns the detection score when "Lumard" was heard.
    pub fn push(&mut self, frame: &[i16]) -> Option<f32> {
        self.pending.extend_from_slice(frame);
        let needed = self.detector.get_samples_per_frame();
        let mut detected = None;
        while self.pending.len() >= needed {
            let chunk: Vec<i16> = self.pending.drain(..needed).collect();
            if let Some(detection) = self.detector.process_samples(chunk) {
                detected = Some(detection.score);
            } else if let Some(partial) = self.detector.get_partial_detection() {
                self.near_miss = self.near_miss.max(partial.score);
            }
        }
        detected
    }

    /// Best partial score since the last call — "almost heard Lumard",
    /// logged to calibrate EAR_WAKE_THRESHOLD against a real voice.
    pub fn take_near_miss(&mut self) -> f32 {
        std::mem::take(&mut self.near_miss)
    }

    pub fn reset(&mut self) {
        self.detector.reset();
        self.pending.clear();
        self.near_miss = 0.0;
    }
}

pub fn build_reference(samples: HashMap<String, Vec<u8>>, path: &Path) -> Result<(), String> {
    let reference = WakewordRef::new_from_sample_buffers(
        WAKEWORD_NAME.to_string(),
        None,
        None,
        samples,
        MFCC_SIZE,
    )?;
    let path_text = path.to_str().ok_or(tr(
        "caminho da wake word inválido",
        "invalid wake word path",
    ))?;
    reference.save_to_file(path_text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{encode_wav, FRAME_SAMPLES};

    fn word() -> Vec<i16> {
        (0..12_000)
            .map(|index| {
                let t = index as f32 / 16_000.0;
                let frequency = 300.0 + 900.0 * t + 200.0 * (t * 9.0).sin();
                ((2.0 * std::f32::consts::PI * frequency * t).sin() * 12_000.0) as i16
            })
            .collect()
    }

    #[test]
    fn detects_the_recorded_reference_in_a_live_stream() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("wake.rpw");
        let samples = HashMap::from([
            ("a.wav".to_string(), encode_wav(&word())),
            ("b.wav".to_string(), encode_wav(&word())),
            ("c.wav".to_string(), encode_wav(&word())),
        ]);
        build_reference(samples, &path).expect("build reference");
        let mut detector = WakeDetector::load(&path, 0.5, 5).expect("load reference");

        let mut stream = vec![0i16; 16_000];
        stream.extend(word());
        stream.extend(vec![0i16; 16_000]);
        let detected = stream
            .as_chunks::<FRAME_SAMPLES>()
            .0
            .iter()
            .filter_map(|frame| detector.push(frame))
            .count();
        assert!(detected >= 1);

        detector.reset();
        let silence_detections = vec![0i16; 48_000]
            .as_chunks::<FRAME_SAMPLES>()
            .0
            .iter()
            .filter_map(|frame| detector.push(frame))
            .count();
        assert_eq!(silence_detections, 0);
    }
}
