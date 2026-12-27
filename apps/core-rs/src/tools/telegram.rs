use async_trait::async_trait;
use serde_json::{json, Value};

use crate::telegram::TelegramClient;
use crate::tool_sdk::{LumardTool, RiskLevel, ToolContext, ToolOutcome};

pub struct TelegramStatusTool {
    pub client: TelegramClient,
}
pub struct TelegramUpdatesTool {
    pub client: TelegramClient,
}
pub struct TelegramSendTool {
    pub client: TelegramClient,
}

fn failure(error: crate::telegram::TelegramError, summary: &'static str) -> ToolOutcome {
    let code = if matches!(error, crate::telegram::TelegramError::NotConfigured) {
        "TELEGRAM_NOT_CONFIGURED"
    } else {
        "TELEGRAM_UNAVAILABLE"
    };
    ToolOutcome::err(code, error.to_string(), summary)
}

#[async_trait]
impl LumardTool for TelegramStatusTool {
    fn name(&self) -> &'static str {
        "telegram.status"
    }
    fn description(&self) -> &'static str {
        "Verifica se o bot do Telegram está configurado e consulta sua identidade."
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }
    fn timeout_ms(&self) -> u64 {
        10_000
    }
    async fn execute(&self, _ctx: &ToolContext, _input: Value) -> ToolOutcome {
        if !self.client.configured {
            return ToolOutcome::ok(json!({ "configured": false }), "Telegram não configurado");
        }
        match self.client.get_me().await {
            Ok(me) => ToolOutcome::ok(
                json!({ "configured": true, "bot": me }),
                "Telegram configurado",
            ),
            Err(error) => failure(error, "Telegram indisponível"),
        }
    }
}

#[async_trait]
impl LumardTool for TelegramUpdatesTool {
    fn name(&self) -> &'static str {
        "telegram.get_updates"
    }
    fn description(&self) -> &'static str {
        "Lê atualizações recentes recebidas pelo bot do Telegram; não envia mensagens."
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }
    fn timeout_ms(&self) -> u64 {
        15_000
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "offset": { "type": "integer" }, "limit": { "type": "integer", "minimum": 1, "maximum": 100 } }, "additionalProperties": false })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        match self
            .client
            .get_updates(
                input.get("offset").and_then(Value::as_i64),
                input.get("limit").and_then(Value::as_i64).unwrap_or(20),
            )
            .await
        {
            Ok(updates) => ToolOutcome::ok(
                json!({ "updates": updates }),
                "Atualizações do Telegram lidas",
            ),
            Err(error) => failure(error, "Leitura do Telegram falhou"),
        }
    }
}

#[async_trait]
impl LumardTool for TelegramSendTool {
    fn name(&self) -> &'static str {
        "telegram.send_message"
    }
    fn description(&self) -> &'static str {
        "Envia uma mensagem para um chat do Telegram; exige confirmação."
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }
    fn timeout_ms(&self) -> u64 {
        15_000
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "chatId": { "type": "string", "maxLength": 120 }, "text": { "type": "string", "minLength": 1, "maxLength": 4096 } }, "required": ["text"], "additionalProperties": false })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let chat_id = input
            .get("chatId")
            .and_then(Value::as_str)
            .filter(|v| !v.trim().is_empty())
            .unwrap_or(&self.client.chat_id);
        let text = input
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if chat_id.is_empty() || text.is_empty() || text.chars().count() > 4096 {
            return ToolOutcome::err(
                "INVALID_TOOL_INPUT",
                "chatId e text são obrigatórios.",
                "Mensagem inválida",
            );
        }
        match self.client.send_message(chat_id, text).await {
            Ok(message) => ToolOutcome::ok(
                json!({ "message": message, "chatId": chat_id }),
                "Mensagem enviada no Telegram",
            ),
            Err(error) => failure(error, "Envio do Telegram falhou"),
        }
    }
}
