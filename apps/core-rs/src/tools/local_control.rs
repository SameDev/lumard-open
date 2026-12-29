use lumard_language::{tr, trf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::process::Command;

use crate::spotify::SpotifyClient;
use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};

use super::local::local_gate;

pub struct DesktopOpenAppTool {
    pub enabled: Arc<dyn Fn() -> bool + Send + Sync>,
}

pub struct MediaControlTool {
    pub enabled: Arc<dyn Fn() -> bool + Send + Sync>,
}

pub struct MediaPlayPlaylistTool {
    pub spotify: SpotifyClient,
    pub enabled: Arc<dyn Fn() -> bool + Send + Sync>,
}

pub struct MediaPlayTrackTool {
    pub spotify: SpotifyClient,
    pub enabled: Arc<dyn Fn() -> bool + Send + Sync>,
}

const SPOTIFY_MPRIS: &str = "org.mpris.MediaPlayer2.spotify";
const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";
const MPRIS_PLAYER: &str = "org.mpris.MediaPlayer2.Player";

async fn quiet_output(program: &str, args: &[&str]) -> Option<std::process::Output> {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .await
        .ok()
}

/// Starts a GUI app in its own transient systemd user unit, so it neither
/// dies with nor counts against the Core's service when the Core restarts,
/// and so a crash on startup can be read back from the journal. Falls back
/// to a plain detached spawn where systemd-run isn't available.
pub(crate) async fn launch_detached(name: &str, argv: &[String]) -> Result<Option<String>, String> {
    let unit = format!(
        "lumard-app-{name}-{}",
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    );
    let launched = Command::new("systemd-run")
        .args([
            "--user",
            "--collect",
            "--quiet",
            &format!("--unit={unit}"),
            "--",
        ])
        .args(argv)
        .stdin(Stdio::null())
        .output()
        .await;
    match launched {
        Ok(output) if output.status.success() => Ok(Some(unit)),
        _ => Command::new(&argv[0])
            .args(&argv[1..])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| None)
            .map_err(|error| {
                trf!(
                    "não consegui iniciar {name}: {error}",
                    "could not start {name}: {error}"
                )
            }),
    }
}

/// `Some(reason)` once the app's unit is no longer running — i.e. it
/// crashed or exited right after launch — with the last journal line.
async fn launch_failure(unit: &str) -> Option<String> {
    let state = quiet_output("systemctl", &["--user", "is-active", unit]).await?;
    let state = String::from_utf8_lossy(&state.stdout).trim().to_string();
    if state == "active" || state == "activating" {
        return None;
    }
    let journal = quiet_output(
        "journalctl",
        &["--user", "-u", unit, "-n", "3", "-o", "cat", "--no-pager"],
    )
    .await
    .map(|output| String::from_utf8_lossy(&output.stdout).to_string())
    .unwrap_or_default();
    Some(
        last_meaningful_line(&journal)
            .unwrap_or(tr("saiu logo após abrir", "exited right after opening"))
            .to_string(),
    )
}

fn last_meaningful_line(text: &str) -> Option<&str> {
    let line = text.lines().map(str::trim).rfind(|line| {
        !line.is_empty() && !line.starts_with("Started ") && !line.contains(".service: ")
    })?;
    let end = line
        .char_indices()
        .nth(300)
        .map_or(line.len(), |(index, _)| index);
    Some(&line[..end])
}

async fn spotify_on_bus() -> bool {
    quiet_output("busctl", &["--user", "status", SPOTIFY_MPRIS])
        .await
        .is_some_and(|output| output.status.success())
}

async fn ensure_spotify_running() -> Result<(), String> {
    if spotify_on_bus().await {
        return Ok(());
    }
    let spec = app_command("spotify").ok_or(tr(
        "Spotify fora da lista permitida.",
        "Spotify is not in the allowed list.",
    ))?;
    let argv = resolve_app(&spec).await.ok_or(tr(
        "O Spotify não está instalado (nem binário nem Flatpak).",
        "Spotify is not installed (neither binary nor Flatpak).",
    ))?;
    let unit = launch_detached("spotify", &argv).await?;
    for _ in 0..48 {
        tokio::time::sleep(Duration::from_millis(250)).await;
        if spotify_on_bus().await {
            tokio::time::sleep(Duration::from_millis(1_500)).await;
            return Ok(());
        }
        if let Some(unit) = &unit {
            if let Some(reason) = launch_failure(unit).await {
                return Err(trf!(
                    "O Spotify fechou ao abrir: {reason}",
                    "Spotify closed while opening: {reason}"
                ));
            }
        }
    }
    Err(tr(
        "O Spotify abriu, mas não ficou pronto em 12 segundos.",
        "Spotify opened, but was not ready in 12 seconds.",
    )
    .to_string())
}

