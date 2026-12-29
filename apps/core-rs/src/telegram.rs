use lumard_language::tr;
use reqwest::Client;
use serde_json::{json, Value};
use thiserror::Error;

use crate::config::Config;

#[derive(Debug, Error)]
pub enum TelegramError {
    #[error("TELEGRAM_NOT_CONFIGURED")]
    NotConfigured,
    #[error("{text}: {0}", text = tr("Telegram API respondeu com erro", "Telegram API answered with an error"))]
    Api(String),
    #[error("{}", tr("Telegram API indisponível", "Telegram API unavailable"))]
    Request(#[from] reqwest::Error),
    #[error(
        "{}",
        tr(
            "arquivo do Telegram excede o limite de 20 MB",
            "the Telegram file is over the 20 MB limit"
        )
    )]
    FileTooLarge,
    #[error(
        "{}",
        tr(
            "resposta de arquivo inválida do Telegram",
            "invalid file response from Telegram"
        )
    )]
    InvalidFile,
}

#[derive(Clone)]
pub struct TelegramClient {
    pub configured: bool,
    pub chat_id: String,
    base_url: String,
    token: String,
    client: Client,
}

impl TelegramClient {
    pub fn from_config(config: &Config) -> Self {
        Self {
            configured: !config.telegram_bot_token.is_empty(),
            chat_id: config.telegram_chat_id.clone(),
            base_url: config
                .telegram_api_base_url
                .trim_end_matches('/')
                .to_string(),
            token: config.telegram_bot_token.clone(),
            client: Client::builder()
                .timeout(std::time::Duration::from_secs(35))
                .build()
                .unwrap_or_default(),
        }
    }

    async fn call(&self, method: &str, body: Value) -> Result<Value, TelegramError> {
        if !self.configured {
            return Err(TelegramError::NotConfigured);
        }
        let response = self
            .client
            .post(format!("{}/bot{}/{}", self.base_url, self.token, method))
            .json(&body)
            .send()
            .await?;
        let status = response.status();
        let value: Value = response.json().await?;
        if !status.is_success() || value.get("ok").and_then(Value::as_bool) != Some(true) {
            return Err(TelegramError::Api(
                value
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or(tr("resposta inválida", "invalid answer"))
                    .to_string(),
            ));
        }
        Ok(value.get("result").cloned().unwrap_or(Value::Null))
    }

    pub async fn get_me(&self) -> Result<Value, TelegramError> {
        self.call("getMe", json!({})).await
    }
    pub async fn get_updates(
        &self,
        offset: Option<i64>,
        limit: i64,
    ) -> Result<Value, TelegramError> {
        self.get_updates_with_timeout(offset, limit, 0).await
    }
    pub async fn get_updates_with_timeout(
        &self,
        offset: Option<i64>,
        limit: i64,
        timeout: i64,
    ) -> Result<Value, TelegramError> {
        self.call("getUpdates", json!({ "offset": offset, "limit": limit.clamp(1, 100), "timeout": timeout.clamp(0, 50), "allowed_updates": ["message", "callback_query"] })).await
    }
    pub async fn send_message(&self, chat_id: &str, text: &str) -> Result<Value, TelegramError> {
        let html = markdown_to_telegram_html(text);
        self.send_message_html(chat_id, &html).await
    }

    pub async fn send_message_html(
        &self,
        chat_id: &str,
        html: &str,
    ) -> Result<Value, TelegramError> {
        self.call(
            "sendMessage",
            json!({ "chat_id": chat_id, "text": html, "parse_mode": "HTML", "disable_web_page_preview": true }),
        )
        .await
    }

    pub async fn send_message_with_buttons(
        &self,
        chat_id: &str,
        html: &str,
        buttons: &[(&str, String)],
    ) -> Result<Value, TelegramError> {
        let row: Vec<Value> = buttons
            .iter()
            .map(|(label, data)| json!({ "text": label, "callback_data": data }))
            .collect();
        self.call(
            "sendMessage",
            json!({ "chat_id": chat_id, "text": html, "parse_mode": "HTML", "disable_web_page_preview": true, "reply_markup": { "inline_keyboard": [row] } }),
        )
        .await
    }

    /// No `reply_markup` in the body also drops the message's buttons.
    pub async fn edit_message_html(
        &self,
        chat_id: &str,
        message_id: i64,
        html: &str,
    ) -> Result<Value, TelegramError> {
        self.call(
            "editMessageText",
            json!({ "chat_id": chat_id, "message_id": message_id, "text": html, "parse_mode": "HTML", "disable_web_page_preview": true }),
        )
        .await
    }

    pub async fn answer_callback(
        &self,
        callback_id: &str,
        text: &str,
    ) -> Result<Value, TelegramError> {
        self.call(
            "answerCallbackQuery",
            json!({ "callback_query_id": callback_id, "text": text }),
        )
        .await
    }

    /// Bots may only use Telegram's fixed reaction set (👀 👍 👎 …); `None` clears it.
    pub async fn set_reaction(
        &self,
        chat_id: &str,
        message_id: i64,
        emoji: Option<&str>,
    ) -> Result<Value, TelegramError> {
        let reaction: Vec<Value> = emoji
            .map(|emoji| json!({ "type": "emoji", "emoji": emoji }))
            .into_iter()
            .collect();
        self.call(
            "setMessageReaction",
            json!({ "chat_id": chat_id, "message_id": message_id, "reaction": reaction }),
        )
        .await
    }

