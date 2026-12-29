use lumard_language::{tr, trf};
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::process::Command;

const POLL_STEP: Duration = Duration::from_millis(100);
const POLL_ATTEMPTS: usize = 30;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WindowInfo {
    pub id: String,
    pub caption: String,
    #[serde(rename = "cls")]
    pub class: String,
    #[serde(rename = "min")]
    pub minimized: bool,
    #[serde(rename = "desk")]
    pub desktops: Vec<i64>,
    #[serde(default)]
    pub pid: u32,
}

const LIST_SCRIPT: &str = r#"
const out = workspace.windowList().filter(w => w.normalWindow).map(w => ({
  id: String(w.internalId), caption: w.caption, cls: w.resourceClass, min: w.minimized,
  desk: w.desktops.map(d => d.x11DesktopNumber), pid: w.pid
}));
print("__MARK__" + JSON.stringify(out));
"#;

/// The id is interpolated into JS, so only the `{uuid}` shape KWin emits is allowed.
fn is_window_id(id: &str) -> bool {
    id.len() == 38
        && id.starts_with('{')
        && id.ends_with('}')
        && id[1..37].chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

const ACTIVE_SCRIPT: &str = r#"
const w = workspace.activeWindow;
print("__MARK__" + JSON.stringify(w ? {
  id: String(w.internalId), caption: w.caption, cls: w.resourceClass, min: w.minimized,
  desk: w.desktops.map(d => d.x11DesktopNumber), pid: w.pid
} : null));
"#;

fn focus_script(id: &str) -> String {
    format!(
        r#"
const target = workspace.windowList().find(w => String(w.internalId) === "{id}");
if (target) {{
  target.minimized = false;
  if (target.desktops.length > 0 && !target.desktops.includes(workspace.currentDesktop)) workspace.currentDesktop = target.desktops[0];
  workspace.activeWindow = target;
  print("__MARK__ok");
}} else {{
  print("__MARK__missing");
}}
"#
    )
}

async fn busctl(args: &[&str]) -> Option<String> {
    let output = Command::new("busctl")
        .arg("--user")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .await
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Runs a KWin script and returns what it `print()`ed after `__MARK__`. KWin
/// has no return channel, so the output is read back from the user journal,
/// keyed by a one-off nonce so unrelated log lines can't be mistaken for it.
async fn run_script(body: &str) -> Result<String, String> {
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let marker = format!("LUMARD:{nonce}:");
    let source = body.replace("__MARK__", &marker);
    let path = std::env::temp_dir().join(format!("lumard-kwin-{nonce}.js"));
    tokio::fs::write(&path, source).await.map_err(|error| {
        trf!(
            "não consegui preparar o script: {error}",
            "could not prepare the script: {error}"
        )
    })?;
    let name = format!("lumard-{nonce}");
    let result = run_loaded_script(&path.to_string_lossy(), &name, &marker).await;
    let _ = tokio::fs::remove_file(&path).await;
    let _ = busctl(&[
        "call",
        "org.kde.KWin",
        "/Scripting",
        "org.kde.kwin.Scripting",
        "unloadScript",
        "s",
        &name,
    ])
    .await;
    result
}

async fn run_loaded_script(path: &str, name: &str, marker: &str) -> Result<String, String> {
    let loaded = busctl(&[
        "call",
        "org.kde.KWin",
        "/Scripting",
        "org.kde.kwin.Scripting",
        "loadScript",
        "ss",
        path,
        name,
    ])
    .await
    .ok_or(tr(
        "O KWin não respondeu (isto exige KDE Plasma 6).",
        "KWin did not answer (this requires KDE Plasma 6).",
    ))?;
    let id: i64 = loaded
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .ok_or(tr("O KWin recusou o script.", "KWin refused the script."))?;
    busctl(&[
        "call",
        "org.kde.KWin",
        &format!("/Scripting/Script{id}"),
        "org.kde.kwin.Script",
        "run",
    ])
    .await
    .ok_or(tr(
        "O KWin não executou o script.",
        "KWin did not run the script.",
    ))?;
    for _ in 0..POLL_ATTEMPTS {
        tokio::time::sleep(POLL_STEP).await;
        let journal = Command::new("journalctl")
            .args([
                "--user",
                "--since",
                "30 seconds ago",
                "-o",
                "cat",
                "--no-pager",
                "-g",
                marker,
            ])
            .stdin(Stdio::null())
            .output()
            .await
            .map_err(|error| {
                trf!(
                    "não consegui ler o retorno do KWin: {error}",
                    "could not read the KWin reply: {error}"
                )
            })?;
        let text = String::from_utf8_lossy(&journal.stdout);
        if let Some(line) = text.lines().rev().find_map(|line| line.split_once(marker)) {
            return Ok(line.1.trim().to_string());
        }
    }
    Err(tr(
        "O KWin não devolveu o resultado a tempo.",
        "KWin did not return the result in time.",
    )
    .to_string())
}

pub async fn list_windows() -> Result<Vec<WindowInfo>, String> {
    let raw = run_script(LIST_SCRIPT).await?;
    serde_json::from_str(&raw).map_err(|_| {
        tr(
            "O KWin devolveu uma lista de janelas ilegível.",
            "KWin returned an unreadable window list.",
        )
        .to_string()
    })
}

/// The window that has focus right now, if any.
pub async fn active_window() -> Option<WindowInfo> {
    let raw = run_script(ACTIVE_SCRIPT).await.ok()?;
    serde_json::from_str::<Option<WindowInfo>>(&raw)
        .ok()
        .flatten()
}

pub async fn focus_window(id: &str) -> Result<(), String> {
    if !is_window_id(id) {
        return Err(tr(
            "Identificador de janela inválido.",
            "Invalid window identifier.",
        )
        .to_string());
    }
    match run_script(&focus_script(id)).await?.as_str() {
        "ok" => Ok(()),
        _ => Err(tr("A janela não existe mais.", "The window no longer exists.").to_string()),
    }
}

pub async fn set_workspace(number: u32) -> Result<(), String> {
    let reply = busctl(&[
        "call",
        "org.kde.KWin",
        "/KWin",
        "org.kde.KWin",
        "setCurrentDesktop",
        "i",
        &number.to_string(),
    ])
    .await
    .ok_or(tr(
        "O KWin não respondeu (isto exige KDE Plasma 6).",
        "KWin did not answer (this requires KDE Plasma 6).",
    ))?;
    if reply.ends_with("true") || current_workspace().await == Some(number) {
        Ok(())
    } else {
        Err(trf!(
            "O workspace {number} não existe.",
            "Workspace {number} does not exist."
        ))
    }
}

/// KWin answers `false` both for a desktop that doesn't exist and for one that
/// is already current, so the current number settles which of the two it was.
async fn current_workspace() -> Option<u32> {
    let reply = busctl(&[
        "call",
        "org.kde.KWin",
        "/KWin",
        "org.kde.KWin",
        "currentDesktop",
    ])
    .await?;
    parse_int_reply(&reply)
}

fn parse_int_reply(reply: &str) -> Option<u32> {
    let mut parts = reply.split_whitespace();
    (parts.next()? == "i").then(|| parts.next()?.parse().ok())?
}

fn fold(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            other => other,
        })
        .filter(|c| c.is_alphanumeric())
        .collect()
}

