use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;

use crate::agent_hooks::HookedAgent;
use crate::agent_sessions::signal_dir;

/// Codex writes its limits after every answer, so they are near the end.
const TAIL_BYTES: u64 = 512 * 1024;
const RECENT_CODEX_DAYS: usize = 8;
const RECENT_CODEX_FILES: usize = 4;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageWindow {
    pub label: &'static str,
    pub used_percent: f64,
    pub resets_at: String,
}

/// How much of a plan's limits is spent, as the agent itself last reported.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentUsage {
    pub agent: &'static str,
    pub windows: Vec<UsageWindow>,
    pub updated_at: String,
}

/// A window past its reset says nothing about the current one: leave it out.
fn window(
    label: &'static str,
    used: Option<&Value>,
    resets_at: Option<&Value>,
    now: DateTime<Utc>,
) -> Option<UsageWindow> {
    let resets_at = DateTime::from_timestamp(resets_at?.as_f64()? as i64, 0)?;
    (resets_at > now).then_some(UsageWindow {
        label,
        used_percent: used?.as_f64()?.clamp(0.0, 100.0),
        resets_at: resets_at.to_rfc3339(),
    })
}

fn claude_windows(limits: &Value, now: DateTime<Utc>) -> Vec<UsageWindow> {
    [("5h", "five_hour"), ("7d", "seven_day")]
        .into_iter()
        .filter_map(|(label, key)| {
            let limit = limits.get(key)?;
            window(
                label,
                limit.get("used_percentage"),
                limit.get("resets_at"),
                now,
            )
        })
        .collect()
}

fn codex_windows(limits: &Value, now: DateTime<Utc>) -> Vec<UsageWindow> {
    ["primary", "secondary"]
        .into_iter()
        .filter_map(|key| {
            let limit = limits.get(key)?;
            let label = match limit.get("window_minutes")?.as_u64()? {
                300 => "5h",
                10_080 => "7d",
                _ => return None,
            };
            window(
                label,
                limit.get("used_percent"),
                limit.get("resets_at"),
                now,
            )
        })
        .collect()
}

fn usage(agent: &'static str, windows: Vec<UsageWindow>, at: SystemTime) -> Option<AgentUsage> {
    (!windows.is_empty()).then(|| AgentUsage {
        agent,
        windows,
        updated_at: DateTime::<Utc>::from(at).to_rfc3339(),
    })
}

fn claude(dir: &Path, now: DateTime<Utc>) -> Option<AgentUsage> {
    let path = dir.join("claude.usage");
    let limits = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
    let at = std::fs::metadata(&path).ok()?.modified().ok()?;
    usage("claude", claude_windows(&limits, now), at)
}

fn children(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    found.sort();
    found.reverse();
    found
}

/// `sessions/<year>/<month>/<day>/*.jsonl`, the most recently written first.
fn recent_codex_files(sessions: &Path) -> Vec<(SystemTime, PathBuf)> {
    let mut files: Vec<(SystemTime, PathBuf)> = children(sessions)
        .iter()
        .flat_map(|year| children(year))
        .flat_map(|month| children(&month))
        .take(RECENT_CODEX_DAYS)
        .flat_map(|day| children(&day))
        .filter(|path| path.extension().is_some_and(|kind| kind == "jsonl"))
        .filter_map(|path| Some((std::fs::metadata(&path).ok()?.modified().ok()?, path)))
        .collect();
    files.sort_by(|a, b| b.cmp(a));
    files.truncate(RECENT_CODEX_FILES);
    files
}

fn last_codex_limits(path: &Path) -> Option<Value> {
    let mut file = std::fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(TAIL_BYTES)))
        .ok()?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail).ok()?;
    String::from_utf8_lossy(&tail)
        .lines()
        .rev()
        .filter(|line| line.contains("\"rate_limits\""))
        .find_map(|line| {
            let mut event: Value = serde_json::from_str(line).ok()?;
            let limits = event.pointer_mut("/payload/rate_limits")?.take();
            limits.is_object().then_some(limits)
        })
}

fn codex(home: &Path, now: DateTime<Utc>) -> Option<AgentUsage> {
    recent_codex_files(&home.join("sessions"))
        .into_iter()
        .find_map(|(at, path)| usage("codex", codex_windows(&last_codex_limits(&path)?, now), at))
}

pub fn read() -> Vec<AgentUsage> {
    let now = Utc::now();
    [
        signal_dir().and_then(|dir| claude(&dir, now)),
        HookedAgent::Codex
            .folder()
            .and_then(|home| codex(&home, now)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn now() -> DateTime<Utc> {
        DateTime::from_timestamp(1_800_000_000, 0).unwrap()
    }

    #[test]
    fn reads_claude_limits_and_drops_a_window_already_reset() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(claude(dir.path(), now()), None);
        let limits = json!({
            "five_hour": { "used_percentage": 23.5, "resets_at": 1_800_003_600 },
            "seven_day": { "used_percentage": 41.2, "resets_at": 1_799_999_999 }
        });
        std::fs::write(dir.path().join("claude.usage"), limits.to_string()).unwrap();
        let usage = claude(dir.path(), now()).unwrap();
        assert_eq!(usage.windows.len(), 1);
        assert_eq!(usage.windows[0].label, "5h");
        assert_eq!(usage.windows[0].used_percent, 23.5);
    }

    #[test]
    fn reads_the_last_codex_limits_of_the_newest_session() {
        let dir = tempfile::tempdir().unwrap();
        let day = dir.path().join("sessions/2026/12/28");
        std::fs::create_dir_all(&day).unwrap();
        let line = |used: f64| {
            json!({ "payload": { "type": "token_count", "rate_limits": {
                "primary": { "used_percent": used, "window_minutes": 300, "resets_at": 1_800_003_600 },
                "secondary": { "used_percent": 7.0, "window_minutes": 10_080, "resets_at": 1_800_500_000 }
            } } })
            .to_string()
        };
        let empty = json!({ "payload": { "rate_limits": null } });
        let text = format!("{}\n{}\n{empty}\n", line(3.0), line(19.0));
        std::fs::write(day.join("rollout-a.jsonl"), text).unwrap();
        let usage = codex(dir.path(), now()).unwrap();
        let read: Vec<_> = usage
            .windows
            .iter()
            .map(|window| (window.label, window.used_percent))
            .collect();
        assert_eq!(read, [("5h", 19.0), ("7d", 7.0)]);
    }
}
