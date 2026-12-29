use lumard_language::trf;
use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use rand::RngCore;

#[derive(Debug, Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub log_level: String,
    pub data_dir: PathBuf,
    pub database_path: PathBuf,
    pub local_token_path: PathBuf,
    pub remote_token_path: PathBuf,
    pub remote_addrs: Vec<String>,
    pub skills_dir: PathBuf,
    pub skill_dirs: Vec<String>,
    pub auth_token_env: String,
    pub llm_mode: String,
    pub chromium_path: String,
    pub ollama_base_url: String,
    pub ollama_model: String,
    pub openai_api_key: String,
    pub openai_base_url: String,
    pub openai_model: String,
    pub openai_model_fast: String,
    pub openai_model_think: String,
    pub anthropic_api_key: String,
    pub anthropic_base_url: String,
    pub anthropic_model: String,
    pub gemini_api_key: String,
    pub gemini_base_url: String,
    pub gemini_model: String,
    pub spotify_client_id: String,
    pub spotify_client_secret: String,
    pub spotify_user_id: String,
    pub proactive_enabled: bool,
    /// Minutes an agent waits for the user before an alert; 0 turns it off.
    pub agent_wait_minutes: u64,
    /// Set when a `.env` exists but could not be loaded: dotenvy stops at the
    /// first bad line, so none of its variables are in effect.
    pub env_file_error: Option<String>,
    pub whisper_cpp_path: String,
    pub whisper_model_path: String,
    pub whisper_language: String,
    pub tts_engine: String,
    pub kokoro_url: String,
    pub kokoro_voice: String,
    pub kokoro_voice_en: String,
    pub kokoro_speed: f64,
    pub piper_path: String,
    pub piper_model_path: String,
    pub piper_model_config_path: String,
    pub piper_model_path_en: String,
    pub piper_model_config_path_en: String,
    pub piper_noise_scale: f64,
    pub piper_noise_w: f64,
    pub piper_length_scale: f64,
    pub piper_sentence_silence: f64,
    pub obsidian_vault_path: String,
    pub telegram_api_base_url: String,
    pub telegram_bot_token: String,
    pub telegram_chat_id: String,
    pub filesystem_allowed_paths: Vec<PathBuf>,
    pub github_token: String,
    pub clickup_api_token: String,
    pub wol_devices: String,
    pub casaos_base_url: String,
    pub casaos_username: String,
    pub casaos_password: String,
    pub infra_mock: bool,
}

/// 1-based numbers of the lines dotenv cannot parse (not blank, not a comment,
/// not `KEY=value`). Only numbers are reported: a rejected line may hold a secret.
pub fn invalid_env_lines(text: &str) -> Vec<usize> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| {
            let line = line.trim();
            let line = line.strip_prefix("export ").map_or(line, str::trim_start);
            if line.is_empty() || line.starts_with('#') {
                return false;
            }
            let Some((key, _)) = line.split_once('=') else {
                return true;
            };
            let key = key.trim_end();
            key.is_empty()
                || key.starts_with(|c: char| c.is_ascii_digit())
                || !key
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        })
        .map(|(index, _)| index + 1)
        .collect()
}

fn env_file_problem() -> String {
    let location = std::env::current_dir()
        .ok()
        .and_then(|dir| {
            dir.ancestors()
                .map(|ancestor| ancestor.join(".env"))
                .find(|path| path.is_file())
        })
        .and_then(|path| std::fs::read_to_string(path).ok())
        .map(|text| invalid_env_lines(&text))
        .filter(|lines| !lines.is_empty())
        .map(|lines| {
            let lines: Vec<String> = lines.iter().map(usize::to_string).collect();
            trf!(
                " Linha(s) inválida(s): {}.",
                " Invalid line(s): {}.",
                lines.join(", ")
            )
        })
        .unwrap_or_default();
    trf!("O arquivo .env não pôde ser lido e nenhuma variável dele está valendo (tokens, GitHub, Spotify…).{location} Cada linha precisa ser CHAVE=valor, sem caracteres soltos antes da chave.", "The .env file could not be read and none of its variables is in effect (tokens, GitHub, Spotify…).{location} Each line must be KEY=value, with no stray characters before the key.")
}

fn env_or(key: &str, default: &str) -> String {
    env::var(key).unwrap_or_else(|_| default.to_string())
}

