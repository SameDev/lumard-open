use std::path::Path;
use std::time::Duration;

use tokio::process::Command;

use crate::config::Config;
use lumard_language::tr;

pub fn valid_wav(bytes: &[u8]) -> bool {
    bytes.len() > 44 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE"
}

fn configured_path(value: &str, fallback: &str) -> Option<String> {
    if !value.is_empty() {
        Some(value.to_string())
    } else {
        std::env::var_os("PATH").and_then(|path| {
            std::env::split_paths(&path)
                .map(|entry| entry.join(fallback))
                .find(|entry| entry.is_file())
                .map(|entry| entry.to_string_lossy().into_owned())
        })
    }
}

fn safe_environment(command: &mut Command) {
    command.env_clear();
    for (key, value) in std::env::vars() {
        let uppercase = key.to_ascii_uppercase();
        if uppercase.contains("API_KEY")
            || uppercase.contains("ACCESS_TOKEN")
            || uppercase.contains("AUTH_TOKEN")
            || uppercase.ends_with("TOKEN")
            || uppercase.contains("SECRET")
            || uppercase.contains("PASSWORD")
            || uppercase.contains("CREDENTIAL")
        {
            continue;
        }
        command.env(key, value);
    }
}

/// Biases Whisper toward the words spoken to Lumard; without it "Lumard,
/// toca Back in Black" came back as "Plummerge, topo black and black" and
/// "toque aí" as "Toquei", which the voice shortcuts can't match.
fn whisper_vocabulary() -> &'static str {
    tr(
        "Lumard, toca aí, toque, pausa, próxima, continua, volta a música, abre o Spotify, Obsidian.",
        "Lumard, play, pause, next song, continue, status report, focus mode, open Spotify, Obsidian, Claude Code, Tailscale.",
    )
}

/// Speech follows the app's language. `WHISPER_LANGUAGE` only matters for
/// something else (`auto`, `es`…): `pt` was the shipped default, so existing
/// `.env` files carry it without the user having chosen it.
fn whisper_language(configured: &str) -> &str {
    match configured {
        "" | "pt" => tr("pt", "en"),
        other => other,
    }
}

/// Piper needs one model per language; with a single one configured, that is
/// the one the user has.
fn piper_model(config: &Config) -> (&str, &str) {
    if lumard_language::is_english() && !config.piper_model_path_en.is_empty() {
        (
            &config.piper_model_path_en,
            &config.piper_model_config_path_en,
        )
    } else {
        (&config.piper_model_path, &config.piper_model_config_path)
    }
}

/// Whisper encodes a fixed 30 s window (1500 frames, 50 per second) no
/// matter how short the clip is; sizing the window to the clip makes a
/// spoken command ~2.5x faster with the same text. The 512 floor keeps
/// short commands from losing words.
fn audio_context_for(wav_len: usize) -> usize {
    let seconds = wav_len.saturating_sub(44) as f64 / 32_000.0;
    let frames = (seconds * 50.0).ceil() as usize + 128;
    frames.clamp(512, 1500)
}

pub async fn transcribe(bytes: Vec<u8>, config: &Config) -> Result<String, &'static str> {
    let executable = configured_path(&config.whisper_cpp_path, "whisper-cli")
        .ok_or("VOICE_STT_NOT_INSTALLED")?;
    if config.whisper_model_path.is_empty() || !Path::new(&config.whisper_model_path).is_file() {
        return Err("VOICE_STT_MODEL_MISSING");
    }
    let bytes_len = bytes.len();
    let path = config
        .data_dir
        .join(format!("voice-{}.wav", uuid::Uuid::new_v4()));
    tokio::fs::write(&path, bytes)
        .await
        .map_err(|_| "VOICE_STT_FAILED")?;
    let audio_ctx = audio_context_for(bytes_len);
    let mut command = Command::new(executable);
    command
        .args(["-m", &config.whisper_model_path, "-f"])
        .arg(&path)
        .args([
            "-l",
            whisper_language(&config.whisper_language),
            "-nt",
            "-ac",
            &audio_ctx.to_string(),
            "--prompt",
            whisper_vocabulary(),
        ])
        .kill_on_drop(true);
    safe_environment(&mut command);
    let result = tokio::time::timeout(Duration::from_secs(30), command.output()).await;
    let _ = tokio::fs::remove_file(&path).await;
    let output = result
        .map_err(|_| "VOICE_STT_FAILED")?
        .map_err(|_| "VOICE_STT_FAILED")?;
    if !output.status.success() {
        return Err("VOICE_STT_FAILED");
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Ok(text)
}

pub struct TimedSegment {
    pub start_ms: u64,
    pub text: String,
}