fn is_playing(property_output: &str) -> bool {
    property_output.trim() == "s \"Playing\""
}

async fn spotify_playing() -> bool {
    quiet_output(
        "busctl",
        &[
            "--user",
            "get-property",
            SPOTIFY_MPRIS,
            MPRIS_PATH,
            MPRIS_PLAYER,
            "PlaybackStatus",
        ],
    )
    .await
    .is_some_and(|output| is_playing(&String::from_utf8_lossy(&output.stdout)))
}

pub(crate) async fn mpris_call(method: &str, args: &[&str]) -> bool {
    let mut full = vec![
        "--user",
        "call",
        SPOTIFY_MPRIS,
        MPRIS_PATH,
        MPRIS_PLAYER,
        method,
    ];
    full.extend_from_slice(args);
    quiet_output("busctl", &full)
        .await
        .is_some_and(|output| output.status.success())
}

const DUCK_FACTOR: f64 = 0.25;

#[derive(Clone, Copy)]
pub(crate) enum DuckSource {
    App,
    Ear,
}

#[derive(Default)]
struct DuckState {
    sources: u8,
    ducked: Option<(u64, f64)>,
}

static DUCK: Mutex<DuckState> = Mutex::new(DuckState {
    sources: 0,
    ducked: None,
});

fn parse_wpctl_volume(output: &str) -> Option<f64> {
    output
        .trim()
        .strip_prefix("Volume:")?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// Spotify ignores the MPRIS `Volume` property for its audio, so the duck
/// goes through the PipeWire stream node it owns.
fn spotify_stream_node(pw_dump: &str) -> Option<u64> {
    let objects: Vec<Value> = serde_json::from_str(pw_dump).ok()?;
    let props = |object: &Value| object.get("info")?.get("props").cloned();
    let spotify_client = objects.iter().find_map(|object| {
        let props = props(object)?;
        (props.get("application.process.binary")?.as_str()? == "spotify")
            .then(|| object.get("id")?.as_u64())
            .flatten()
    })?;
    objects.iter().find_map(|object| {
        let props = props(object)?;
        (props.get("media.class")?.as_str()? == "Stream/Output/Audio"
            && props.get("client.id")?.as_u64()? == spotify_client)
            .then(|| object.get("id")?.as_u64())
            .flatten()
    })
}

async fn spotify_node() -> Option<u64> {
    let output = quiet_output("pw-dump", &[]).await?;
    spotify_stream_node(&String::from_utf8_lossy(&output.stdout))
}

async fn set_node_volume(node: u64, volume: f64) -> bool {
    quiet_output(
        "wpctl",
        &["set-volume", &node.to_string(), &volume.to_string()],
    )
    .await
    .is_some_and(|output| output.status.success())
}

/// Lowers Spotify while Lumard listens or speaks and restores the volume it
/// had before, once neither the app nor the ear still needs it quiet.
pub(crate) async fn duck_spotify(source: DuckSource, active: bool) {
    let bit = 1u8 << source as u8;
    let (restore, already_ducked) = {
        let mut state = DUCK.lock().expect("duck mutex poisoned");
        if active {
            state.sources |= bit;
        } else {
            state.sources &= !bit;
        }
        let restore = if state.sources == 0 {
            state.ducked.take()
        } else {
            None
        };
        (restore, state.ducked.is_some())
    };
    if let Some((node, original)) = restore {
        set_node_volume(node, original).await;
        return;
    }
    if !active || already_ducked || !spotify_playing().await {
        return;
    }
    let Some(node) = spotify_node().await else {
        return;
    };
    let Some(output) = quiet_output("wpctl", &["get-volume", &node.to_string()]).await else {
        return;
    };
    let Some(original) = parse_wpctl_volume(&String::from_utf8_lossy(&output.stdout)) else {
        return;
    };
    if !set_node_volume(node, original * DUCK_FACTOR).await {
        return;
    }
    let still_wanted = {
        let mut state = DUCK.lock().expect("duck mutex poisoned");
        let wanted = state.sources != 0;
        if wanted {
            state.ducked = Some((node, original));
        }
        wanted
    };
    if !still_wanted {
        set_node_volume(node, original).await;
    }
}

/// Plays through MPRIS instead of `spotify <uri>`, which only opens the
/// app, and only reports success once Spotify itself says it is playing.
async fn play_on_spotify(uri: &str) -> Result<(), String> {
    ensure_spotify_running().await?;
    if !mpris_call("OpenUri", &["s", uri]).await {
        return Err(tr(
            "O Spotify não aceitou o pedido de reprodução (MPRIS OpenUri).",
            "Spotify did not accept the playback request (MPRIS OpenUri).",
        )
        .to_string());
    }
    for attempt in 0..12 {
        tokio::time::sleep(Duration::from_millis(250)).await;
        if spotify_playing().await {
            return Ok(());
        }
        if attempt == 6 {
            mpris_call("Play", &[]).await;
        }
    }
    Err(tr("Pedi a faixa, mas o Spotify não começou a tocar. Ele pode estar sem dispositivo ativo ou deslogado.", "I asked for the track, but Spotify did not start playing. It may have no active device or be logged out.").to_string())
}

struct AppSpec {
    binary: &'static str,
    flatpak: &'static str,
}

fn track_from_metadata(json_output: &str) -> Option<(String, String)> {
    let value: Value = serde_json::from_str(json_output).ok()?;
    let data = value.get("data")?;
    let title = data.get("xesam:title")?.get("data")?.as_str()?.to_string();
    let artist = data
        .get("xesam:artist")
        .and_then(|artist| artist.get("data"))
        .and_then(Value::as_array)
        .map(|names| {
            names
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    (!title.is_empty()).then_some((title, artist))
}

async fn spotify_track() -> Option<(String, String)> {
    let output = quiet_output(
        "busctl",
        &[
            "--user",
            "--json=short",
            "get-property",
            SPOTIFY_MPRIS,
            MPRIS_PATH,
            MPRIS_PLAYER,
            "Metadata",
        ],
    )
    .await?;
    track_from_metadata(&String::from_utf8_lossy(&output.stdout))
}

/// What Spotify is playing right now, for the "Hoje" panel; `None` when it
/// isn't open.
pub(crate) async fn spotify_now_playing() -> Option<Value> {
    if !spotify_on_bus().await {
        return None;
    }
    let (title, artist) = spotify_track().await?;
    Some(json!({ "title": title, "artist": artist, "playing": spotify_playing().await }))
}

fn app_command(app: &str) -> Option<AppSpec> {
    let (binary, flatpak) = match app.trim().to_ascii_lowercase().as_str() {
        "spotify" => ("spotify", "com.spotify.Client"),
        "obsidian" => ("obsidian", "md.obsidian.Obsidian"),
        "discord" => ("discord", "com.discordapp.Discord"),
        "firefox" => ("firefox", "org.mozilla.firefox"),
        "chrome" => ("google-chrome", "com.google.Chrome"),
        "code" | "vscode" => ("code", "com.visualstudio.code"),
        _ => return None,
    };
    Some(AppSpec { binary, flatpak })
}

fn on_path(binary: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|directory| directory.join(binary).is_file())
    })
}