const ALIASES: &[(&str, &[&str])] = &[
    (
        "navegador",
        &["brave", "zen", "firefox", "chrome", "chromium"],
    ),
    (
        "browser",
        &["brave", "zen", "firefox", "chrome", "chromium"],
    ),
    (
        "terminal",
        &["kitty", "konsole", "alacritty", "wezterm", "foot"],
    ),
    ("codigo", &["code", "codium"]),
    ("vscode", &["code"]),
    ("docker", &["dockerdesktop"]),
];

/// Best window for a spoken name: app class beats title, aliases ("navegador")
/// expand to known apps, and visible windows beat minimized ones.
pub fn find_window<'a>(windows: &'a [WindowInfo], query: &str) -> Option<&'a WindowInfo> {
    let query = fold(query);
    if query.is_empty() {
        return None;
    }
    let mut needles = vec![query.clone()];
    if let Some((_, apps)) = ALIASES.iter().find(|(alias, _)| *alias == query) {
        needles.extend(apps.iter().map(|app| app.to_string()));
    }
    windows
        .iter()
        .filter(|window| !window.caption.trim().is_empty())
        .filter_map(|window| {
            let class = fold(&window.class);
            let caption = fold(&window.caption);
            let mut score = 0;
            if needles.contains(&class) {
                score += 6;
            } else if needles.iter().any(|needle| class.contains(needle.as_str())) {
                score += 4;
            }
            if caption.contains(&query) {
                score += 2;
            }
            (score > 0).then(|| (score + i32::from(!window.minimized), window))
        })
        .max_by_key(|(score, _)| *score)
        .map(|(_, window)| window)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: &str, caption: &str, class: &str, minimized: bool) -> WindowInfo {
        WindowInfo {
            id: id.to_string(),
            caption: caption.to_string(),
            class: class.to_string(),
            minimized,
            desktops: vec![1],
            pid: 0,
        }
    }

    #[tokio::test]
    #[ignore = "needs a live KDE Plasma 6 session"]
    async fn reads_the_active_window_through_kwin() {
        let active = active_window().await.expect("an active window");
        assert!(is_window_id(&active.id));
    }

    #[tokio::test]
    #[ignore = "needs a live KDE Plasma 6 session"]
    async fn lists_real_windows_through_kwin() {
        let windows = list_windows().await.expect("kwin");
        assert!(!windows.is_empty());
        assert!(windows.iter().all(|window| is_window_id(&window.id)));
        assert!(windows.iter().all(|window| window.pid > 0));
    }

    #[tokio::test]
    #[ignore = "moves focus and workspace on a live KDE Plasma 6 session"]
    async fn focus_and_workspace_roundtrip_on_a_live_session() {
        let current = |out: String| {
            out.split_whitespace()
                .nth(1)
                .unwrap()
                .parse::<u32>()
                .unwrap()
        };
        let read_desktop = || async {
            current(
                busctl(&[
                    "call",
                    "org.kde.KWin",
                    "/KWin",
                    "org.kde.KWin",
                    "currentDesktop",
                ])
                .await
                .unwrap(),
            )
        };
        let start = read_desktop().await;
        let windows = list_windows().await.expect("kwin");
        let target = windows
            .iter()
            .find(|w| !w.caption.is_empty())
            .expect("a window");

        focus_window(&target.id).await.expect("focus");
        let other = if start == 1 { 2 } else { 1 };
        set_workspace(other).await.expect("switch");
        assert_eq!(read_desktop().await, other);
        set_workspace(start).await.expect("switch back");
        assert_eq!(read_desktop().await, start);
        set_workspace(start)
            .await
            .expect("switching to the current workspace is not an error");
        assert!(set_workspace(99).await.is_err());
        assert!(focus_window("{00000000-0000-0000-0000-000000000000}")
            .await
            .is_err());
    }

    #[test]
    fn reads_a_busctl_integer_reply() {
        assert_eq!(parse_int_reply("i 3"), Some(3));
        assert_eq!(parse_int_reply("b true"), None);
        assert_eq!(parse_int_reply("i x"), None);
        assert_eq!(parse_int_reply(""), None);
    }

    #[test]
    fn only_kwin_shaped_ids_reach_the_script() {
        assert!(is_window_id("{186d415d-a4b1-4967-9a58-fda7565a9f2c}"));
        assert!(!is_window_id(
            "{186d415d-a4b1-4967-9a58-fda7565a9f2c}\"); evil(); (\""
        ));
        assert!(!is_window_id("x"));
    }

    #[test]
    fn class_match_beats_a_caption_that_merely_mentions_the_app() {
        let windows = vec![
            window(
                "{a}",
                "Como configurar o Discord - Brave",
                "brave-browser",
                false,
            ),
            window("{b}", "#geral | Servidor", "discord", false),
        ];
        assert_eq!(find_window(&windows, "Discord").unwrap().id, "{b}");
    }

    #[test]
    fn aliases_expand_to_known_apps_and_prefer_visible_windows() {
        let windows = vec![
            window("{a}", "Página - Brave", "brave-browser", true),
            window("{b}", "Outra - Zen Browser", "app.zen_browser.zen", false),
        ];
        assert_eq!(find_window(&windows, "navegador").unwrap().id, "{b}");
    }

    #[test]
    fn accents_and_case_are_ignored_and_no_match_is_none() {
        let windows = vec![window("{a}", "Terminal", "kitty", false)];
        assert_eq!(find_window(&windows, "TERMINAL").unwrap().id, "{a}");
        assert!(find_window(&windows, "spotify").is_none());
        assert!(find_window(&windows, "  ").is_none());
    }
}