fn parse_clock_ms(clock: &str) -> Option<u64> {
    let mut parts = clock.trim().split(':');
    let hours: u64 = parts.next()?.parse().ok()?;
    let minutes: u64 = parts.next()?.parse().ok()?;
    let (seconds, millis) = parts.next()?.split_once(['.', ','])?;
    Some(
        ((hours * 60 + minutes) * 60 + seconds.parse::<u64>().ok()?) * 1000
            + millis.parse::<u64>().ok()?,
    )
}

/// whisper-cli prints `[00:00:01.000 --> 00:00:04.500]  text` per segment.
pub fn parse_timed_segments(output: &str) -> Vec<TimedSegment> {
    output
        .lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix('[')?;
            let (range, text) = rest.split_once(']')?;
            let (start, _) = range.split_once("-->")?;
            let text = text.trim();
            if text.is_empty() {
                return None;
            }
            Some(TimedSegment {
                start_ms: parse_clock_ms(start)?,
                text: text.to_string(),
            })
        })
        .collect()
}

/// Feeds `input` to a filter process (ffmpeg, piper) and returns what it prints.
/// Writing and reading must overlap: once the filter's output passes the
/// 64 KB pipe buffer it stops reading until someone drains it, so writing
/// all the input first deadlocks on anything longer than ~13 s of speech.
/// The child is killed if it overruns `limit`.
async fn run_filter(mut command: Command, input: Vec<u8>, limit: Duration) -> Result<Vec<u8>, ()> {
    use tokio::io::AsyncWriteExt;
    command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true);
    safe_environment(&mut command);
    let mut child = command.spawn().map_err(|_| ())?;
    let mut stdin = child.stdin.take().ok_or(())?;
    let writer = tokio::spawn(async move {
        let _ = stdin.write_all(&input).await;
        let _ = stdin.shutdown().await;
    });
    let output = tokio::time::timeout(limit, child.wait_with_output()).await;
    writer.abort();
    let output = output.map_err(|_| ())?.map_err(|_| ())?;
    output.status.success().then_some(output.stdout).ok_or(())
}

pub async fn convert_to_wav(bytes: Vec<u8>) -> Result<Vec<u8>, &'static str> {
    if bytes.is_empty() || bytes.len() > 20_000_000 {
        return Err("VOICE_AUDIO_INVALID");
    }
    let ffmpeg = configured_path("", "ffmpeg").ok_or("VOICE_AUDIO_CONVERSION_FAILED")?;
    let mut command = Command::new(ffmpeg);
    command.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-i",
        "pipe:0",
        "-ac",
        "1",
        "-ar",
        "16000",
        "-f",
        "wav",
        "pipe:1",
    ]);
    let wav = run_filter(command, bytes, Duration::from_secs(30))
        .await
        .map_err(|_| "VOICE_AUDIO_CONVERSION_FAILED")?;
    if !valid_wav(&wav) {
        return Err("VOICE_AUDIO_CONVERSION_FAILED");
    }
    Ok(wav)
}

async fn run_piper(text: &str, config: &Config) -> Result<Vec<u8>, &'static str> {
    let executable =
        configured_path(&config.piper_path, "piper").ok_or("VOICE_TTS_NOT_INSTALLED")?;
    let (model, model_config) = piper_model(config);
    if model.is_empty()
        || model_config.is_empty()
        || !Path::new(model).is_file()
        || !Path::new(model_config).is_file()
    {
        return Err("VOICE_TTS_MODEL_MISSING");
    }
    let mut command = Command::new(executable);
    command.args([
        "--model",
        model,
        "--config",
        model_config,
        "--output_file",
        "-",
        "--noise_scale",
        &config.piper_noise_scale.to_string(),
        "--noise_w",
        &config.piper_noise_w.to_string(),
        "--length_scale",
        &config.piper_length_scale.to_string(),
        "--sentence_silence",
        &config.piper_sentence_silence.to_string(),
    ]);
    let wav = run_filter(command, text.as_bytes().to_vec(), Duration::from_secs(20))
        .await
        .map_err(|_| "VOICE_TTS_FAILED")?;
    if wav.is_empty() {
        return Err("VOICE_TTS_FAILED");
    }
    Ok(wav)
}

async fn run_kokoro(text: &str, config: &Config) -> Result<Vec<u8>, &'static str> {
    if config.kokoro_url.is_empty() {
        return Err("VOICE_TTS_NOT_INSTALLED");
    }
    let response = reqwest::Client::new()
        .post(format!("{}/speak", config.kokoro_url.trim_end_matches('/')))
        .timeout(Duration::from_secs(25))
        .json(&serde_json::json!({
            "text": text,
            "voice": tr(&config.kokoro_voice, &config.kokoro_voice_en),
            "lang": tr("pt-br", "en-us"),
            "speed": config.kokoro_speed,
        }))
        .send()
        .await
        .map_err(|_| "VOICE_TTS_FAILED")?;
    if !response.status().is_success() {
        return Err("VOICE_TTS_FAILED");
    }
    let wav = response
        .bytes()
        .await
        .map_err(|_| "VOICE_TTS_FAILED")?
        .to_vec();
    if valid_wav(&wav) {
        Ok(wav)
    } else {
        Err("VOICE_TTS_FAILED")
    }
}