    pub async fn send_chat_action(
        &self,
        chat_id: &str,
        action: &str,
    ) -> Result<Value, TelegramError> {
        self.call(
            "sendChatAction",
            json!({ "chat_id": chat_id, "action": action }),
        )
        .await
    }

    pub async fn set_commands(&self, commands: &[(&str, &str)]) -> Result<Value, TelegramError> {
        let commands: Vec<Value> = commands
            .iter()
            .map(|(command, description)| json!({ "command": command, "description": description }))
            .collect();
        self.call("setMyCommands", json!({ "commands": commands }))
            .await
    }

    pub async fn get_file(&self, file_id: &str) -> Result<String, TelegramError> {
        if file_id.trim().is_empty() || file_id.len() > 512 {
            return Err(TelegramError::InvalidFile);
        }
        let result = self.call("getFile", json!({ "file_id": file_id })).await?;
        result
            .get("file_path")
            .and_then(Value::as_str)
            .filter(|path| !path.is_empty() && path.len() <= 1_000)
            .map(str::to_string)
            .ok_or(TelegramError::InvalidFile)
    }

    pub async fn download_file(&self, file_path: &str) -> Result<Vec<u8>, TelegramError> {
        if file_path.is_empty() || file_path.len() > 1_000 || file_path.contains("..") {
            return Err(TelegramError::InvalidFile);
        }
        let response = self
            .client
            .get(format!(
                "{}/file/bot{}/{}",
                self.base_url, self.token, file_path
            ))
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(TelegramError::Api(response.text().await.unwrap_or_else(
                |_| tr("download falhou", "download failed").to_string(),
            )));
        }
        let bytes = response.bytes().await?;
        if bytes.len() > 20_000_000 {
            return Err(TelegramError::FileTooLarge);
        }
        Ok(bytes.to_vec())
    }
}

pub fn markdown_to_telegram_html(input: &str) -> String {
    let mut output = String::new();
    let mut in_code_block = false;

    for line in input.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            if in_code_block {
                output.push_str("</pre>\n");
            } else {
                output.push_str("<pre>");
            }
            in_code_block = !in_code_block;
            continue;
        }

        if in_code_block {
            output.push_str(&escape_html(line));
            output.push('\n');
            continue;
        }

        let heading = trimmed
            .strip_prefix("### ")
            .or_else(|| trimmed.strip_prefix("## "))
            .or_else(|| trimmed.strip_prefix("# "));
        if let Some(heading) = heading {
            output.push_str("<b>");
            output.push_str(&format_inline(heading));
            output.push_str("</b>\n");
        } else {
            output.push_str(&format_inline(line));
            output.push('\n');
        }
    }

    if !input.ends_with('\n') {
        output.pop();
    }
    if in_code_block {
        output.push_str("</pre>");
    }
    output
}

fn format_inline(input: &str) -> String {
    let mut output = String::new();
    let chars: Vec<char> = input.chars().collect();
    let mut index = 0;

    while index < chars.len() {
        if chars[index] == '`' {
            if let Some(end) = find_marker(&chars, index + 1, "`") {
                output.push_str("<code>");
                output.push_str(&escape_html(
                    &chars[index + 1..end].iter().collect::<String>(),
                ));
                output.push_str("</code>");
                index = end + 1;
                continue;
            }
        }

        let marker = if index + 1 < chars.len() && chars[index] == '*' && chars[index + 1] == '*' {
            Some(("**", "<b>", "</b>", 2))
        } else if index + 1 < chars.len() && chars[index] == '_' && chars[index + 1] == '_' {
            Some(("__", "<b>", "</b>", 2))
        } else if index + 1 < chars.len() && chars[index] == '~' && chars[index + 1] == '~' {
            Some(("~~", "<s>", "</s>", 2))
        } else if chars[index] == '*' {
            Some(("*", "<i>", "</i>", 1))
        } else if chars[index] == '_' {
            Some(("_", "<i>", "</i>", 1))
        } else {
            None
        };

        if let Some((marker, open, close, width)) = marker {
            if let Some(end) = find_marker(&chars, index + width, marker) {
                output.push_str(open);
                output.push_str(&format_inline(
                    &chars[index + width..end].iter().collect::<String>(),
                ));
                output.push_str(close);
                index = end + width;
                continue;
            }
        }

        if chars[index] == '[' {
            if let Some(close_label) = find_marker(&chars, index + 1, "]") {
                if close_label + 1 < chars.len() && chars[close_label + 1] == '(' {
                    if let Some(close_url) = find_marker(&chars, close_label + 2, ")") {
                        let label = format_inline(
                            &chars[index + 1..close_label].iter().collect::<String>(),
                        );
                        let url = escape_html_attribute(
                            &chars[close_label + 2..close_url].iter().collect::<String>(),
                        );
                        output.push_str(&format!("<a href=\"{url}\">{label}</a>"));
                        index = close_url + 1;
                        continue;
                    }
                }
            }
        }

        output.push_str(&escape_html(&chars[index].to_string()));
        index += 1;
    }

    output
}

fn find_marker(chars: &[char], start: usize, marker: &str) -> Option<usize> {
    let marker: Vec<char> = marker.chars().collect();
    chars[start..]
        .windows(marker.len())
        .position(|window| window == marker)
        .map(|position| start + position)
}

pub fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn escape_html_attribute(value: &str) -> String {
    escape_html(value).replace('"', "&quot;")
}