/// The native binary when installed, else the Flatpak (Obsidian, Chrome…
/// are often only installed that way); `None` when neither exists.
async fn resolve_app(spec: &AppSpec) -> Option<Vec<String>> {
    if on_path(spec.binary) {
        return Some(vec![spec.binary.to_string()]);
    }
    let installed = quiet_output("flatpak", &["info", spec.flatpak])
        .await
        .is_some_and(|output| output.status.success());
    installed.then(|| {
        vec![
            "flatpak".to_string(),
            "run".to_string(),
            spec.flatpak.to_string(),
        ]
    })
}

#[async_trait]
impl LumardTool for DesktopOpenAppTool {
    fn name(&self) -> &'static str {
        "desktop.open_app"
    }

    fn description(&self) -> &'static str {
        tr(
            "Abre um aplicativo permitido no computador quando o usuário pedir diretamente.",
            "Opens an allowed app on the computer when the user asks directly.",
        )
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }

    fn requires_local_control(&self) -> bool {
        true
    }

    fn timeout_ms(&self) -> u64 {
        10_000
    }

    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "app": { "type": "string", "enum": ["spotify", "obsidian", "discord", "firefox", "chrome", "code"] } }, "required": ["app"], "additionalProperties": false })
    }

    async fn execute(&self, ctx: &ToolContext, input: Value) -> ToolOutcome {
        if let Some(outcome) = local_gate(ctx, &*self.enabled) {
            return outcome;
        }
        let app = input.get("app").and_then(Value::as_str).unwrap_or("");
        let Some(spec) = app_command(app) else {
            return ToolOutcome::err(
                "APP_NOT_ALLOWED",
                tr(
                    "Esse aplicativo não está na lista permitida.",
                    "That app is not in the allowed list.",
                ),
                tr("Aplicativo não permitido", "App not allowed"),
            );
        };
        let Some(argv) = resolve_app(&spec).await else {
            return ToolOutcome::err(
                "APP_NOT_INSTALLED",
                trf!(
                    "{app} não está instalado neste computador (nem binário nem Flatpak).",
                    "{app} is not installed on this computer (neither binary nor Flatpak)."
                ),
                tr("Aplicativo não instalado", "App not installed"),
            );
        };
        let unit = match launch_detached(spec.binary, &argv).await {
            Ok(unit) => unit,
            Err(_) => {
                return ToolOutcome::err(
                    "APP_LAUNCH_FAILED",
                    tr(
                        "Não foi possível abrir esse aplicativo neste computador.",
                        "Could not open that app on this computer.",
                    ),
                    tr("Falha ao abrir aplicativo", "Failed to open app"),
                )
            }
        };
        if let Some(unit) = unit {
            tokio::time::sleep(Duration::from_millis(1_500)).await;
            if let Some(reason) = launch_failure(&unit).await {
                return ToolOutcome::err(
                    "APP_LAUNCH_FAILED",
                    trf!(
                        "{app} fechou logo ao abrir: {reason}",
                        "{app} closed right after opening: {reason}"
                    ),
                    tr("Aplicativo fechou ao abrir", "App closed while opening"),
                );
            }
        }
        ToolOutcome::ok(
            json!({ "app": app.trim().to_ascii_lowercase() }),
            trf!("{app} aberto", "{app} opened"),
        )
    }
}

