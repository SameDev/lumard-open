use lumard_language::{tr, trf};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::signal::unix::{signal, SignalKind};
use tokio::sync::mpsc;

use crate::alerts::{self, CoreSignal};
use crate::audio::{
    chime_wav, closed_wav, encode_wav, heard_wav, speech_envelope, write_temp, Mic, Playback,
};
use crate::config::EarConfig;
use crate::core::{confirmation_notice, spoken_reply, CoreClient, SpokenAudio};
use crate::presence::{in_call, user_is_present};
use crate::segmenter::{clean_request, SegmentStep, Segmenter, SegmenterConfig, PREROLL_FRAMES};
use crate::speech_chunks::split_for_speech;
use crate::wake::WakeDetector;

const COMMAND_START_TIMEOUT_MS: u32 = 5_000;
const CALL_CHECK_EVERY: Duration = Duration::from_secs(5);

enum Phase {
    Idle,
    Listening(Segmenter),
    Thinking,
    Speaking(Playback),
}

enum Outcome {
    Speak(SpokenAudio, u64),
    /// First clip of a reply that keeps being synthesized in the background;
    /// `Chunk`s follow, then `ChunksDone`. All carry the turn they belong to
    /// so a cancelled turn's leftovers are ignored.
    SpeakStream(SpokenAudio, u64),
    Chunk(SpokenAudio, u64),
    ChunksDone(u64),
    /// The request is taking a while: say something short now so silence
    /// doesn't read as "it didn't work".
    Ack(u64),
    Nothing(u64),
}

impl Outcome {
    fn epoch(&self) -> u64 {
        match self {
            Self::Speak(_, epoch)
            | Self::SpeakStream(_, epoch)
            | Self::Chunk(_, epoch)
            | Self::ChunksDone(epoch)
            | Self::Ack(epoch)
            | Self::Nothing(epoch) => *epoch,
        }
    }
}

#[derive(Default)]
struct BargeIn {
    voiced_frames: u32,
    paused_at: Option<Instant>,
    cooldown_until: Option<Instant>,
}

impl BargeIn {
    fn observe(&mut self, voice: bool, now: Instant) -> Option<bool> {
        if let Some(paused) = self.paused_at {
            if now.duration_since(paused) >= Duration::from_secs(2) {
                self.paused_at = None;
                self.voiced_frames = 0;
                self.cooldown_until = Some(now + Duration::from_secs(2));
                return Some(false);
            }
            return None;
        }
        if self.cooldown_until.is_some_and(|until| now < until) {
            return None;
        }
        self.voiced_frames = if voice { self.voiced_frames + 1 } else { 0 };
        if self.voiced_frames >= 10 {
            self.paused_at = Some(now);
            return Some(true);
        }
        None
    }
}

const ACK_AFTER: Duration = Duration::from_millis(1_500);
fn ack_phrases() -> [&'static str; 4] {
    tr(
        [
            "Deixa comigo.",
            "Um momento.",
            "Já vejo isso.",
            "Certo, um instante.",
        ],
        [
            "Leave it to me.",
            "One moment.",
            "Let me see.",
            "Right, just a second.",
        ],
    )
}