async fn speak(text: &str, config: &Config) -> Result<Vec<u8>, &'static str> {
    if config.tts_engine == "kokoro" {
        match run_kokoro(text, config).await {
            Ok(wav) => return Ok(wav),
            Err(code) => tracing::warn!(code, "kokoro indisponível; usando o Piper"),
        }
    }
    run_piper(text, config).await
}

pub async fn synthesize(
    text: String,
    config: &Config,
) -> Result<(Vec<u8>, &'static str), &'static str> {
    let wav = speak(&crate::speech_text::for_speech(&text), config).await?;
    if let Some(ffmpeg) = configured_path("", "ffmpeg") {
        let mut command = Command::new(ffmpeg);
        command.args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-i",
            "pipe:0",
            "-f",
            "ogg",
            "-c:a",
            "libvorbis",
            "-q:a",
            "4",
            "pipe:1",
        ]);
        if let Ok(ogg) = run_filter(command, wav.clone(), Duration::from_secs(20)).await {
            if !ogg.is_empty() {
                return Ok((ogg, "audio/ogg"));
            }
        }
    }
    Ok((wav, "audio/wav"))
}

#[cfg(test)]
mod tests {
    use super::{audio_context_for, run_filter, run_kokoro, speak, valid_wav};
    use crate::config::Config;
    use std::time::Duration;
    use tokio::process::Command;

    #[tokio::test]
    async fn filters_output_larger_than_the_pipe_buffer_without_deadlocking() {
        let input = vec![7u8; 2_000_000];
        let output = run_filter(Command::new("cat"), input.clone(), Duration::from_secs(10))
            .await
            .expect("cat finishes");
        assert_eq!(output, input);
    }

    #[tokio::test]
    async fn kills_a_filter_that_overruns_its_time_limit() {
        let mut command = Command::new("sleep");
        command.arg("30");
        let started = std::time::Instant::now();
        assert!(run_filter(command, Vec::new(), Duration::from_millis(300))
            .await
            .is_err());
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn sizes_the_whisper_window_to_the_clip() {
        assert_eq!(audio_context_for(44 + 32_000 * 3), 512);
        assert_eq!(audio_context_for(44 + 32_000 * 15), 878);
        assert_eq!(audio_context_for(44 + 32_000 * 60), 1500);
    }

    #[test]
    fn validates_wav_header() {
        let mut bytes = vec![0; 48];
        bytes[0..4].copy_from_slice(b"RIFF");
        bytes[8..12].copy_from_slice(b"WAVE");
        assert!(valid_wav(&bytes));
        assert!(!valid_wav(&[0; 48]));
    }

    fn fake_wav() -> Vec<u8> {
        let mut bytes = vec![0u8; 64];
        bytes[0..4].copy_from_slice(b"RIFF");
        bytes[8..12].copy_from_slice(b"WAVE");
        bytes
    }

    async fn serve_once(status: &'static str, body: Vec<u8>) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("accept");
            let mut buffer = vec![0u8; 8192];
            let _ = socket.read(&mut buffer).await;
            let head = format!("HTTP/1.1 {status}\r\ncontent-type: audio/wav\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
            let _ = socket.write_all(head.as_bytes()).await;
            let _ = socket.write_all(&body).await;
        });
        format!("http://{address}")
    }

    fn kokoro_config(url: String) -> Config {
        Config {
            tts_engine: "kokoro".to_string(),
            kokoro_url: url,
            ..Config::test_default()
        }
    }

    #[tokio::test]
    async fn fetches_speech_from_the_kokoro_server() {
        let url = serve_once("200 OK", fake_wav()).await;
        let wav = run_kokoro("olá", &kokoro_config(url)).await.expect("wav");
        assert!(valid_wav(&wav));
    }

    #[tokio::test]
    async fn rejects_kokoro_answers_that_are_not_wav() {
        let url = serve_once("200 OK", b"nao e audio".to_vec()).await;
        assert_eq!(
            run_kokoro("olá", &kokoro_config(url)).await,
            Err("VOICE_TTS_FAILED")
        );
        let url = serve_once("500 Internal Server Error", Vec::new()).await;
        assert_eq!(
            run_kokoro("olá", &kokoro_config(url)).await,
            Err("VOICE_TTS_FAILED")
        );
    }

    #[tokio::test]
    async fn falls_back_to_piper_when_kokoro_is_down() {
        let config = kokoro_config("http://127.0.0.1:1".to_string());
        assert!(matches!(
            speak("olá", &config).await,
            Err("VOICE_TTS_NOT_INSTALLED" | "VOICE_TTS_MODEL_MISSING")
        ));
    }
}