#[async_trait]
impl LumardTool for MediaPlayTrackTool {
    fn name(&self) -> &'static str {
        "media.play_track"
    }

    fn description(&self) -> &'static str {
        tr("Busca uma faixa no Spotify e solicita a reprodução no aplicativo local quando o usuário pedir diretamente.", "Searches a track on Spotify and requests playback in the local app when the user asks directly.")
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }

    fn requires_local_control(&self) -> bool {
        true
    }

    fn timeout_ms(&self) -> u64 {
        20_000
    }

    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "track": { "type": "string", "minLength": 1, "maxLength": 200 } }, "required": ["track"], "additionalProperties": false })
    }

    async fn execute(&self, ctx: &ToolContext, input: Value) -> ToolOutcome {
        if let Some(outcome) = local_gate(ctx, &*self.enabled) {
            return outcome;
        }
        let query = input.get("track").and_then(Value::as_str).unwrap_or("");
        let track = match self.spotify.find_track(query).await {
            Ok(track) => track,
            Err(error) => {
                return ToolOutcome::err(
                    "SPOTIFY_SEARCH_FAILED",
                    error.to_string(),
                    tr("Faixa não encontrada", "Track not found"),
                )
            }
        };
        match play_on_spotify(&track.uri).await {
            Ok(()) => ToolOutcome::ok(
                json!({ "name": track.name, "artists": track.artists, "uri": track.uri, "playing": true }),
                format!("Tocando: {} — {}", track.name, track.artists),
            ),
            Err(reason) => ToolOutcome::err(
                "SPOTIFY_PLAYBACK_FAILED",
                trf!(
                    "Encontrei {} — {}, mas não tocou. {reason}",
                    "I found {} — {}, but it did not play. {reason}",
                    track.name,
                    track.artists
                ),
                tr("Spotify não tocou", "Spotify did not play"),
            ),
        }
    }
}