fn env_f64(key: &str, default: f64) -> f64 {
    env::var(key)
        .ok()
        .and_then(|value| value.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0)
        .unwrap_or(default)
}

fn expand_home(value: &str) -> PathBuf {
    if value == "~" {
        dirs::home_dir().expect("cannot resolve home directory")
    } else if let Some(rest) = value.strip_prefix("~/") {
        let home = dirs::home_dir().expect("cannot resolve home directory");
        home.join(rest)
    } else {
        PathBuf::from(value)
    }
}

/// `filesystem.read_file`/`filesystem.write_file` are gated by `localControl`
/// but otherwise take an arbitrary path with no per-project record behind
/// it (see `local::project_path::validate_allowed_path`). `raw` is a
/// colon-separated list of absolute roots (`~` expanded); an empty/unset
/// value defaults to the home directory alone. Each root is canonicalized
/// up front so runtime comparisons don't have to resolve `..`/symlinks in
/// the configured roots themselves, only in the requested path.
fn parse_filesystem_allowed_paths(raw: &str) -> Vec<PathBuf> {
    let roots: Vec<PathBuf> = raw
        .split(':')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(expand_home)
        .map(|path| std::fs::canonicalize(&path).unwrap_or(path))
        .collect();
    if roots.is_empty() {
        // Unset, blank, or `.env.example`'s bare `FILESYSTEM_ALLOWED_PATHS=`
        // all mean the same thing: no explicit choice was made, so fall
        // back to the safe default instead of silently allowing nothing.
        vec![expand_home("~")]
    } else {
        roots
    }
}

