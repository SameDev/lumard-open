use lumard_language::{tr, trf};
use std::time::Duration;

use futures_util::StreamExt;
use tokio::sync::mpsc::UnboundedSender;

use reqwest::Client;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnResult {
    pub reply: String,
    #[serde(default)]
    pub confirmations: Vec<Value>,
}

/// How a streamed turn ended: the full reply, the confirmations the agent
/// parked, and whether the sentences already sent carried the whole reply.
#[derive(Debug)]
pub struct StreamedTurn {
    pub result: TurnResult,
    pub streamed: bool,
}

pub struct SpokenAudio {
    pub bytes: Vec<u8>,
    pub extension: &'static str,
}

#[derive(Clone)]
pub struct CoreClient {
    base_url: String,
    token: String,
    http: Client,
}

impl CoreClient {
    pub fn new(base_url: String, token: String) -> Self {
        Self {
            base_url,
            token,
            http: Client::builder()
                .connect_timeout(Duration::from_secs(3))
                .build()
                .unwrap_or_else(|_| Client::new()),
        }
    }

    pub fn events_url(&self) -> String {
        format!("{}/v1/events", self.base_url.replacen("http", "ws", 1))
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    async fn error_text(response: reqwest::Response) -> String {
        let status = response.status();
        let body: Value = response.json().await.unwrap_or(Value::Null);
        body.get("message")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| trf!("Core respondeu {status}", "Core answered {status}"))
    }

    /// The language chosen in the app; `None` while the Core is starting.
    pub async fn language(&self) -> Option<String> {
        let settings: Value = self
            .http
            .get(format!("{}/v1/settings", self.base_url))
            .bearer_auth(&self.token)
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .ok()?
            .json()
            .await
            .ok()?;
        settings
            .pointer("/preferences/language")?
            .as_str()
            .map(str::to_string)
    }

    pub async fn transcribe(&self, wav: Vec<u8>) -> Result<String, String> {
        let response = self
            .http
            .post(format!("{}/v1/voice/transcribe", self.base_url))
            .bearer_auth(&self.token)
            .header("content-type", "audio/wav")
            .timeout(Duration::from_secs(45))
            .body(wav)
            .send()
            .await
            .map_err(|error| error.to_string())?;
        if !response.status().is_success() {
            return Err(Self::error_text(response).await);
        }
        let body: Value = response.json().await.map_err(|error| error.to_string())?;
        Ok(body
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string())
    }

    pub async fn turn(&self, text: &str) -> Result<TurnResult, String> {
        let response = self
            .http
            .post(format!("{}/v1/voice/turn", self.base_url))
            .bearer_auth(&self.token)
            .timeout(Duration::from_secs(150))
            .json(&json!({ "text": text }))
            .send()
            .await
            .map_err(|error| error.to_string())?;
        if !response.status().is_success() {
            return Err(Self::error_text(response).await);
        }
        response.json().await.map_err(|error| error.to_string())
    }

    /// Like `turn`, but hands each finished sentence to `sentences` while the
    /// model is still writing, so the caller can start speaking at once.
    pub async fn turn_stream(
        &self,
        text: &str,
        sentences: UnboundedSender<String>,
    ) -> Result<StreamedTurn, String> {
        let response = self
            .http
            .post(format!("{}/v1/voice/turn/stream", self.base_url))
            .bearer_auth(&self.token)
            .timeout(Duration::from_secs(150))
            .json(&json!({ "text": text }))
            .send()
            .await
            .map_err(|error| error.to_string())?;
        if !response.status().is_success() {
            return Err(Self::error_text(response).await);
        }
        let mut stream = response.bytes_stream();
        let mut buffer: Vec<u8> = Vec::new();
        while let Some(bytes) = stream.next().await {
            buffer.extend_from_slice(&bytes.map_err(|error| error.to_string())?);
            for line in drain_lines(&mut buffer) {
                match parse_turn_line(&line) {
                    Some(TurnLine::Sentence(text)) => {
                        let _ = sentences.send(text);
                    }
                    Some(TurnLine::Done(done)) => return Ok(done),
                    None => {}
                }
            }
        }
        Err(tr(
            "o núcleo encerrou a resposta antes do fim",
            "the core closed the answer before the end",
        )
        .to_string())
    }

    pub async fn cancel_turn(&self) {
        let result = self
            .http
            .post(format!("{}/v1/voice/cancel", self.base_url))
            .bearer_auth(&self.token)
            .timeout(Duration::from_secs(3))
            .send()
            .await;
        if let Err(error) = result {
            tracing::debug!(error = %error, "não consegui cancelar o pedido no núcleo");
        }
    }

    pub async fn speak(&self, text: &str) -> Result<SpokenAudio, String> {
        let text: String = text.chars().take(4_000).collect();
        let response = self
            .http
            .post(format!("{}/v1/voice/speak", self.base_url))
            .bearer_auth(&self.token)
            .timeout(Duration::from_secs(40))
            .json(&json!({ "text": text }))
            .send()
            .await
            .map_err(|error| error.to_string())?;
        if !response.status().is_success() {
            return Err(Self::error_text(response).await);
        }
        let extension = match response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
        {
            Some("audio/ogg") => "ogg",
            _ => "wav",
        };
        let bytes = response
            .bytes()
            .await
            .map_err(|error| error.to_string())?
            .to_vec();
        Ok(SpokenAudio { bytes, extension })
    }