#[async_trait]
impl LumardTool for MediaPlayPlaylistTool {
    fn name(&self) -> &'static str {
        "media.play_playlist"
    }

    fn description(&self) -> &'static str {
        tr("Toca no Spotify uma das playlists do usuário pelo nome (ou parte dele), quando ele pedir uma playlist diretamente.", "Plays on Spotify one of the user's playlists by name (or part of it), when they ask for a playlist directly.")
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }

    fn requires_local_control(&self) -> bool {
        true
    }

    fn timeout_ms(&self) -> u64 {
        20_000
    }

    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "playlist": { "type": "string", "minLength": 1, "maxLength": 200 } }, "required": ["playlist"], "additionalProperties": false })
    }

    async fn execute(&self, ctx: &ToolContext, input: Value) -> ToolOutcome {
        if let Some(outcome) = local_gate(ctx, &*self.enabled) {
            return outcome;
        }
        let query = input.get("playlist").and_then(Value::as_str).unwrap_or("");
        let playlist = match self.spotify.find_playlist(query).await {
            Ok(playlist) => playlist,
            Err(error) => {
                return ToolOutcome::err(
                    "SPOTIFY_SEARCH_FAILED",
                    error.to_string(),
                    tr("Playlist não encontrada", "Playlist not found"),
                )
            }
        };
        match play_on_spotify(&playlist.uri).await {
            Ok(()) => ToolOutcome::ok(
                json!({ "name": playlist.name, "uri": playlist.uri, "playing": true }),
                trf!(
                    "Tocando a playlist {}",
                    "Playing the playlist {}",
                    playlist.name
                ),
            ),
            Err(reason) => ToolOutcome::err(
                "SPOTIFY_PLAYBACK_FAILED",
                trf!(
                    "Encontrei a playlist {}, mas não tocou. {reason}",
                    "I found the playlist {}, but it did not play. {reason}",
                    playlist.name
                ),
                tr("Spotify não tocou", "Spotify did not play"),
            ),
        }
    }
}

