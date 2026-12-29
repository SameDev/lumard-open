use std::time::Duration;

use futures_util::StreamExt;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;

use crate::core::CoreClient;

pub enum CoreSignal {
    Alert(String),
    /// `mute`, `unmute` or `listen`, sent by the app through the Core.
    Command(String),
    /// `en` or `pt-BR`, when the app connects or the user changes it.
    Language(String),
}

fn language_from(raw: &str) -> Option<String> {
    let event: Value = serde_json::from_str(raw).ok()?;
    if event.get("type").and_then(Value::as_str) != Some("settings.updated") {
        return None;
    }
    event
        .pointer("/payload/language")?
        .as_str()
        .map(str::to_string)
}

fn command_from(raw: &str) -> Option<String> {
    let event: Value = serde_json::from_str(raw).ok()?;
    if event.get("type").and_then(Value::as_str) != Some("voice.command") {
        return None;
    }
    event
        .get("payload")?
        .get("command")?
        .as_str()
        .map(str::to_string)
}

/// Turns a `notify.alert_user` event into the sentence to speak. Only
/// alerts are spoken — confirmations and other notifications stay visual.
pub fn alert_text(raw: &str) -> Option<String> {
    let event: Value = serde_json::from_str(raw).ok()?;
    if event.get("type").and_then(Value::as_str) != Some("system.notification") {
        return None;
    }
    let payload = event.get("payload")?;
    if payload.get("alert").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let title = payload
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let body = payload
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    match (title.is_empty(), body.is_empty()) {
        (true, true) => None,
        (false, true) => Some(title.to_string()),
        (true, false) => Some(body.to_string()),
        (false, false) => Some(format!("{title}. {body}")),
    }
}

pub fn start(core: CoreClient, alerts: mpsc::Sender<CoreSignal>) {
    tokio::spawn(async move {
        loop {
            if let Err(error) = listen(&core, &alerts).await {
                tracing::debug!(error = %error, "conexão de eventos do Core caiu; nova tentativa em 5s");
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });
}

async fn listen(core: &CoreClient, alerts: &mpsc::Sender<CoreSignal>) -> Result<(), String> {
    let mut request = core
        .events_url()
        .into_client_request()
        .map_err(|error| error.to_string())?;
    let protocol = HeaderValue::from_str(&format!("lumard-token.{}", core.token()))
        .map_err(|error| error.to_string())?;
    request
        .headers_mut()
        .insert("sec-websocket-protocol", protocol);
    let (mut socket, _) = tokio_tungstenite::connect_async(request)
        .await
        .map_err(|error| error.to_string())?;
    tracing::info!("ouvindo avisos proativos do Core");
    if let Some(language) = core.language().await {
        let _ = alerts.send(CoreSignal::Language(language)).await;
    }
    while let Some(message) = socket.next().await {
        if let Message::Text(text) = message.map_err(|error| error.to_string())? {
            if let Some(alert) = alert_text(text.as_str()) {
                let _ = alerts.send(CoreSignal::Alert(alert)).await;
            } else if let Some(command) = command_from(text.as_str()) {
                let _ = alerts.send(CoreSignal::Command(command)).await;
            } else if let Some(language) = language_from(text.as_str()) {
                let _ = alerts.send(CoreSignal::Language(language)).await;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_language_from_a_settings_change() {
        assert_eq!(
            language_from(r#"{"type":"settings.updated","payload":{"language":"en"}}"#).as_deref(),
            Some("en")
        );
        assert_eq!(
            language_from(r#"{"type":"voice.state","payload":{"language":"en"}}"#),
            None
        );
    }

    #[test]
    fn reads_commands_sent_by_the_app() {
        assert_eq!(
            command_from(r#"{"type":"voice.command","payload":{"command":"mute"}}"#).as_deref(),
            Some("mute")
        );
        assert_eq!(
            command_from(r#"{"type":"voice.state","payload":{"state":"idle"}}"#),
            None
        );
    }

    #[test]
    fn speaks_only_proactive_alerts() {
        let alert = r#"{"type":"system.notification","payload":{"alert":true,"title":"Ponto","body":"Você ainda não registrou a entrada."}}"#;
        assert_eq!(
            alert_text(alert).as_deref(),
            Some("Ponto. Você ainda não registrou a entrada.")
        );
        let confirmation = r#"{"type":"system.notification","payload":{"confirmation":true,"message":"Confirmação pendente"}}"#;
        assert_eq!(alert_text(confirmation), None);
        assert_eq!(
            alert_text(r#"{"type":"assistant.token","payload":{}}"#),
            None
        );
    }
}