impl Config {
    pub fn load() -> Self {
        let env_file_error = match dotenvy::dotenv() {
            Err(dotenvy::Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => Some(env_file_problem()),
            Ok(_) => None,
        };
        let host = env_or("LUMARD_HOST", "127.0.0.1");
        let port: u16 = env_or("LUMARD_PORT", "7341")
            .parse()
            .expect("LUMARD_PORT must be a valid port number");
        let log_level = env_or("LUMARD_LOG_LEVEL", "info");
        let data_dir = expand_home(&env_or("LUMARD_DATA_DIR", "~/.local/share/lumard"));
        let database_url = env_or("DATABASE_URL", "file:~/.local/share/lumard/lumard.db");
        let database_path = if let Some(rest) = database_url.strip_prefix("file:") {
            expand_home(rest)
        } else {
            data_dir.join("lumard.db")
        };
        let local_token_path = data_dir.join("auth.token");
        let remote_token_path = data_dir.join("remote.token");
        let skills_dir = env::var("LUMARD_SKILLS_DIR")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .map(|value| expand_home(&value))
            .unwrap_or_else(|| data_dir.join("skills"));
        let skill_dirs = env_or("LUMARD_SKILL_DIRS", "")
            .split(':')
            .map(str::trim)
            .filter(|dir| !dir.is_empty())
            .map(str::to_string)
            .collect();
        let remote_addrs = env_or("LUMARD_REMOTE_ADDRS", "")
            .split(',')
            .map(|addr| addr.trim().to_string())
            .filter(|addr| !addr.is_empty())
            .collect();
        let auth_token_env = env_or("LUMARD_AUTH_TOKEN", "");
        let llm_mode = env_or("LLM_MODE", "auto");
        let chromium_path = env_or("CHROMIUM_PATH", "");

        Config {
            host,
            port,
            log_level,
            data_dir,
            database_path,
            local_token_path,
            remote_token_path,
            remote_addrs,
            skills_dir,
            skill_dirs,
            auth_token_env,
            llm_mode,
            chromium_path,
            ollama_base_url: env_or("OLLAMA_BASE_URL", "http://127.0.0.1:11434"),
            ollama_model: env_or("OLLAMA_MODEL", "qwen3:8b"),
            openai_api_key: env_or("OPENAI_API_KEY", ""),
            openai_base_url: env_or("OPENAI_BASE_URL", "https://api.openai.com/v1"),
            openai_model: env_or("OPENAI_MODEL", ""),
            openai_model_fast: env_or("OPENAI_MODEL_FAST", ""),
            openai_model_think: env_or("OPENAI_MODEL_THINK", ""),
            anthropic_api_key: env_or("ANTHROPIC_API_KEY", ""),
            anthropic_base_url: env_or("ANTHROPIC_BASE_URL", "https://api.anthropic.com"),
            anthropic_model: env_or("ANTHROPIC_MODEL", ""),
            gemini_api_key: env_or("GEMINI_API_KEY", ""),
            gemini_base_url: env_or(
                "GEMINI_BASE_URL",
                "https://generativelanguage.googleapis.com",
            ),
            gemini_model: env_or("GEMINI_MODEL", ""),
            spotify_client_id: env_or("SPOTIFY_CLIENT_ID", ""),
            spotify_client_secret: env_or("SPOTIFY_CLIENT_SECRET", ""),
            spotify_user_id: env_or("SPOTIFY_USER_ID", ""),
            proactive_enabled: env_or("LUMARD_PROACTIVE", "true") != "false",
            agent_wait_minutes: env_or("LUMARD_AGENT_WAIT_MINUTES", "3")
                .parse()
                .unwrap_or(3)
                .min(24 * 60),
            env_file_error,
            whisper_cpp_path: env_or("WHISPER_CPP_PATH", ""),
            whisper_model_path: env_or("WHISPER_MODEL_PATH", ""),
            whisper_language: env_or("WHISPER_LANGUAGE", ""),
            tts_engine: env_or("TTS_ENGINE", "piper"),
            kokoro_url: env_or("KOKORO_URL", "http://127.0.0.1:7350"),
            kokoro_voice: env_or("KOKORO_VOICE", "pm_alex"),
            kokoro_voice_en: env_or("KOKORO_VOICE_EN", "am_michael"),
            kokoro_speed: env_f64("KOKORO_SPEED", 1.0),
            piper_path: env_or("PIPER_PATH", ""),
            piper_model_path: env_or("PIPER_MODEL_PATH", ""),
            piper_model_config_path: env_or("PIPER_MODEL_CONFIG_PATH", ""),
            piper_model_path_en: env_or("PIPER_MODEL_PATH_EN", ""),
            piper_model_config_path_en: env_or("PIPER_MODEL_CONFIG_PATH_EN", ""),
            piper_noise_scale: env_f64("PIPER_NOISE_SCALE", 0.85),
            piper_noise_w: env_f64("PIPER_NOISE_W", 1.0),
            piper_length_scale: env_f64("PIPER_LENGTH_SCALE", 0.95),
            piper_sentence_silence: env_f64("PIPER_SENTENCE_SILENCE", 0.2),
            obsidian_vault_path: expand_home(&env_or("OBSIDIAN_VAULT_PATH", ""))
                .to_string_lossy()
                .into_owned(),
            telegram_api_base_url: env_or("TELEGRAM_API_BASE_URL", "https://api.telegram.org"),
            telegram_bot_token: env_or("TELEGRAM_BOT_TOKEN", ""),
            telegram_chat_id: env_or("TELEGRAM_CHAT_ID", ""),
            filesystem_allowed_paths: parse_filesystem_allowed_paths(&env_or(
                "FILESYSTEM_ALLOWED_PATHS",
                "",
            )),
            github_token: env_or("GITHUB_TOKEN", ""),
            clickup_api_token: env_or("CLICKUP_API_TOKEN", ""),
            wol_devices: env_or("WOL_DEVICES", ""),
            casaos_base_url: env_or("CASAOS_BASE_URL", ""),
            casaos_username: env_or("CASAOS_USERNAME", ""),
            casaos_password: env_or("CASAOS_PASSWORD", ""),
            infra_mock: env_or("LUMARD_INFRA_MOCK", "false") == "true",
        }
    }

    /// Mirrors packages/config's ensureLocalToken: reuse the env override, else
    /// reuse (and re-chmod) the existing token file, else generate a fresh one
    /// on first boot. Same file (~/.local/share/lumard/auth.token, mode 0600)
    /// the desktop reads, so the backend and desktop share the same bearer token.
    pub fn ensure_local_token(&self) -> std::io::Result<String> {
        if !self.auth_token_env.is_empty() {
            return Ok(self.auth_token_env.clone());
        }
        self.ensure_token_file(&self.local_token_path)
    }

    /// The remote listener's own secret (never the desktop's): generated on
    /// first use, kept at `remote.token` (0600). Deleting the file and
    /// restarting the Core revokes it and issues a new one.
    pub fn ensure_remote_token(&self) -> std::io::Result<String> {
        self.ensure_token_file(&self.remote_token_path)
    }

    fn ensure_token_file(&self, path: &std::path::Path) -> std::io::Result<String> {
        if let Ok(existing) = fs::read_to_string(path) {
            let trimmed = existing.trim();
            if !trimmed.is_empty() {
                fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
                return Ok(trimmed.to_string());
            }
        }

        let mut bytes = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut bytes);
        let token = hex::encode(bytes);

        fs::create_dir_all(&self.data_dir)?;
        fs::set_permissions(&self.data_dir, fs::Permissions::from_mode(0o700))?;
        fs::write(path, format!("{token}\n"))?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;

        Ok(token)
    }
}

