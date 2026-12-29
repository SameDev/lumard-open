use lumard_language::{tr, trf};
use tokio::sync::mpsc;

use crate::audio::{Mic, FRAME_SAMPLES, SAMPLE_RATE};
use crate::config::EarConfig;
use crate::wake::WakeDetector;

const THRESHOLDS: [f32; 10] = [0.40, 0.45, 0.50, 0.55, 0.60, 0.65, 0.70, 0.75, 0.80, 0.85];
const TRIAL_SECONDS: usize = 3;
const PAUSE_SECONDS: usize = 1;
const MIN_HIT_RATE: f32 = 0.9;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Tally {
    pub trials: usize,
    pub hits: Vec<usize>,
    pub false_alarms: Vec<usize>,
}

impl Tally {
    fn new(trials: usize) -> Self {
        Self {
            trials,
            hits: vec![0; THRESHOLDS.len()],
            false_alarms: vec![0; THRESHOLDS.len()],
        }
    }

    /// Lowest threshold that never fired on the ambient and still heard at
    /// least `MIN_HIT_RATE` of the spoken trials; lower means more forgiving
    /// of a tired or distant voice, so among the clean ones it is the best.
    pub fn suggestion(&self) -> Option<f32> {
        if self.trials == 0 {
            return None;
        }
        THRESHOLDS
            .iter()
            .enumerate()
            .find_map(|(index, threshold)| {
                let rate = self.hits[index] as f32 / self.trials as f32;
                (self.false_alarms[index] == 0 && rate >= MIN_HIT_RATE).then_some(*threshold)
            })
    }
}

fn detectors(config: &EarConfig) -> Result<Vec<WakeDetector>, String> {
    THRESHOLDS
        .iter()
        .map(|threshold| {
            WakeDetector::load(
                config.active_wakeword_path(),
                *threshold,
                config.wake_min_scores,
            )
        })
        .collect()
}

fn reset_all(detectors: &mut [WakeDetector]) {
    detectors.iter_mut().for_each(WakeDetector::reset);
}

async fn next_frame(frames: &mut mpsc::Receiver<Vec<i16>>) -> Result<Vec<i16>, String> {
    frames.recv().await.ok_or_else(|| {
        tr(
            "o microfone parou de enviar áudio",
            "the microphone stopped sending audio",
        )
        .to_string()
    })
}

fn frames_in(seconds: usize) -> usize {
    seconds * SAMPLE_RATE as usize / FRAME_SAMPLES
}

fn service_is_running() -> bool {
    std::process::Command::new("systemctl")
        .args(["--user", "is-active", "--quiet", "lumard-ear"])
        .status()
        .is_ok_and(|status| status.success())
}

pub async fn run(config: &EarConfig, trials: usize, ambient_seconds: usize) -> Result<(), String> {
    if service_is_running() {
        return Err(tr("o lumard-ear está rodando e responderia ao teste. Pare com: systemctl --user stop lumard-ear (e religue depois).", "lumard-ear is running and would answer the test. Stop it with: systemctl --user stop lumard-ear (and turn it back on afterwards).").to_string());
    }
    let mut detectors = detectors(config)?;
    let (frames_tx, mut frames) = mpsc::channel::<Vec<i16>>(512);
    let _mic = Mic::start(frames_tx)?;
    let mut tally = Tally::new(trials);

    println!(
        "{}", trf!("Parte 1: diga \"Lumard\" quando aparecer cada linha, no tom do dia a dia. {trials} vezes.", "Part 1: say \"Lumard\" when each line shows up, in your everyday tone. {trials} times."
    ));
    for trial in 1..=trials {
        println!(
            "{}",
            trf!(
                "[{trial}/{trials}] Diga \"Lumard\"…",
                "[{trial}/{trials}] Say \"Lumard\"…"
            )
        );
        while frames.try_recv().is_ok() {}
        reset_all(&mut detectors);
        let mut heard = vec![false; THRESHOLDS.len()];
        for _ in 0..frames_in(TRIAL_SECONDS) {
            let frame = next_frame(&mut frames).await?;
            for (index, detector) in detectors.iter_mut().enumerate() {
                if detector.push(&frame).is_some() {
                    heard[index] = true;
                }
            }
        }
        for (index, flag) in heard.iter().enumerate() {
            if *flag {
                tally.hits[index] += 1;
            }
        }
        for _ in 0..frames_in(PAUSE_SECONDS) {
            next_frame(&mut frames).await?;
        }
    }

    println!("{}", trf!("\nParte 2: NÃO fale \"Lumard\". Fique {ambient_seconds}s com o ambiente de sempre (conversa, TV, música, teclado). Escutando…", "\nPart 2: do NOT say \"Lumard\". Stay {ambient_seconds}s with the usual surroundings (conversation, TV, music, keyboard). Listening…"));
    while frames.try_recv().is_ok() {}
    reset_all(&mut detectors);
    for _ in 0..frames_in(ambient_seconds) {
        let frame = next_frame(&mut frames).await?;
        for (index, detector) in detectors.iter_mut().enumerate() {
            if detector.push(&frame).is_some() {
                tally.false_alarms[index] += 1;
                detector.reset();
            }
        }
    }

    print_report(&tally, ambient_seconds, config.wake_threshold);
    Ok(())
}

