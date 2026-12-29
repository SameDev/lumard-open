use lumard_language::{tr, trf};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use tokio::sync::mpsc;

pub const SAMPLE_RATE: u32 = 16_000;
pub const FRAME_SAMPLES: usize = 256;

/// Microphone capture through PipeWire (`pw-record --raw`), which already
/// resamples to 16 kHz mono s16 — no audio stack linked into this binary.
/// Dropping it kills the recorder, so muting really releases the mic.
pub struct Mic {
    child: Child,
    echo: Option<Child>,
}

impl Mic {
    pub fn start(frames: mpsc::Sender<Vec<i16>>) -> Result<Self, String> {
        Self::start_filtered(frames, false)
    }

    pub fn start_filtered(
        frames: mpsc::Sender<Vec<i16>>,
        echo_cancel: bool,
    ) -> Result<Self, String> {
        let target = format!("lumard-echo-source-{}", std::process::id());
        let mut echo = if echo_cancel {
            let args = format!("{{ monitor.mode = true audio.channels = 1 source.props = {{ node.name = {target} priority.session = 0 }} }}");
            let mut child = Command::new("pw-cli")
                .args([
                    "--monitor",
                    "load-module",
                    "libpipewire-module-echo-cancel",
                    &args,
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::inherit())
                .spawn()
                .map_err(|error| {
                    trf!(
                        "não consegui iniciar cancelamento de eco: {error}",
                        "could not start echo cancellation: {error}"
                    )
                })?;
            std::thread::sleep(std::time::Duration::from_millis(300));
            if let Ok(Some(status)) = child.try_wait() {
                return Err(trf!(
                    "cancelamento de eco encerrou: {status}",
                    "echo cancellation ended: {status}"
                ));
            }
            Some(child)
        } else {
            None
        };
        let mut command = Command::new("pw-record");
        if echo_cancel {
            command.args(["--target", &target]);
        }
        let result = command
            .args([
                "--raw",
                "--rate",
                "16000",
                "--channels",
                "1",
                "--format",
                "s16",
                "-",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let mut child = match result {
            Ok(child) => child,
            Err(error) => {
                if let Some(echo) = &mut echo {
                    let _ = echo.kill();
                    let _ = echo.wait();
                }
                return Err(trf!(
                    "não consegui iniciar o pw-record: {error}",
                    "could not start pw-record: {error}"
                ));
            }
        };
        let mut stdout = child
            .stdout
            .take()
            .ok_or(tr("pw-record sem stdout", "pw-record without stdout"))?;
        std::thread::spawn(move || {
            let mut bytes = vec![0u8; FRAME_SAMPLES * 2];
            while stdout.read_exact(&mut bytes).is_ok() {
                let frame = bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| i16::from_le_bytes(*pair))
                    .collect();
                if frames.blocking_send(frame).is_err() {
                    break;
                }
            }
        });
        Ok(Self { child, echo })
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
            && self
                .echo
                .as_mut()
                .is_none_or(|child| matches!(child.try_wait(), Ok(None)))
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(echo) = &mut self.echo {
            let _ = echo.kill();
            let _ = echo.wait();
        }
    }
}

pub struct Playback {
    child: Child,
}

impl Playback {
    pub fn start(path: &Path) -> Result<Self, String> {
        Command::new("pw-play")
            .arg(path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|child| Self { child })
            .map_err(|error| {
                trf!(
                    "não consegui iniciar o pw-play: {error}",
                    "could not start pw-play: {error}"
                )
            })
    }

    pub fn finished(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }

    pub fn pause(&mut self) -> bool {
        self.signal("-STOP")
    }

    pub fn resume(&mut self) -> bool {
        self.signal("-CONT")
    }

    fn signal(&self, signal: &str) -> bool {
        Command::new("kill")
            .args([signal, &self.child.id().to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    pub fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn encode_wav(samples: &[i16]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for sample in samples {
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    wav
}

/// Loudness of a spoken reply every `window_ms`, so the screen can follow
/// what is actually coming out of the speakers. Only 16-bit PCM WAV is read;
/// anything else yields no envelope and the screen simply gets no levels.
pub fn speech_envelope(wav: &[u8], window_ms: u32) -> Vec<f32> {
    if wav.len() < 12 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return Vec::new();
    }
    let (mut rate, mut channels, mut bits, mut format) = (0u32, 0usize, 0u16, 0u16);
    let mut offset = 12;
    while offset + 8 <= wav.len() {
        let size = u32::from_le_bytes([
            wav[offset + 4],
            wav[offset + 5],
            wav[offset + 6],
            wav[offset + 7],
        ]) as usize;
        let body = offset + 8;
        let end = body.saturating_add(size).min(wav.len());
        match &wav[offset..offset + 4] {
            b"fmt " if end - body >= 16 => {
                format = u16::from_le_bytes([wav[body], wav[body + 1]]);
                channels = usize::from(u16::from_le_bytes([wav[body + 2], wav[body + 3]]));
                rate = u32::from_le_bytes([
                    wav[body + 4],
                    wav[body + 5],
                    wav[body + 6],
                    wav[body + 7],
                ]);
                bits = u16::from_le_bytes([wav[body + 14], wav[body + 15]]);
            }
            b"data" => {
                if format != 1 || bits != 16 || channels == 0 || rate == 0 {
                    return Vec::new();
                }
                let frame_bytes = channels * 2;
                let per_window = ((rate as usize * window_ms as usize) / 1000).max(1);
                let frames: Vec<f32> = wav[body..end]
                    .chunks_exact(frame_bytes)
                    .map(|frame| f32::from(i16::from_le_bytes([frame[0], frame[1]])) / 32_768.0)
                    .collect();
                return frames
                    .chunks(per_window)
                    .map(|window| {
                        let mean_square = window.iter().map(|value| value * value).sum::<f32>()
                            / window.len() as f32;
                        (mean_square.sqrt() * 5.0).min(1.0)
                    })
                    .collect();
            }
            _ => {}
        }
        offset = body.saturating_add(size + (size & 1));
    }
    Vec::new()
}

fn tones(parts: &[(f32, usize)], amplitude: f32) -> Vec<u8> {
    let samples: Vec<i16> = parts
        .iter()
        .flat_map(|(frequency, millis)| {
            let count = SAMPLE_RATE as usize * millis / 1000;
            (0..count).map(move |index| {
                let t = index as f32 / SAMPLE_RATE as f32;
                let fade = ((count - index) as f32 / count as f32).min(1.0);
                ((2.0 * std::f32::consts::PI * frequency * t).sin() * amplitude * fade) as i16
            })
        })
        .collect();
    encode_wav(&samples)
}

/// Short two-tone chime: the audible "estou ouvindo" after the wake word.
pub fn chime_wav() -> Vec<u8> {
    tones(&[(660.0, 70), (990.0, 90)], 9_000.0)
}

/// One soft blip: "te ouvi", played when the request ends and the thinking
/// starts, so silence while the model works is not mistaken for a miss.
pub fn heard_wav() -> Vec<u8> {
    tones(&[(880.0, 60)], 6_000.0)
}

/// Two falling notes: "encerrei", when the Lumard stopped waiting for a
/// request (nobody spoke after the wake word or in the follow-up window).
pub fn closed_wav() -> Vec<u8> {
    tones(&[(660.0, 70), (440.0, 110)], 6_000.0)
}

pub fn write_temp(data_dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let path = data_dir.join(name);
    std::fs::write(&path, bytes).map_err(|error| {
        trf!(
            "não consegui gravar {}: {error}",
            "could not record {}: {error}",
            path.display()
        )
    })?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_a_mono_16k_wav_header() {
        let wav = encode_wav(&[0, 1, -1]);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(
            u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]),
            16_000
        );
        assert_eq!(wav.len(), 44 + 6);
    }

    #[test]
    fn speech_envelope_follows_loudness_per_window() {
        let mut samples = vec![0i16; 1_600];
        samples.extend(vec![8_000i16; 1_600]);
        let envelope = speech_envelope(&encode_wav(&samples), 100);
        assert_eq!(envelope.len(), 2);
        assert_eq!(envelope[0], 0.0);
        assert!(envelope[1] > 0.5 && envelope[1] <= 1.0);
        assert!(speech_envelope(b"not a wav", 100).is_empty());
    }

    #[test]
    fn chime_is_a_valid_short_wav() {
        let wav = chime_wav();
        assert_eq!(&wav[0..4], b"RIFF");
        assert!(wav.len() < 16_000 * 2);
    }

    #[test]
    fn cue_sounds_are_valid_and_distinct() {
        let (chime, heard, closed) = (chime_wav(), heard_wav(), closed_wav());
        for wav in [&chime, &heard, &closed] {
            assert_eq!(&wav[0..4], b"RIFF");
            assert_eq!(&wav[8..12], b"WAVE");
        }
        assert!(heard.len() < chime.len());
        assert!(closed.len() > chime.len());
        assert_ne!(heard, closed);
    }
}
