use axum::extract::State;
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::events::bus::LumardEvent;
use crate::util::now;

use super::error::ApiError;
use super::SharedState;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UiTheme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub enum UiLanguage {
    #[serde(rename = "en")]
    En,
    #[default]
    #[serde(rename = "pt-BR")]
    PtBr,
}

/// A fresh install speaks English. Preferences saved before the setting
/// existed belong to someone already using Lumard in Portuguese, which is what
/// `UiLanguage::default` fills in for them.
const FRESH_INSTALL_LANGUAGE: UiLanguage = UiLanguage::En;

/// Makes every reply, error and notification of this process follow the saved
/// preference.
pub fn apply_saved_language(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    // A row without the field predates the English version.
    UiLanguage::default().apply();
    let saved: Option<String> = conn
        .query_row(
            "SELECT value_json FROM settings WHERE key = 'ui.preferences'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    let language = saved.map_or(FRESH_INSTALL_LANGUAGE, |json_text| {
        serde_json::from_str::<UiPreferences>(&json_text)
            .map_or(UiLanguage::default(), |preferences| preferences.language)
    });
    language.apply();
    Ok(())
}

impl UiLanguage {
    /// A client that does not send the language must not change it.
    fn current() -> Self {
        if lumard_language::is_english() {
            UiLanguage::En
        } else {
            UiLanguage::PtBr
        }
    }

    fn code(self) -> &'static str {
        match self {
            UiLanguage::En => "en",
            UiLanguage::PtBr => "pt-BR",
        }
    }

    fn apply(self) {
        lumard_language::set_code(self.code());
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiPreferences {
    pub default_mode: String,
    pub voice_replies: bool,
    #[serde(default)]
    pub local_control: bool,
    #[serde(default)]
    pub system_notifications: bool,
    #[serde(default)]
    pub theme: UiTheme,
    #[serde(default = "UiLanguage::current")]
    pub language: UiLanguage,
}

/// Reads the `ui.preferences` row from the generic `settings` KV table,
/// falling back to config-derived defaults
/// (and to those same defaults if the stored JSON fails to parse/validate).
fn get_ui_preferences(state: &SharedState) -> Result<UiPreferences, ApiError> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let value_json: Option<String> = conn
        .query_row(
            "SELECT value_json FROM settings WHERE key = 'ui.preferences'",
            [],
            |row| row.get(0),
        )
        .optional()?;

    let default = UiPreferences {
        default_mode: state.config.llm_mode.clone(),
        voice_replies: false,
        local_control: false,
        system_notifications: false,
        theme: UiTheme::default(),
        language: if value_json.is_some() {
            UiLanguage::default()
        } else {
            FRESH_INSTALL_LANGUAGE
        },
    };

    Ok(match value_json {
        Some(json_text) => serde_json::from_str(&json_text).unwrap_or(default),
        None => default,
    })
}

fn save_ui_preferences(state: &SharedState, preferences: &UiPreferences) -> Result<(), ApiError> {
    let value_json = serde_json::to_string(preferences).expect("UiPreferences always serializes");
    let conn = state.db.lock().expect("db mutex poisoned");
    conn.execute(
        "INSERT INTO settings (key, value_json, sensitivity, updated_at) VALUES ('ui.preferences', ?1, 'normal', ?2)
         ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
        params![value_json, now()],
    )?;
    Ok(())
}

pub async fn get_settings(
    State(state): State<SharedState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let preferences = get_ui_preferences(&state)?;
    Ok(Json(json!({
        "preferences": preferences,
        "internetSearchConfigured": state.browser.configured,
        "envFileError": state.config.env_file_error,
    })))
}

pub async fn update_settings(
    State(state): State<SharedState>,
    Json(preferences): Json<UiPreferences>,
) -> Result<Json<serde_json::Value>, ApiError> {
    save_ui_preferences(&state, &preferences)?;
    preferences.language.apply();
    state.bus.publish(LumardEvent::new(
        "settings.updated",
        None,
        json!({ "language": preferences.language }),
    ));
    if !preferences.local_control {
        state.terminals.close_all();
    }
    Ok(Json(json!({
        "preferences": preferences,
        "internetSearchConfigured": state.browser.configured,
    })))
}