#[async_trait]
impl LumardTool for MediaControlTool {
    fn name(&self) -> &'static str {
        "media.control"
    }

    fn description(&self) -> &'static str {
        tr("Controla o Spotify que já está aberto: pausar, continuar, próxima ou faixa anterior, quando o usuário pedir diretamente.", "Controls the already open Spotify: pause, resume, next or previous track, when the user asks directly.")
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }

    fn requires_local_control(&self) -> bool {
        true
    }

    fn timeout_ms(&self) -> u64 {
        8_000
    }

    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "action": { "type": "string", "enum": ["pause", "resume", "next", "previous"] } }, "required": ["action"], "additionalProperties": false })
    }

    async fn execute(&self, ctx: &ToolContext, input: Value) -> ToolOutcome {
        if let Some(outcome) = local_gate(ctx, &*self.enabled) {
            return outcome;
        }
        let action = input.get("action").and_then(Value::as_str).unwrap_or("");
        let method = match action {
            "pause" => "Pause",
            "resume" => "Play",
            "next" => "Next",
            "previous" => "Previous",
            _ => {
                return ToolOutcome::err(
                    "INVALID_TOOL_INPUT",
                    tr(
                        "action deve ser pause, resume, next ou previous.",
                        "action must be pause, resume, next or previous.",
                    ),
                    tr("Entrada inválida", "Invalid input"),
                )
            }
        };
        if !spotify_on_bus().await {
            return ToolOutcome::err(
                "SPOTIFY_NOT_RUNNING",
                tr("O Spotify não está aberto.", "Spotify is not open."),
                tr("Spotify fechado", "Spotify closed"),
            );
        }
        if !mpris_call(method, &[]).await {
            return ToolOutcome::err(
                "SPOTIFY_CONTROL_FAILED",
                tr(
                    "O Spotify não aceitou o comando.",
                    "Spotify did not accept the command.",
                ),
                tr("Spotify não respondeu", "Spotify did not answer"),
            );
        }
        tokio::time::sleep(Duration::from_millis(700)).await;
        let playing = spotify_playing().await;
        let track = spotify_track().await;
        ToolOutcome::ok(
            json!({
                "action": action,
                "playing": playing,
                "title": track.as_ref().map(|(title, _)| title),
                "artist": track.as_ref().map(|(_, artist)| artist),
            }),
            format!("Spotify: {action}"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn always_disabled() -> Arc<dyn Fn() -> bool + Send + Sync> {
        Arc::new(|| false)
    }

    fn always_enabled() -> Arc<dyn Fn() -> bool + Send + Sync> {
        Arc::new(|| true)
    }

    fn ctx() -> ToolContext {
        ToolContext {
            correlation_id: "test".to_string(),
            local_control: false,
            tainted: false,
        }
    }

    #[tokio::test]
    async fn open_app_rejects_when_local_control_disabled() {
        let tool = DesktopOpenAppTool {
            enabled: always_disabled(),
        };
        let outcome = tool.execute(&ctx(), json!({ "app": "spotify" })).await;
        let ToolOutcome::Err { code, .. } = outcome else {
            panic!("expected an error outcome");
        };
        assert_eq!(code, "LOCAL_CONTROL_DISABLED");
    }

    #[tokio::test]
    async fn open_app_rejects_an_app_outside_the_allowlist() {
        let tool = DesktopOpenAppTool {
            enabled: always_enabled(),
        };
        let outcome = tool.execute(&ctx(), json!({ "app": "rm -rf ~" })).await;
        let ToolOutcome::Err { code, .. } = outcome else {
            panic!("expected an error outcome");
        };
        assert_eq!(code, "APP_NOT_ALLOWED");
    }

    #[test]
    fn reads_the_current_track_from_mpris_metadata() {
        let metadata = r#"{"type":"a{sv}","data":{"xesam:title":{"type":"s","data":"Back In Black"},"xesam:artist":{"type":"as","data":["AC/DC"]}}}"#;
        assert_eq!(
            track_from_metadata(metadata),
            Some(("Back In Black".to_string(), "AC/DC".to_string()))
        );
        assert_eq!(track_from_metadata("{}"), None);
    }

    #[test]
    fn reads_mpris_playback_status() {
        assert!(is_playing("s \"Playing\"\n"));
        assert!(!is_playing("s \"Paused\""));
        assert!(!is_playing(""));
    }

    #[test]
    fn reads_wpctl_volume() {
        assert_eq!(parse_wpctl_volume("Volume: 0.80\n"), Some(0.8));
        assert_eq!(parse_wpctl_volume("Volume: 0.50 [MUTED]"), Some(0.5));
        assert_eq!(parse_wpctl_volume(""), None);
    }

    #[test]
    fn finds_the_spotify_stream_node() {
        let dump = r#"[
            {"id": 56, "info": {"props": {"application.process.binary": "spotify"}}},
            {"id": 70, "info": {"props": {"media.class": "Stream/Output/Audio", "client.id": 12}}},
            {"id": 82, "info": {"props": {"media.class": "Stream/Output/Audio", "client.id": 56}}}
        ]"#;
        assert_eq!(spotify_stream_node(dump), Some(82));
        assert_eq!(spotify_stream_node("[]"), None);
    }

    #[test]
    fn surfaces_the_crash_reason_from_the_journal() {
        let journal = "Started lumard-app-spotify-1.\n/opt/spotify/spotify: error while loading shared libraries: libayatana-indicator3.so.7: cannot open shared object file\nlumard-app-spotify-1.service: Main process exited, code=exited, status=127/n/a\n";
        assert_eq!(
            last_meaningful_line(journal),
            Some("/opt/spotify/spotify: error while loading shared libraries: libayatana-indicator3.so.7: cannot open shared object file")
        );
        assert_eq!(last_meaningful_line(""), None);
    }

    #[tokio::test]
    async fn play_track_rejects_when_local_control_disabled() {
        let tool = MediaPlayTrackTool {
            spotify: SpotifyClient::from_config(&Config::test_default()),
            enabled: always_disabled(),
        };
        let outcome = tool.execute(&ctx(), json!({ "track": "anything" })).await;
        let ToolOutcome::Err { code, .. } = outcome else {
            panic!("expected an error outcome");
        };
        assert_eq!(code, "LOCAL_CONTROL_DISABLED");
    }
}