fn print_report(tally: &Tally, ambient_seconds: usize, current: f32) {
    println!(
        "{}",
        trf!(
            "\nlimiar  acertos         falsos alarmes (em {ambient_seconds}s)",
            "\nthreshold  hits         false alarms (in {ambient_seconds}s)"
        )
    );
    for (index, threshold) in THRESHOLDS.iter().enumerate() {
        let marker = if (*threshold - current).abs() < 0.001 {
            "  <- atual"
        } else {
            ""
        };
        println!(
            "{threshold:.2}    {:>2}/{} ({:>3.0}%)    {}{marker}",
            tally.hits[index],
            tally.trials,
            100.0 * tally.hits[index] as f32 / tally.trials.max(1) as f32,
            tally.false_alarms[index]
        );
    }
    match tally.suggestion() {
        Some(threshold) => println!(
            "{}", trf!("\nSugestão: EAR_WAKE_THRESHOLD={threshold:.2} (nenhum falso alarme e pelo menos {:.0}% de acertos)", "\nSuggestion: EAR_WAKE_THRESHOLD={threshold:.2} (no false alarm and at least {:.0}% hits)",
            MIN_HIT_RATE * 100.0
        )),
        None => println!(
            "{}", trf!("\nNenhum limiar tirou os falsos alarmes mantendo {:.0}% de acertos. Grave mais amostras em situações parecidas com o ambiente (`lumard-ear train add`) ou aumente EAR_WAKE_MIN_SCORES.", "\nNo threshold removed the false alarms while keeping {:.0}% hits. Record more samples in situations close to your surroundings (`lumard-ear train add`) or raise EAR_WAKE_MIN_SCORES.",
            MIN_HIT_RATE * 100.0
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tally(hits: [usize; 10], false_alarms: [usize; 10]) -> Tally {
        Tally {
            trials: 50,
            hits: hits.to_vec(),
            false_alarms: false_alarms.to_vec(),
        }
    }

    #[test]
    fn suggests_the_lowest_clean_threshold_that_still_hears_you() {
        let result = tally(
            [50, 50, 49, 48, 47, 45, 40, 30, 10, 2],
            [9, 6, 3, 1, 0, 0, 0, 0, 0, 0],
        );
        assert_eq!(result.suggestion(), Some(0.60));
    }

    #[test]
    fn skips_clean_thresholds_that_miss_too_many_calls() {
        let result = tally(
            [50, 50, 50, 49, 46, 40, 30, 20, 10, 2],
            [5, 5, 4, 3, 0, 0, 0, 0, 0, 0],
        );
        assert_eq!(result.suggestion(), Some(0.60));
        let strict = tally(
            [50, 50, 50, 49, 40, 30, 20, 10, 5, 1],
            [5, 5, 4, 3, 0, 0, 0, 0, 0, 0],
        );
        assert_eq!(strict.suggestion(), None);
    }

    #[test]
    fn no_trials_gives_no_suggestion() {
        assert_eq!(Tally::new(0).suggestion(), None);
    }
}