/// Synthesizes the acknowledgement phrases once, in the background, so
/// playing one later costs nothing. Retries while the Core is starting, and
/// replaces the previous ones when the language changes.
fn prepare_acks(core: CoreClient, data_dir: PathBuf, ready: Arc<Mutex<Vec<PathBuf>>>) {
    let phrases = ack_phrases();
    ready.lock().expect("ack list mutex poisoned").clear();
    tokio::spawn(async move {
        for (index, phrase) in phrases.iter().enumerate() {
            for _ in 0..20 {
                if let Ok(audio) = core.speak(phrase).await {
                    let name = format!("ear-ack-{index}.{}", audio.extension);
                    if let Ok(path) = write_temp(&data_dir, &name, &audio.bytes) {
                        ready.lock().expect("ack list mutex poisoned").push(path);
                    }
                    break;
                }
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        }
    });
}

pub struct Ear {
    config: EarConfig,
    core: CoreClient,
    vad: earshot::Detector,
    wake: WakeDetector,
    phase: Phase,
    follow_up: bool,
    chime_path: PathBuf,
    chime: Option<Playback>,
    heard_path: PathBuf,
    closed_path: PathBuf,
    cue: Option<Playback>,
    mic: Option<Mic>,
    frames_tx: mpsc::Sender<Vec<i16>>,
    outcomes_tx: mpsc::Sender<Outcome>,
    pending_alerts: VecDeque<String>,
    history: VecDeque<Vec<i16>>,
    recent_voice: VecDeque<f32>,
    listen_peak: f32,
    idle_frames: u32,
    level_frames: u32,
    level_peak: f32,
    acks: Arc<Mutex<Vec<PathBuf>>>,
    ack_playback: Option<Playback>,
    last_heartbeat: std::time::Instant,
    turn_task: Option<tokio::task::JoinHandle<()>>,
    turn_epoch: u64,
    turn_started_at: Option<Instant>,
    speech_queue: VecDeque<SpokenAudio>,
    chunks_pending: bool,
    speech_levels: Option<SpeechLevels>,
    barge_in: BargeIn,
    in_call: bool,
    call_checked: Option<std::time::Instant>,
}

/// One level report per ~130 ms of listening (frames are 16 ms).
const LEVEL_EVERY_FRAMES: u32 = 8;
const SPEECH_LEVEL_WINDOW_MS: u32 = 130;

/// Loudness of the clip being played, walked by wall-clock time so the
/// screen's mouth follows the real voice. Nothing here is persisted.
struct SpeechLevels {
    started: std::time::Instant,
    envelope: Vec<f32>,
    next: usize,
}

/// RMS of one frame scaled so ordinary speech lands around 0.3–0.8.
fn frame_level(frame: &[i16]) -> f32 {
    if frame.is_empty() {
        return 0.0;
    }
    let mean_square = frame
        .iter()
        .map(|sample| {
            let value = f32::from(*sample) / 32_768.0;
            value * value
        })
        .sum::<f32>()
        / frame.len() as f32;
    (mean_square.sqrt() * 6.0).min(1.0)
}

const HEARTBEAT_EVERY: Duration = Duration::from_secs(20);
/// ~1 s of VAD scores before the wake word fires. Claps and room noise match
/// the word's shape but the VAD never rates them like a voice: on the saved
/// recordings the word peaks at 0.90+, claps/music/ambient mostly below 0.75
/// (`lumard-ear vad-stats`), but live calls from a normal distance peak near
/// 0.3, so it is OFF by default: `EAR_WAKE_VOICE_PEAK` sets the cut (0 = off).
const VOICE_WINDOW_FRAMES: usize = 62;

fn check_wake_word(
    wake: &mut WakeDetector,
    recent_voice: &VecDeque<f32>,
    wake_voice_peak: f32,
    frame: &[i16],
) -> Option<f32> {
    let score = wake.push(frame)?;
    let voice_peak = recent_voice.iter().copied().fold(0.0, f32::max);
    if wake_voice_peak > 0.0 && voice_peak < wake_voice_peak {
        tracing::info!(
            score,
            voice_peak,
            "wake word ignorada: sem voz (palma, estalo ou ruído)"
        );
        wake.reset();
        return None;
    }
    Some(score)
}

impl Ear {
    pub async fn run(config: EarConfig) -> Result<(), String> {
        let token = config.read_token()?;
        let wake = WakeDetector::load(
            config.active_wakeword_path(),
            config.wake_threshold,
            config.wake_min_scores,
        )?;
        let core = CoreClient::new(config.core_url.clone(), token);
        if let Some(language) = core.language().await {
            lumard_language::set_code(&language);
        }
        let chime_path = write_temp(&config.data_dir, "ear-chime.wav", &chime_wav())?;
        let heard_path = write_temp(&config.data_dir, "ear-heard.wav", &heard_wav())?;
        let closed_path = write_temp(&config.data_dir, "ear-closed.wav", &closed_wav())?;
        let (frames_tx, mut frames) = mpsc::channel::<Vec<i16>>(512);
        let (outcomes_tx, mut outcomes) = mpsc::channel::<Outcome>(8);
        let (alerts_tx, mut alerts_rx) = mpsc::channel::<CoreSignal>(16);
        alerts::start(core.clone(), alerts_tx);
        let mut toggle_mute =
            signal(SignalKind::user_defined1()).map_err(|error| error.to_string())?;
        let mut push_to_talk =
            signal(SignalKind::user_defined2()).map_err(|error| error.to_string())?;
        let mut tick = tokio::time::interval(Duration::from_millis(100));

        let mut ear = Ear {
            mic: Some(Mic::start_filtered(frames_tx.clone(), config.echo_cancel)?),
            config,
            core,
            vad: earshot::Detector::default(),
            wake,
            phase: Phase::Idle,
            follow_up: false,
            chime_path,
            chime: None,
            heard_path,
            closed_path,
            cue: None,
            frames_tx,
            outcomes_tx,
            pending_alerts: VecDeque::new(),
            history: VecDeque::with_capacity(PREROLL_FRAMES),
            recent_voice: VecDeque::with_capacity(VOICE_WINDOW_FRAMES),
            listen_peak: 0.0,
            idle_frames: 0,
            level_frames: 0,
            level_peak: 0.0,
            acks: Arc::new(Mutex::new(Vec::new())),
            ack_playback: None,
            last_heartbeat: std::time::Instant::now(),
            turn_task: None,
            turn_epoch: 0,
            turn_started_at: None,
            speech_queue: VecDeque::new(),
            chunks_pending: false,
            speech_levels: None,
            barge_in: BargeIn::default(),
            in_call: false,
            call_checked: None,
        };
        prepare_acks(
            ear.core.clone(),
            ear.config.data_dir.clone(),
            ear.acks.clone(),
        );
        ear.publish("idle");
        tracing::info!("lumard-ear ouvindo; diga \"Lumard\"");
        if crate::greeting::claim_greeting() {
            ear.greet();
        }

        loop {
            tokio::select! {
                Some(frame) = frames.recv() => ear.on_frame(&frame),
                Some(outcome) = outcomes.recv() => ear.on_outcome(outcome),
                Some(signal) = alerts_rx.recv() => match signal {
                    CoreSignal::Alert(alert) if ear.config.speak_alerts => {
                        ear.pending_alerts.push_back(alert);
                        ear.deliver_alert();
                    }
                    CoreSignal::Alert(_) => {}
                    CoreSignal::Command(command) => ear.on_command(&command)?,
                    CoreSignal::Language(language) => {
                        let before = lumard_language::is_english();
                        lumard_language::set_code(&language);
                        if lumard_language::is_english() != before {
                            prepare_acks(
                                ear.core.clone(),
                                ear.config.data_dir.clone(),
                                ear.acks.clone(),
                            );
                        }
                    }
                },
                _ = toggle_mute.recv() => ear.toggle_mute()?,
                _ = push_to_talk.recv() => ear.push_to_talk(),
                _ = tick.tick() => ear.on_tick()?,
            }
        }
    }

    /// Speaks the boot greeting. The Core may still be starting when the
    /// session comes up, so synthesis is retried for about a minute.
    fn greet(&mut self) {
        use chrono::Timelike;
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.subsec_nanos() as u64)
            .unwrap_or_default();
        let text = crate::greeting::phrase(
            chrono::Local::now().hour(),
            seed,
            self.config.user_name.as_deref(),
        );
        self.phase = Phase::Thinking;
        let core = self.core.clone();
        let outcomes = self.outcomes_tx.clone();
        let epoch = self.turn_epoch;
        self.turn_task = Some(tokio::spawn(async move {
            let mut outcome = Outcome::Nothing(epoch);
            for _ in 0..20 {
                match core.speak(&text).await {
                    Ok(audio) => {
                        outcome = Outcome::Speak(audio, epoch);
                        break;
                    }
                    Err(_) => tokio::time::sleep(Duration::from_secs(3)).await,
                }
            }
            let _ = outcomes.send(outcome).await;
        }));
    }

    fn publish(&self, state: &'static str) {
        let core = self.core.clone();
        let follow_up = self.follow_up && state == "listening";
        tokio::spawn(async move { core.publish_state(state, None, follow_up).await });
    }

    fn track_level(&mut self, frame: &[i16]) {
        self.level_peak = self.level_peak.max(frame_level(frame));
        self.level_frames += 1;
        if self.level_frames >= LEVEL_EVERY_FRAMES {
            let level = self.level_peak;
            self.level_frames = 0;
            self.level_peak = 0.0;
            let core = self.core.clone();
            tokio::spawn(async move { core.publish_level(level).await });
        }
    }

    fn begin_speech_levels(&mut self, bytes: &[u8]) {
        let envelope = speech_envelope(bytes, SPEECH_LEVEL_WINDOW_MS);
        self.speech_levels = (!envelope.is_empty()).then(|| SpeechLevels {
            started: std::time::Instant::now(),
            envelope,
            next: 0,
        });
    }

    fn track_speech_level(&mut self) {
        let Some(levels) = &mut self.speech_levels else {
            return;
        };
        let due =
            (levels.started.elapsed().as_millis() / u128::from(SPEECH_LEVEL_WINDOW_MS)) as usize;
        if levels.next > due {
            return;
        }
        let level = levels.envelope.get(levels.next).copied();
        levels.next += 1;
        match level {
            Some(level) => {
                let core = self.core.clone();
                tokio::spawn(async move { core.publish_level(level).await });
            }
            None => self.speech_levels = None,
        }
    }

    fn on_frame(&mut self, frame: &[i16]) {
        if matches!(self.phase, Phase::Speaking(_)) && self.barge_in.paused_at.is_none() {
            self.track_speech_level();
        }
        if matches!(self.phase, Phase::Listening(_)) {
            self.track_level(frame);
        }
        let score = self.vad.predict_i16(frame);
        let voice = score >= self.config.vad_threshold;
        if self.recent_voice.len() == VOICE_WINDOW_FRAMES {
            self.recent_voice.pop_front();
        }
        self.recent_voice.push_back(score);
        if matches!(
            self.phase,
            Phase::Idle | Phase::Speaking(_) | Phase::Thinking
        ) {
            if self.history.len() == PREROLL_FRAMES {
                self.history.pop_front();
            }
            self.history.push_back(frame.to_vec());
        } else {
            self.listen_peak = self.listen_peak.max(score);
        }
        match &mut self.phase {
            Phase::Idle => {
                let wake_score = if self.in_call {
                    None
                } else {
                    check_wake_word(
                        &mut self.wake,
                        &self.recent_voice,
                        self.config.wake_voice_peak,
                        frame,
                    )
                };
                if let Some(score) = wake_score {
                    let voice_peak = self.recent_voice.iter().copied().fold(0.0, f32::max);
                    tracing::info!(score, voice_peak, "wake word detectada");
                    self.start_listening(COMMAND_START_TIMEOUT_MS, true, false);
                    return;
                }
                self.idle_frames += 1;
                if self.idle_frames >= 62 {
                    self.idle_frames = 0;
                    let near = self.wake.take_near_miss();
                    if near >= 0.3 {
                        tracing::info!(
                            score = near,
                            threshold = self.config.wake_threshold,
                            "wake word quase detectada"
                        );
                    }
                }
            }
            Phase::Speaking(playback) => {
                if self.config.echo_cancel {
                    let paused_at = self.barge_in.paused_at;
                    if let Some(pause) = self.barge_in.observe(score >= 0.65, Instant::now()) {
                        if pause {
                            if playback.pause() {
                                tracing::info!("fala pausada para ouvir possível interrupção");
                            }
                        } else {
                            playback.resume();
                            if let (Some(paused_at), Some(levels)) =
                                (paused_at, &mut self.speech_levels)
                            {
                                levels.started += paused_at.elapsed();
                            }
                            tracing::info!("fala retomada: chamada não reconhecida");
                        }
                    }
                }
                self.idle_frames += 1;
                if self.idle_frames >= 62 {
                    self.idle_frames = 0;
                    let near = self.wake.take_near_miss();
                    if near >= 0.3 {
                        tracing::info!(
                            score = near,
                            threshold = self.config.wake_threshold,
                            "wake word quase detectada durante fala"
                        );
                    }
                }
                if let Some(score) = check_wake_word(
                    &mut self.wake,
                    &self.recent_voice,
                    self.config.wake_voice_peak,
                    frame,
                ) {
                    tracing::info!(score, "interrompido pela wake word");
                    playback.stop();
                    if self.chunks_pending {
                        let core = self.core.clone();
                        tokio::spawn(async move { core.cancel_turn().await });
                    }
                    self.start_listening(COMMAND_START_TIMEOUT_MS, true, false);
                }
            }
            Phase::Listening(segmenter) => match segmenter.push(frame, voice) {
                SegmentStep::Done(samples) => self.start_turn(samples),
                SegmentStep::NoSpeech => {
                    tracing::info!(
                        vad_peak = self.listen_peak,
                        vad_threshold = self.config.vad_threshold,
                        "nenhum pedido depois da wake word"
                    );
                    self.cue = Playback::start(&self.closed_path).ok();
                    self.go_idle();
                }
                SegmentStep::Waiting | SegmentStep::Recording => {}
            },
            Phase::Thinking => {
                let turn_running = self
                    .turn_task
                    .as_ref()
                    .is_some_and(|task| !task.is_finished());
                if turn_running {
                    if let Some(score) = check_wake_word(
                        &mut self.wake,
                        &self.recent_voice,
                        self.config.wake_voice_peak,
                        frame,
                    ) {
                        tracing::info!(score, "pedido cancelado pela wake word");
                        let core = self.core.clone();
                        tokio::spawn(async move { core.cancel_turn().await });
                        self.start_listening(COMMAND_START_TIMEOUT_MS, true, false);
                    }
                }
            }
        }
    }

    fn drop_turn(&mut self) {
        self.barge_in = BargeIn::default();
        self.turn_epoch = self.turn_epoch.wrapping_add(1);
        self.ack_playback = None;
        self.speech_levels = None;
        if let Some(task) = self.turn_task.take() {
            task.abort();
        }
        self.chime = None;
        self.speech_queue.clear();
        self.chunks_pending = false;
        self.turn_started_at = None;
    }

    fn start_listening(&mut self, start_timeout_ms: u32, chime: bool, follow_up: bool) {
        self.drop_turn();
        self.follow_up = follow_up;
        if chime {
            self.chime = Playback::start(&self.chime_path).ok();
        }
        self.wake.reset();
        let mut segmenter = Segmenter::new(SegmenterConfig::command(start_timeout_ms));
        if chime {
            segmenter.seed(self.history.drain(..));
        }
        self.history.clear();
        self.listen_peak = 0.0;
        self.phase = Phase::Listening(segmenter);
        self.publish("listening");
    }

    fn go_idle(&mut self) {
        self.drop_turn();
        self.follow_up = false;
        self.wake.reset();
        self.phase = Phase::Idle;
        self.publish("idle");
        self.deliver_alert();
    }

    fn start_turn(&mut self, samples: Vec<i16>) {
        self.cue = Playback::start(&self.heard_path).ok();
        self.phase = Phase::Thinking;
        self.publish("thinking");
        self.turn_epoch += 1;
        self.turn_started_at = Some(Instant::now());
        let epoch = self.turn_epoch;
        let core = self.core.clone();
        let outcomes = self.outcomes_tx.clone();
        self.turn_task = Some(tokio::spawn(async move {
            run_voice_turn(&core, encode_wav(&samples), &outcomes, epoch).await;
        }));
    }

    fn deliver_alert(&mut self) {
        if !matches!(self.phase, Phase::Idle) || self.mic.is_none() {
            return;
        }
        let Some(alert) = self.pending_alerts.pop_front() else {
            return;
        };
        if !user_is_present() {
            tracing::info!("aviso não falado: sessão ociosa ou bloqueada");
            self.pending_alerts.clear();
            return;
        }
        if self.in_call {
            tracing::info!("aviso não falado: microfone em uso por outro app (chamada)");
            self.pending_alerts.clear();
            return;
        }
        self.phase = Phase::Thinking;
        let core = self.core.clone();
        let outcomes = self.outcomes_tx.clone();
        let epoch = self.turn_epoch;
        self.turn_task = Some(tokio::spawn(async move {
            let outcome = match core.speak(&alert).await {
                Ok(audio) => Outcome::Speak(audio, epoch),
                Err(error) => {
                    tracing::warn!(error = %error, "não consegui sintetizar o aviso");
                    Outcome::Nothing(epoch)
                }
            };
            let _ = outcomes.send(outcome).await;
        }));
    }

    fn on_outcome(&mut self, outcome: Outcome) {
        if outcome.epoch() != self.turn_epoch {
            return;
        }
        match outcome {
            Outcome::Chunk(audio, epoch) => {
                if epoch == self.turn_epoch && matches!(self.phase, Phase::Speaking(_)) {
                    self.speech_queue.push_back(audio);
                }
                return;
            }
            Outcome::ChunksDone(epoch) => {
                if epoch == self.turn_epoch {
                    self.chunks_pending = false;
                }
                return;
            }
            _ => {}
        }
        if !matches!(self.phase, Phase::Thinking) {
            return;
        }
        let outcome = match outcome {
            Outcome::SpeakStream(audio, epoch) if epoch == self.turn_epoch => {
                self.chunks_pending = true;
                Outcome::Speak(audio, epoch)
            }
            Outcome::SpeakStream(..) => return,
            other => other,
        };
        if matches!(outcome, Outcome::Ack(_)) {
            let path = {
                let acks = self.acks.lock().expect("ack list mutex poisoned");
                let pick = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|elapsed| elapsed.subsec_nanos() as usize)
                    .unwrap_or_default();
                (!acks.is_empty()).then(|| acks[pick % acks.len()].clone())
            };
            if let Some(path) = path {
                self.ack_playback = Playback::start(&path).ok();
            }
            return;
        }
        self.ack_playback = None;
        let Outcome::Speak(audio, _) = outcome else {
            self.go_idle();
            return;
        };
        let name = format!("ear-reply.{}", audio.extension);
        match write_temp(&self.config.data_dir, &name, &audio.bytes)
            .and_then(|path| Playback::start(&path))
        {
            Ok(playback) => {
                if let Some(started) = self.turn_started_at.take() {
                    tracing::info!(
                        voice_turn = self.turn_epoch,
                        first_audio_ms = started.elapsed().as_millis() as u64,
                        "primeiro áudio da resposta iniciado"
                    );
                }
                self.begin_speech_levels(&audio.bytes);
                self.wake.reset();
                self.phase = Phase::Speaking(playback);
                self.publish("speaking");
            }
            Err(error) => {
                tracing::warn!(error = %error, "não consegui tocar a resposta");
                self.go_idle();
            }
        }
    }

    fn on_command(&mut self, command: &str) -> Result<(), String> {
        match command {
            "mute" if self.mic.is_some() => self.toggle_mute(),
            "unmute" if self.mic.is_none() => self.toggle_mute(),
            "listen" => {
                self.push_to_talk();
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn current_state(&self) -> &'static str {
        if self.mic.is_none() {
            return "muted";
        }
        match self.phase {
            Phase::Idle => "idle",
            Phase::Listening(_) => "listening",
            Phase::Thinking => "thinking",
            Phase::Speaking(_) => "speaking",
        }
    }

    fn refresh_call_state(&mut self) {
        if !self.config.pause_in_calls {
            return;
        }
        if self
            .call_checked
            .is_some_and(|checked| checked.elapsed() < CALL_CHECK_EVERY)
        {
            return;
        }
        self.call_checked = Some(std::time::Instant::now());
        let in_call = in_call();
        if in_call != self.in_call {
            tracing::info!(in_call, "estado de chamada mudou");
            self.in_call = in_call;
        }
    }

    fn on_tick(&mut self) -> Result<(), String> {
        // Heartbeat: the app shows "ouvido offline" when this stops.
        if self.last_heartbeat.elapsed() >= HEARTBEAT_EVERY {
            self.last_heartbeat = std::time::Instant::now();
            self.publish(self.current_state());
        }
        if self.mic.as_mut().is_some_and(|mic| !mic.alive()) {
            tracing::warn!("captura encerrou; tentando reiniciar áudio...");
            self.mic = None;
            self.mic = Some(Mic::start_filtered(
                self.frames_tx.clone(),
                self.config.echo_cancel,
            )?);
            tracing::info!("captura de áudio reiniciada com sucesso");
        }
        self.refresh_call_state();
        let mut next_clip_bytes: Option<Vec<u8>> = None;
        if let Phase::Speaking(playback) = &mut self.phase {
            if playback.finished() {
                if let Some(audio) = self.speech_queue.pop_front() {
                    let name = format!("ear-reply.{}", audio.extension);
                    match write_temp(&self.config.data_dir, &name, &audio.bytes)
                        .and_then(|path| Playback::start(&path))
                    {
                        Ok(next) => {
                            *playback = next;
                            next_clip_bytes = Some(audio.bytes);
                        }
                        Err(error) => {
                            tracing::warn!(error = %error, "não consegui tocar o próximo trecho");
                            self.speech_queue.clear();
                            self.chunks_pending = false;
                        }
                    }
                } else if !self.chunks_pending {
                    if self.config.follow_up_seconds > 0 {
                        self.start_listening(
                            (self.config.follow_up_seconds * 1_000) as u32,
                            false,
                            true,
                        );
                    } else {
                        self.go_idle();
                    }
                }
            }
        }
        if let Some(bytes) = next_clip_bytes {
            self.begin_speech_levels(&bytes);
        }
        Ok(())
    }

    /// Keyboard shortcut path (SIGUSR2): same as hearing "Lumard", for when
    /// music is loud or saying the wake word isn't practical.
    fn push_to_talk(&mut self) {
        if self.mic.is_none() {
            return;
        }
        match &mut self.phase {
            Phase::Idle => {}
            Phase::Speaking(playback) => playback.stop(),
            Phase::Thinking => {}
            Phase::Listening(_) => return,
        }
        if self.turn_task.is_some() {
            let core = self.core.clone();
            tokio::spawn(async move { core.cancel_turn().await });
        }
        tracing::info!("escuta iniciada pelo atalho de teclado");
        self.history.clear();
        self.start_listening(COMMAND_START_TIMEOUT_MS, true, false);
    }

    fn toggle_mute(&mut self) -> Result<(), String> {
        if self.mic.take().is_some() {
            self.drop_turn();
            self.phase = Phase::Idle;
            self.publish("muted");
            tracing::info!("microfone desligado");
        } else {
            self.mic = Some(Mic::start_filtered(
                self.frames_tx.clone(),
                self.config.echo_cancel,
            )?);
            self.go_idle();
            tracing::info!("microfone religado");
        }
        Ok(())
    }
}

fn is_stop_request(text: &str) -> bool {
    let normalized = text.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
    matches!(
        normalized.as_str(),
        "pare"
            | "para"
            | "pare de falar"
            | "para de falar"
            | "silêncio"
            | "silencio"
            | "stop"
            | "stop talking"
            | "be quiet"
            | "quiet"
            | "silence"
    )
}

/// One voice turn, spoken as it is written: each sentence the Core streams
/// is synthesized and queued while the model is still going, so the first
/// words come out after one sentence's worth of work instead of the whole
/// reply's. Falls back to the plain request when the Core has no streaming.
async fn run_voice_turn(
    core: &CoreClient,
    wav: Vec<u8>,
    outcomes: &mpsc::Sender<Outcome>,
    epoch: u64,
) {
    let started = Instant::now();
    let text = match core.transcribe(wav).await {
        Ok(text) => text,
        Err(error) => {
            let notice = trf!(
                "Não consegui transcrever: {error}",
                "I could not transcribe: {error}"
            );
            speak_tail(core, outcomes, &notice, epoch, true).await;
            return;
        }
    };
    tracing::info!(
        voice_turn = epoch,
        transcribe_ms = started.elapsed().as_millis() as u64,
        "transcrição concluída"
    );
    let Some(text) = clean_request(&text) else {
        tracing::info!("transcrição vazia, ruído ou só a wake word; ignorando");
        let _ = outcomes.send(Outcome::Nothing(epoch)).await;
        return;
    };
    if is_stop_request(&text) {
        core.cancel_turn().await;
        let _ = outcomes.send(Outcome::Nothing(epoch)).await;
        return;
    }
    tracing::info!(chars = text.chars().count(), "pedido transcrito");
    core.publish_state(
        "thinking",
        Some(&trf!("Você: {text}", "You: {text}")),
        false,
    )
    .await;

    let (sentences_tx, sentences_rx) = mpsc::unbounded_channel::<String>();
    let spoke = Arc::new(AtomicBool::new(false));
    let speaker = speak_sentences(core, outcomes, sentences_rx, epoch, spoke.clone(), started);
    let turn = async {
        let stream = core.turn_stream(&text, sentences_tx);
        tokio::pin!(stream);
        tokio::select! {
            result = &mut stream => result,
            _ = tokio::time::sleep(ACK_AFTER) => {
                if !spoke.load(Ordering::Relaxed) {
                    let _ = outcomes.send(Outcome::Ack(epoch)).await;
                }
                stream.await
            }
        }
    };
    let (turn_result, spoke_first) = tokio::join!(turn, speaker);
    tracing::info!(
        voice_turn = epoch,
        turn_total_ms = started.elapsed().as_millis() as u64,
        streamed_audio = spoke_first,
        "geração de resposta concluída"
    );

    match turn_result {
        Ok(done) => {
            let tail = if done.streamed {
                confirmation_notice(done.result.confirmations.len())
            } else {
                Some(spoken_reply(&done.result))
            };
            core.publish_state("thinking", Some(&done.result.reply), false)
                .await;
            match tail {
                Some(tail) => speak_tail(core, outcomes, &tail, epoch, !spoke_first).await,
                None => finish_speech(outcomes, epoch, spoke_first).await,
            }
        }
        Err(_) if spoke_first => {
            tracing::warn!("o fluxo da resposta caiu no meio; encerrando a fala");
            finish_speech(outcomes, epoch, true).await;
        }
        Err(error) => {
            tracing::debug!(error = %error, "streaming indisponível; usando o pedido simples");
            let reply = match core.turn(&text).await {
                Ok(result) => spoken_reply(&result),
                Err(error) => trf!(
                    "Não consegui falar com o núcleo: {error}",
                    "I could not reach the core: {error}"
                ),
            };
            core.publish_state("thinking", Some(&reply), false).await;
            speak_tail(core, outcomes, &reply, epoch, true).await;
        }
    }
}

/// Synthesizes the sentences in the order they arrive. Returns whether any
/// audio went out, which decides whether the next clip opens the reply
/// (`SpeakStream`) or continues it (`Chunk`).
async fn speak_sentences(
    core: &CoreClient,
    outcomes: &mpsc::Sender<Outcome>,
    mut sentences: mpsc::UnboundedReceiver<String>,
    epoch: u64,
    spoke: Arc<AtomicBool>,
    started: Instant,
) -> bool {
    while let Some(sentence) = sentences.recv().await {
        let synthesis_started = Instant::now();
        match core.speak(&sentence).await {
            Ok(audio) => {
                let first = !spoke.swap(true, Ordering::Relaxed);
                if first {
                    tracing::info!(
                        voice_turn = epoch,
                        first_audio_ready_ms = started.elapsed().as_millis() as u64,
                        first_tts_ms = synthesis_started.elapsed().as_millis() as u64,
                        "primeiro áudio sintetizado"
                    );
                }
                let outcome = if first {
                    Outcome::SpeakStream(audio, epoch)
                } else {
                    Outcome::Chunk(audio, epoch)
                };
                let _ = outcomes.send(outcome).await;
            }
            Err(error) => {
                tracing::warn!(error = %error, "não consegui sintetizar uma frase");
            }
        }
    }
    spoke.load(Ordering::Relaxed)
}

async fn finish_speech(outcomes: &mpsc::Sender<Outcome>, epoch: u64, spoke: bool) {
    let outcome = if spoke {
        Outcome::ChunksDone(epoch)
    } else {
        Outcome::Nothing(epoch)
    };
    let _ = outcomes.send(outcome).await;
}

/// Speaks `text` in chunks (short first one for a quick start). `first`
/// says whether nothing of this reply has been played yet.
async fn speak_tail(
    core: &CoreClient,
    outcomes: &mpsc::Sender<Outcome>,
    text: &str,
    epoch: u64,
    first: bool,
) {
    let mut opened = !first;
    for chunk in split_for_speech(text) {
        match core.speak(&chunk).await {
            Ok(audio) => {
                let outcome = if opened {
                    Outcome::Chunk(audio, epoch)
                } else {
                    Outcome::SpeakStream(audio, epoch)
                };
                opened = true;
                let _ = outcomes.send(outcome).await;
            }
            Err(error) => {
                tracing::warn!(error = %error, "não consegui sintetizar a fala");
                break;
            }
        }
    }
    finish_speech(outcomes, epoch, opened).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{encode_wav, FRAME_SAMPLES};
    use crate::wake::build_reference;
    use std::collections::HashMap;

    fn test_word() -> Vec<i16> {
        (0..12_000)
            .map(|index| {
                let t = index as f32 / 16_000.0;
                let frequency = 300.0 + 900.0 * t + 200.0 * (t * 9.0).sin();
                ((2.0 * std::f32::consts::PI * frequency * t).sin() * 12_000.0) as i16
            })
            .collect()
    }

    fn sample_detector() -> WakeDetector {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("wake.rpw");
        let samples = HashMap::from([
            ("a.wav".to_string(), encode_wav(&test_word())),
            ("b.wav".to_string(), encode_wav(&test_word())),
            ("c.wav".to_string(), encode_wav(&test_word())),
        ]);
        build_reference(samples, &path).expect("build reference");
        WakeDetector::load(&path, 0.5, 5).expect("load reference")
    }

    fn silent_ear() -> Ear {
        Ear {
            mic: None,
            config: EarConfig::from_values(&HashMap::new()),
            core: CoreClient::new("http://127.0.0.1:1".to_string(), "test".to_string()),
            vad: earshot::Detector::default(),
            wake: sample_detector(),
            phase: Phase::Idle,
            follow_up: false,
            chime_path: PathBuf::new(),
            chime: None,
            heard_path: PathBuf::new(),
            closed_path: PathBuf::new(),
            cue: None,
            frames_tx: mpsc::channel(1).0,
            outcomes_tx: mpsc::channel(1).0,
            pending_alerts: VecDeque::new(),
            history: VecDeque::with_capacity(PREROLL_FRAMES),
            recent_voice: VecDeque::with_capacity(VOICE_WINDOW_FRAMES),
            listen_peak: 0.0,
            idle_frames: 0,
            level_frames: 0,
            level_peak: 0.0,
            acks: Arc::new(Mutex::new(Vec::new())),
            ack_playback: None,
            last_heartbeat: std::time::Instant::now(),
            turn_task: None,
            turn_epoch: 0,
            turn_started_at: None,
            speech_queue: VecDeque::new(),
            chunks_pending: false,
            speech_levels: None,
            barge_in: BargeIn::default(),
            in_call: false,
            call_checked: None,
        }
    }

    #[test]
    fn cancelled_results_cannot_restart_audio_or_end_the_next_turn() {
        let mut ear = silent_ear();
        let old = ear.turn_epoch;
        ear.chunks_pending = true;
        ear.speech_queue.push_back(SpokenAudio {
            bytes: vec![],
            extension: "wav",
        });
        ear.drop_turn();
        ear.phase = Phase::Thinking;
        for outcome in [
            Outcome::Nothing(old),
            Outcome::Ack(old),
            Outcome::ChunksDone(old),
            Outcome::Speak(
                SpokenAudio {
                    bytes: vec![],
                    extension: "wav",
                },
                old,
            ),
            Outcome::SpeakStream(
                SpokenAudio {
                    bytes: vec![],
                    extension: "wav",
                },
                old,
            ),
            Outcome::Chunk(
                SpokenAudio {
                    bytes: vec![],
                    extension: "wav",
                },
                old,
            ),
        ] {
            ear.on_outcome(outcome);
            assert!(matches!(ear.phase, Phase::Thinking));
            assert!(ear.speech_queue.is_empty());
            assert!(!ear.chunks_pending);
        }
    }

    #[test]
    fn barge_in_requires_sustained_voice_and_resumes_without_a_wake_word() {
        let mut barge = BargeIn::default();
        let now = Instant::now();
        for _ in 0..9 {
            assert_eq!(barge.observe(true, now), None);
        }
        assert_eq!(barge.observe(false, now), None);
        for _ in 0..9 {
            assert_eq!(barge.observe(true, now), None);
        }
        assert_eq!(barge.observe(true, now), Some(true));
        assert_eq!(barge.observe(false, now + Duration::from_secs(1)), None);
        assert_eq!(
            barge.observe(false, now + Duration::from_secs(2)),
            Some(false)
        );
        for _ in 0..20 {
            assert_eq!(barge.observe(true, now + Duration::from_secs(3)), None);
        }
    }

    #[test]
    fn stop_commands_are_exact_and_do_not_swallow_other_requests() {
        for text in ["Pare!", "para de falar", "silêncio."] {
            assert!(is_stop_request(text));
        }
        for text in ["para a música", "pare o container", "como parar de falar?"] {
            assert!(!is_stop_request(text));
        }
    }

    #[tokio::test]
    async fn the_wake_word_is_ignored_while_another_app_holds_the_mic() {
        let mut stream = vec![0i16; 16_000];
        stream.extend(test_word());
        stream.extend(vec![0i16; 16_000]);

        let mut free = silent_ear();
        for frame in stream.as_chunks::<FRAME_SAMPLES>().0 {
            free.on_frame(frame);
        }
        assert!(
            !matches!(free.phase, Phase::Idle),
            "control: the word wakes the ear when no call is running"
        );

        let mut in_call = silent_ear();
        in_call.in_call = true;
        for frame in stream.as_chunks::<FRAME_SAMPLES>().0 {
            in_call.on_frame(frame);
        }
        assert!(matches!(in_call.phase, Phase::Idle));
    }

    #[test]
    fn check_wake_word_respects_voice_peak_threshold() {
        let mut detector = sample_detector();
        let mut stream = vec![0i16; 16_000];
        stream.extend(test_word());
        stream.extend(vec![0i16; 16_000]);
        let frames: Vec<&[i16]> = stream
            .as_chunks::<FRAME_SAMPLES>()
            .0
            .iter()
            .map(|frame| frame.as_slice())
            .collect();

        // 1. Without voice gate (wake_voice_peak = 0.0), detector triggers when word is fed
        let mut recent_voice = VecDeque::from(vec![0.1f32; 62]);
        let mut detected = false;
        for frame in &frames {
            if check_wake_word(&mut detector, &recent_voice, 0.0, frame).is_some() {
                detected = true;
                break;
            }
        }
        assert!(detected, "expected detection with wake_voice_peak=0.0");

        // 2. With voice gate (wake_voice_peak = 0.5), but low voice peak (0.1), detection is ignored
        detector.reset();
        detected = false;
        for frame in &frames {
            if check_wake_word(&mut detector, &recent_voice, 0.5, frame).is_some() {
                detected = true;
                break;
            }
        }
        assert!(
            !detected,
            "expected rejection when voice peak < wake_voice_peak"
        );

        // 3. With voice gate (wake_voice_peak = 0.5) and high voice peak (0.8), detection passes
        detector.reset();
        recent_voice = VecDeque::from(vec![0.8f32; 62]);
        detected = false;
        for frame in &frames {
            if check_wake_word(&mut detector, &recent_voice, 0.5, frame).is_some() {
                detected = true;
                break;
            }
        }
        assert!(
            detected,
            "expected detection when voice peak >= wake_voice_peak"
        );
    }

    async fn fake_core(stream_status: &'static str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                tokio::spawn(async move {
                    let mut buffer = vec![0u8; 65_536];
                    let read = socket.read(&mut buffer).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&buffer[..read]).to_string();
                    let path = request.split_whitespace().nth(1).unwrap_or("").to_string();
                    let (status, content_type, body): (&str, &str, Vec<u8>) = match path.as_str() {
                        "/v1/voice/transcribe" => ("200 OK", "application/json", r#"{"text":"me explica o que é o Lumard"}"#.as_bytes().to_vec()),
                        "/v1/voice/speak" => {
                            let mut wav = vec![0u8; 64];
                            wav[0..4].copy_from_slice(b"RIFF");
                            wav[8..12].copy_from_slice(b"WAVE");
                            ("200 OK", "audio/wav", wav)
                        }
                        "/v1/voice/turn/stream" if stream_status == "200 OK" => (
                            "200 OK",
                            "application/x-ndjson",
                            concat!(
                                "{\"type\":\"sentence\",\"text\":\"Claro, Ana.\"}\n",
                                "{\"type\":\"sentence\",\"text\":\"É o seu assistente local.\"}\n",
                                "{\"type\":\"done\",\"reply\":\"Claro, Ana. É o seu assistente local.\",\"confirmations\":[],\"completed\":true,\"streamed\":true}\n"
                            )
                            .as_bytes()
                            .to_vec(),
                        ),
                        "/v1/voice/turn/stream" => ("404 Not Found", "application/json", br#"{"message":"sem rota"}"#.to_vec()),
                        "/v1/voice/turn" => ("200 OK", "application/json", br#"{"reply":"Resposta simples.","confirmations":[]}"#.to_vec()),
                        _ => ("200 OK", "application/json", b"{}".to_vec()),
                    };
                    let head = format!(
                        "HTTP/1.1 {status}\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = socket.write_all(head.as_bytes()).await;
                    let _ = socket.write_all(&body).await;
                });
            }
        });
        format!("http://{address}")
    }

    async fn drain(outcomes: &mut mpsc::Receiver<Outcome>) -> Vec<&'static str> {
        let mut kinds = Vec::new();
        while let Ok(Some(outcome)) =
            tokio::time::timeout(Duration::from_millis(500), outcomes.recv()).await
        {
            kinds.push(match outcome {
                Outcome::SpeakStream(..) => "speak_stream",
                Outcome::Chunk(..) => "chunk",
                Outcome::ChunksDone(_) => "chunks_done",
                Outcome::Ack(_) => "ack",
                Outcome::Nothing(_) => "nothing",
                Outcome::Speak(..) => "speak",
            });
        }
        kinds
    }

    #[tokio::test]
    async fn speaks_each_streamed_sentence_and_not_the_reply_again() {
        let core = CoreClient::new(fake_core("200 OK").await, "t".to_string());
        let (tx, mut rx) = mpsc::channel::<Outcome>(16);
        run_voice_turn(&core, encode_wav(&[0i16; 1600]), &tx, 1).await;
        drop(tx);
        assert_eq!(
            drain(&mut rx).await,
            vec!["speak_stream", "chunk", "chunks_done"]
        );
    }

    #[tokio::test]
    async fn falls_back_to_the_plain_turn_when_the_core_has_no_streaming() {
        let core = CoreClient::new(fake_core("404 Not Found").await, "t".to_string());
        let (tx, mut rx) = mpsc::channel::<Outcome>(16);
        run_voice_turn(&core, encode_wav(&[0i16; 1600]), &tx, 1).await;
        drop(tx);
        assert_eq!(drain(&mut rx).await, vec!["speak_stream", "chunks_done"]);
    }

    #[test]
    fn scales_frame_loudness_into_zero_to_one() {
        assert_eq!(frame_level(&[]), 0.0);
        assert_eq!(frame_level(&[0i16; 256]), 0.0);
        let speech = vec![4_000i16; 256];
        let level = frame_level(&speech);
        assert!(level > 0.3 && level < 1.0, "level was {level}");
        assert_eq!(frame_level(&vec![i16::MAX; 256]), 1.0);
    }
}
