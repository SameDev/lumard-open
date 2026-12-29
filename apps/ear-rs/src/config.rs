use lumard_language::trf;
use std::collections::HashMap;
use std::path::PathBuf;

pub struct EarConfig {
    pub core_url: String,
    pub data_dir: PathBuf,
    pub wakeword_path: PathBuf,
    pub wakeword_model_path: PathBuf,
    pub wake_threshold: f32,
    pub wake_min_scores: usize,
    pub vad_threshold: f32,
    pub wake_voice_peak: f32,
    pub follow_up_seconds: u64,
    pub speak_alerts: bool,
    pub pause_in_calls: bool,
    pub echo_cancel: bool,
    pub user_name: Option<String>,
}

/// Only LUMARD_*/EAR_* keys are taken from `.env`: the shared file also holds
/// provider keys and credentials the ear never needs, and anything placed in
/// the process environment would leak into pw-record/pw-play children.
pub fn relevant_env() -> HashMap<String, String> {
    let mut values: HashMap<String, String> = dotenvy::dotenv_iter()
        .map(|iter| {
            iter.filter_map(Result::ok)
                .filter(|(key, _)| is_relevant(key))
                .collect()
        })
        .unwrap_or_default();
    for (key, value) in std::env::vars() {
        if is_relevant(&key) {
            values.insert(key, value);
        }
    }
    values
}

fn is_relevant(key: &str) -> bool {
    key.starts_with("LUMARD_") || key.starts_with("EAR_")
}

fn expand_home(value: &str) -> PathBuf {
    match value.strip_prefix("~/") {
        Some(rest) => dirs::home_dir().unwrap_or_default().join(rest),
        None => PathBuf::from(value),
    }
}

impl EarConfig {
    pub fn from_values(values: &HashMap<String, String>) -> Self {
        let get = |key: &str| {
            values
                .get(key)
                .map(String::as_str)
                .filter(|value| !value.is_empty())
        };
        let host = get("LUMARD_HOST").unwrap_or("127.0.0.1");
        let port = get("LUMARD_PORT").unwrap_or("7341");
        let data_dir = expand_home(get("LUMARD_DATA_DIR").unwrap_or("~/.local/share/lumard"));
        let wakeword_path = get("EAR_WAKEWORD_PATH")
            .map(expand_home)
            .unwrap_or_else(|| data_dir.join("wakeword-lumard.rpw"));
        Self {
            user_name: get("LUMARD_USER_NAME").map(str::to_string),
            core_url: get("EAR_CORE_URL")
                .map(str::to_string)
                .unwrap_or_else(|| format!("http://{host}:{port}")),
            wakeword_model_path: get("EAR_WAKEWORD_MODEL")
                .map(expand_home)
                .unwrap_or_else(|| data_dir.join("wakeword-model.rpw")),
            wakeword_path,
            wake_min_scores: get("EAR_WAKE_MIN_SCORES")
                .and_then(|value| value.parse().ok())
                .unwrap_or(3),
            wake_threshold: get("EAR_WAKE_THRESHOLD")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0.5),
            vad_threshold: get("EAR_VAD_THRESHOLD")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0.35),
            wake_voice_peak: get("EAR_WAKE_VOICE_PEAK")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0.0),
            follow_up_seconds: get("EAR_FOLLOW_UP_SECONDS")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0),
            speak_alerts: get("EAR_SPEAK_ALERTS") != Some("false"),
            pause_in_calls: get("EAR_PAUSE_IN_CALLS") != Some("false"),
            echo_cancel: get("EAR_ECHO_CANCEL") == Some("true"),
            data_dir,
        }
    }

    /// A trained model (it learns from negatives too) beats the template
    /// reference whenever one exists.
    pub fn active_wakeword_path(&self) -> &std::path::Path {
        if self.wakeword_model_path.is_file() {
            &self.wakeword_model_path
        } else {
            &self.wakeword_path
        }
    }

    pub fn read_token(&self) -> Result<String, String> {
        let path = self.data_dir.join("auth.token");
        std::fs::read_to_string(&path)
            .map(|token| token.trim().to_string())
            .ok()
            .filter(|token| !token.is_empty())
            .ok_or_else(|| {
                trf!(
                    "token do Core não encontrado em {}; o Core já rodou alguma vez?",
                    "Core token not found in {}; has the Core ever run?",
                    path.display()
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_defaults_from_the_core_settings() {
        let values = HashMap::from([
            ("LUMARD_PORT".to_string(), "8000".to_string()),
            ("LUMARD_DATA_DIR".to_string(), "/tmp/lumard".to_string()),
        ]);
        let config = EarConfig::from_values(&values);
        assert_eq!(config.core_url, "http://127.0.0.1:8000");
        assert_eq!(
            config.wakeword_path,
            PathBuf::from("/tmp/lumard/wakeword-lumard.rpw")
        );
        assert_eq!(config.follow_up_seconds, 0);
        assert_eq!(config.vad_threshold, 0.35);
        assert_eq!(config.wake_min_scores, 3);
        assert_eq!(config.wake_voice_peak, 0.0);
        assert!(config.speak_alerts);
        assert!(config.pause_in_calls);
    }

    #[test]
    fn parses_custom_ear_overrides() {
        let values = HashMap::from([
            ("EAR_VAD_THRESHOLD".to_string(), "0.42".to_string()),
            ("EAR_WAKE_MIN_SCORES".to_string(), "4".to_string()),
            ("EAR_WAKE_VOICE_PEAK".to_string(), "0.25".to_string()),
        ]);
        let config = EarConfig::from_values(&values);
        assert_eq!(config.vad_threshold, 0.42);
        assert_eq!(config.wake_min_scores, 4);
        assert_eq!(config.wake_voice_peak, 0.25);
    }

    #[test]
    fn ignores_unrelated_keys() {
        assert!(is_relevant("EAR_WAKE_THRESHOLD"));
        assert!(!is_relevant("OPENAI_API_KEY"));
    }
}