#[cfg(test)]
impl Config {
    /// An all-empty, unconfigured Config for unit tests that only need to
    /// exercise the "integration not configured" path of a client/tool —
    /// avoids every test module re-listing every field by hand.
    pub fn test_default() -> Self {
        Config {
            host: "127.0.0.1".to_string(),
            port: 0,
            log_level: "info".to_string(),
            data_dir: PathBuf::new(),
            database_path: PathBuf::new(),
            local_token_path: PathBuf::new(),
            remote_token_path: PathBuf::new(),
            remote_addrs: Vec::new(),
            skills_dir: PathBuf::new(),
            skill_dirs: Vec::new(),
            auth_token_env: String::new(),
            llm_mode: "auto".to_string(),
            chromium_path: String::new(),
            ollama_base_url: String::new(),
            ollama_model: String::new(),
            openai_api_key: String::new(),
            openai_base_url: String::new(),
            openai_model: String::new(),
            openai_model_fast: String::new(),
            openai_model_think: String::new(),
            anthropic_api_key: String::new(),
            anthropic_base_url: String::new(),
            anthropic_model: String::new(),
            gemini_api_key: String::new(),
            gemini_base_url: String::new(),
            gemini_model: String::new(),
            spotify_client_id: String::new(),
            spotify_client_secret: String::new(),
            spotify_user_id: String::new(),
            proactive_enabled: false,
            agent_wait_minutes: 3,
            env_file_error: None,
            whisper_cpp_path: String::new(),
            whisper_model_path: String::new(),
            whisper_language: String::new(),
            tts_engine: "piper".to_string(),
            kokoro_url: String::new(),
            kokoro_voice: "pm_alex".to_string(),
            kokoro_voice_en: "am_michael".to_string(),
            kokoro_speed: 1.0,
            piper_path: String::new(),
            piper_model_path: String::new(),
            piper_model_config_path: String::new(),
            piper_model_path_en: String::new(),
            piper_model_config_path_en: String::new(),
            piper_noise_scale: 0.85,
            piper_noise_w: 1.0,
            piper_length_scale: 0.95,
            piper_sentence_silence: 0.2,
            obsidian_vault_path: String::new(),
            telegram_api_base_url: String::new(),
            telegram_bot_token: String::new(),
            telegram_chat_id: String::new(),
            filesystem_allowed_paths: Vec::new(),
            github_token: String::new(),
            clickup_api_token: String::new(),
            wol_devices: String::new(),
            casaos_base_url: String::new(),
            casaos_username: String::new(),
            casaos_password: String::new(),
            infra_mock: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_env_lines_dotenv_would_reject_without_returning_their_content() {
        let text = ":NODE_ENV=development\nLUMARD_PORT=7341\n# comentário\n\nexport TOKEN=abc\nsem igual\n1CHAVE=x\nGITHUB_TOKEN=\"ghp_x\"\n=vazio\n";
        assert_eq!(invalid_env_lines(text), vec![1, 6, 7, 9]);
        assert!(invalid_env_lines("A=1\nB=2\n").is_empty());
    }

    #[test]
    fn empty_or_blank_falls_back_to_the_home_directory() {
        let home = dirs::home_dir().unwrap();
        assert_eq!(parse_filesystem_allowed_paths(""), vec![home.clone()]);
        assert_eq!(parse_filesystem_allowed_paths("   "), vec![home]);
    }

    #[test]
    fn parses_a_colon_separated_list_and_expands_home() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let raw = format!("{}:~", root.display());
        let home = dirs::home_dir().unwrap();

        assert_eq!(parse_filesystem_allowed_paths(&raw), vec![root, home]);
    }
}