    /// Fire-and-forget: a dropped level only skips one bar on the screen.
    pub async fn publish_level(&self, level: f32) {
        let _ = self
            .http
            .post(format!("{}/v1/voice/level", self.base_url))
            .bearer_auth(&self.token)
            .timeout(Duration::from_secs(2))
            .json(&json!({ "level": level }))
            .send()
            .await;
    }

    pub async fn publish_state(&self, state: &str, caption: Option<&str>, follow_up: bool) {
        let result = self
            .http
            .post(format!("{}/v1/voice/state", self.base_url))
            .bearer_auth(&self.token)
            .timeout(Duration::from_secs(3))
            .json(&json!({ "state": state, "caption": caption, "followUp": follow_up }))
            .send()
            .await;
        if let Err(error) = result {
            tracing::debug!(error = %error, "não consegui publicar o estado da voz");
        }
    }
}

enum TurnLine {
    Sentence(String),
    Done(StreamedTurn),
}

fn drain_lines(buffer: &mut Vec<u8>) -> Vec<String> {
    let mut lines = Vec::new();
    while let Some(end) = buffer.iter().position(|byte| *byte == b'\n') {
        let line: Vec<u8> = buffer.drain(..=end).collect();
        let line = String::from_utf8_lossy(&line).trim().to_string();
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines
}

fn parse_turn_line(line: &str) -> Option<TurnLine> {
    let value: Value = serde_json::from_str(line).ok()?;
    match value.get("type").and_then(Value::as_str)? {
        "sentence" => Some(TurnLine::Sentence(value.get("text")?.as_str()?.to_string())),
        "done" => Some(TurnLine::Done(StreamedTurn {
            streamed: value
                .get("streamed")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            result: TurnResult {
                reply: value.get("reply")?.as_str()?.to_string(),
                confirmations: value
                    .get("confirmations")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default(),
            },
        })),
        _ => None,
    }
}

/// What lumard-ear should say aloud for a turn: the reply, plus an explicit
/// pointer when the agent parked a write action in the confirmation engine —
/// voice never confirms anything itself.
pub fn confirmation_notice(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some(
            tr(
                "Essa ação está esperando sua confirmação na tela ou no Telegram.",
                "That action is waiting for your confirmation on the screen or on Telegram.",
            )
            .to_string(),
        ),
        count => Some(trf!(
            "{count} ações estão esperando sua confirmação na tela ou no Telegram.",
            "{count} actions are waiting for your confirmation on the screen or on Telegram."
        )),
    }
}

pub fn spoken_reply(result: &TurnResult) -> String {
    match confirmation_notice(result.confirmations.len()) {
        None => result.reply.clone(),
        Some(notice) => format!("{} {notice}", result.reply),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_to_pending_confirmations() {
        let result = TurnResult {
            reply: "Vou bater o ponto.".to_string(),
            confirmations: vec![json!({ "id": "c1" })],
        };
        assert!(spoken_reply(&result).ends_with("confirmação na tela ou no Telegram."));
        let plain = TurnResult {
            reply: "São três horas.".to_string(),
            confirmations: Vec::new(),
        };
        assert_eq!(spoken_reply(&plain), "São três horas.");
    }

    #[test]
    fn derives_the_websocket_url() {
        let client = CoreClient::new("http://127.0.0.1:7341".to_string(), "t".to_string());
        assert_eq!(client.events_url(), "ws://127.0.0.1:7341/v1/events");
    }

    #[test]
    fn parses_the_streamed_turn_lines() {
        assert!(matches!(
            parse_turn_line(r#"{"type":"sentence","text":"Oi, Ana."}"#),
            Some(TurnLine::Sentence(text)) if text == "Oi, Ana."
        ));
        let Some(TurnLine::Done(done)) = parse_turn_line(
            r#"{"type":"done","reply":"Oi.","confirmations":[{"id":"c1"}],"completed":true,"streamed":true}"#,
        ) else {
            panic!("expected a done line");
        };
        assert!(done.streamed);
        assert_eq!(done.result.reply, "Oi.");
        assert_eq!(done.result.confirmations.len(), 1);
        assert!(parse_turn_line("não é json").is_none());
        assert!(parse_turn_line(r#"{"type":"outro"}"#).is_none());
    }

    #[test]
    fn splits_lines_across_network_chunks() {
        let mut buffer = b"{\"type\":\"sen".to_vec();
        assert!(drain_lines(&mut buffer).is_empty());
        buffer.extend_from_slice(b"tence\",\"text\":\"a\"}\n\n{\"type\":\"done\"");
        assert_eq!(
            drain_lines(&mut buffer),
            vec![r#"{"type":"sentence","text":"a"}"#]
        );
        assert_eq!(buffer, b"{\"type\":\"done\"".to_vec());
    }

    #[test]
    fn words_the_confirmation_notice_by_count() {
        assert_eq!(confirmation_notice(0), None);
        assert!(confirmation_notice(1)
            .expect("one")
            .starts_with("Essa ação"));
        assert!(confirmation_notice(3).expect("many").starts_with("3 ações"));
    }
}
