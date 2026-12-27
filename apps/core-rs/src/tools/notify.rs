use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::events::bus::{EventBus, LumardEvent};
use crate::server::record_event;
use crate::telegram::TelegramClient;
use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};

const MAX_ALERTS_PER_HOUR: usize = 6;
const RATE_WINDOW: Duration = Duration::from_secs(3600);

/// Lets the agent reach the user directly — a desktop toast always, plus a
/// Telegram push when configured — instead of surfacing something important
/// only if he happens to be looking at a chat right now. This is the one
/// tool a proactive/scheduled routine run is expected to call when (and
/// only when) it decides something is worth interrupting for.
///
/// Deliberately `RiskLevel::Read`, not `write`: it has a real side effect
/// (the user gets pinged), but it doesn't mutate anything Lumard manages and
/// there's no one present to run it through the confirmation engine — the
/// scheduler that calls this runs unattended. The rate limit below is the
/// actual safety net.
pub struct AlertUserTool {
    pub telegram: TelegramClient,
    pub db: Arc<Mutex<rusqlite::Connection>>,
    pub bus: EventBus,
    recent_calls: Arc<Mutex<VecDeque<Instant>>>,
}

impl AlertUserTool {
    pub fn new(
        telegram: TelegramClient,
        db: Arc<Mutex<rusqlite::Connection>>,
        bus: EventBus,
    ) -> Self {
        Self {
            telegram,
            db,
            bus,
            recent_calls: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    fn allow_call(&self) -> bool {
        let mut calls = self
            .recent_calls
            .lock()
            .expect("notify rate limiter mutex poisoned");
        let now = Instant::now();
        while calls
            .front()
            .is_some_and(|first| now.duration_since(*first) > RATE_WINDOW)
        {
            calls.pop_front();
        }
        if calls.len() >= MAX_ALERTS_PER_HOUR {
            false
        } else {
            calls.push_back(now);
            true
        }
    }
}

#[async_trait]
impl LumardTool for AlertUserTool {
    fn name(&self) -> &'static str {
        "notify.alert_user"
    }
    fn description(&self) -> &'static str {
        "Avisa o usuário diretamente (notificação no desktop e, se configurado, Telegram) quando algo é importante e vale a pena interromper. Use só quando realmente valer a pena — não chame se não houver nada relevante."
    }
    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }
    fn timeout_ms(&self) -> u64 {
        10_000
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "title": { "type": "string", "minLength": 1, "maxLength": 120 }, "message": { "type": "string", "minLength": 1, "maxLength": 1000 } }, "required": ["title", "message"], "additionalProperties": false })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let title = input
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let message = input
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if title.is_empty() || message.is_empty() {
            return ToolOutcome::err(
                "INVALID_TOOL_INPUT",
                "title e message são obrigatórios.",
                "Entrada inválida",
            );
        }
        if !self.allow_call() {
            return ToolOutcome::err(
                "NOTIFY_RATE_LIMITED",
                "Limite de avisos proativos por hora atingido; aguarde antes de avisar de novo.",
                "Limite de avisos atingido",
            );
        }

        record_event(
            &self.db,
            &self.bus,
            LumardEvent::new(
                "system.notification",
                None,
                json!({ "message": format!("{title}: {message}"), "alert": true, "title": title, "body": message }),
            ),
        );

        let telegram_notified = if self.telegram.configured {
            self.telegram
                .send_message(&self.telegram.chat_id, &format!("*{title}*\n{message}"))
                .await
                .is_ok()
        } else {
            false
        };

        ToolOutcome::ok(
            json!({ "title": title, "desktopNotified": true, "telegramNotified": telegram_notified }),
            format!("O usuário avisado: {title}"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::db;

    fn test_tool() -> AlertUserTool {
        let dir = tempfile::tempdir().expect("tempdir");
        let conn = db::open(&dir.path().join("lumard.db")).expect("open db");
        std::mem::forget(dir);
        AlertUserTool::new(
            TelegramClient::from_config(&Config::test_default()),
            Arc::new(Mutex::new(conn)),
            EventBus::new(),
        )
    }

    fn ctx() -> ToolContext {
        ToolContext {
            correlation_id: "test".to_string(),
            local_control: false,
            tainted: false,
        }
    }

    #[tokio::test]
    async fn rejects_empty_title_or_message() {
        let tool = test_tool();
        let outcome = tool
            .execute(&ctx(), json!({ "title": "", "message": "x" }))
            .await;
        let ToolOutcome::Err { code, .. } = outcome else {
            panic!("expected an error outcome");
        };
        assert_eq!(code, "INVALID_TOOL_INPUT");
    }

    #[tokio::test]
    async fn reports_no_telegram_push_when_not_configured() {
        let tool = test_tool();
        let outcome = tool
            .execute(
                &ctx(),
                json!({ "title": "Prazo", "message": "Tarefa X vence hoje" }),
            )
            .await;
        let ToolOutcome::Ok { data, .. } = outcome else {
            panic!("expected an ok outcome");
        };
        assert_eq!(data["desktopNotified"], true);
        assert_eq!(data["telegramNotified"], false);
    }

    #[tokio::test]
    async fn stops_after_the_hourly_limit() {
        let tool = test_tool();
        for _ in 0..MAX_ALERTS_PER_HOUR {
            let outcome = tool
                .execute(&ctx(), json!({ "title": "t", "message": "m" }))
                .await;
            assert!(matches!(outcome, ToolOutcome::Ok { .. }));
        }
        let outcome = tool
            .execute(&ctx(), json!({ "title": "t", "message": "m" }))
            .await;
        let ToolOutcome::Err { code, .. } = outcome else {
            panic!("expected the rate limit to kick in");
        };
        assert_eq!(code, "NOTIFY_RATE_LIMITED");
    }
}
