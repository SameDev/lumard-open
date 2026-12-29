use lumard_language::{tr, trf};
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
const MAX_ESSENTIAL_PER_HOUR: usize = 12;
const RATE_WINDOW: Duration = Duration::from_secs(3600);

/// How an alert reaches the user, from the `delivery` input. `Essential` has
/// its own hourly quota, so ordinary alerts can never starve reminders or an
/// agent waiting for an answer; only the Core's own callers may use it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Delivery {
    Now,
    Essential,
    Digest,
}

impl Delivery {
    fn from_input(input: &Value) -> Self {
        match input.get("delivery").and_then(Value::as_str) {
            Some("essential") => Delivery::Essential,
            Some("digest") => Delivery::Digest,
            _ => Delivery::Now,
        }
    }
}

/// Keeps a model-made call out of the essential quota.
pub(crate) fn drop_reserved_delivery(input: &mut Value) {
    if Delivery::from_input(input) == Delivery::Essential {
        input["delivery"] = json!("now");
    }
}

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
    recent_essential: Arc<Mutex<VecDeque<Instant>>>,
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
            recent_essential: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    fn allow_call(&self, essential: bool) -> bool {
        let (recent, limit) = if essential {
            (&self.recent_essential, MAX_ESSENTIAL_PER_HOUR)
        } else {
            (&self.recent_calls, MAX_ALERTS_PER_HOUR)
        };
        let mut calls = recent.lock().expect("notify rate limiter mutex poisoned");
        let now = Instant::now();
        while calls
            .front()
            .is_some_and(|first| now.duration_since(*first) > RATE_WINDOW)
        {
            calls.pop_front();
        }
        if calls.len() >= limit {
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
        tr("Avisa o usuário diretamente (notificação no desktop e, se configurado, Telegram) quando algo é importante e vale a pena interromper. Use só quando realmente valer a pena — não chame se não houver nada relevante. O que é informativo e pode esperar (notícias, novidades) vai com delivery=digest e sai no próximo resumo do dia.", "Alerts the user directly (desktop notification and, if configured, Telegram) when something is important and worth interrupting. Use it only when it is really worth it — do not call it if there is nothing relevant. What is informative and can wait (news, updates) goes with delivery=digest and comes out in the next daily summary.")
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
        json!({ "type": "object", "properties": { "title": { "type": "string", "minLength": 1, "maxLength": 120 }, "message": { "type": "string", "minLength": 1, "maxLength": 1000 }, "delivery": { "type": "string", "enum": ["now", "digest"], "description": tr("now (padrão) interrompe agora; digest junta no próximo resumo do dia.", "now (default) interrupts now; digest adds it to the next daily summary.") } }, "required": ["title", "message"], "additionalProperties": false })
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
                tr(
                    "title e message são obrigatórios.",
                    "title and message are required.",
                ),
                tr("Entrada inválida", "Invalid input"),
            );
        }
        let delivery = Delivery::from_input(&input);
        if delivery == Delivery::Digest {
            if let Err(error) = crate::digest::push(&self.db, &title, &message) {
                return ToolOutcome::err(
                    "NOTIFY_QUEUE_FAILED",
                    trf!(
                        "Não consegui guardar o aviso para o resumo: {error}",
                        "I could not keep the alert for the summary: {error}"
                    ),
                    tr("Falha ao guardar o aviso", "Failed to keep the alert"),
                );
            }
            record_event(
                &self.db,
                &self.bus,
                LumardEvent::new(
                    "notification.queued",
                    None,
                    json!({ "title": title, "body": message }),
                ),
            );
            return ToolOutcome::ok(
                json!({ "title": title, "queued": true }),
                trf!(
                    "Guardado para o próximo resumo: {title}",
                    "Kept for the next summary: {title}"
                ),
            );
        }
        if !self.allow_call(delivery == Delivery::Essential) {
            return ToolOutcome::err(
                "NOTIFY_RATE_LIMITED",
                tr("Limite de avisos proativos por hora atingido; aguarde antes de avisar de novo.", "Hourly limit of proactive alerts reached; wait before alerting again."),
                tr("Limite de avisos atingido", "Alert limit reached"),
            );
        }

        let mut payload = json!({ "message": format!("{title}: {message}"), "alert": true, "title": title, "body": message });
        if let Some(items) = input.get("items") {
            payload["items"] = items.clone();
        }
        record_event(
            &self.db,
            &self.bus,
            LumardEvent::new("system.notification", None, payload),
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
            trf!("O usuário avisado: {title}", "User alerted: {title}"),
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

    #[tokio::test]
    async fn essential_alerts_survive_an_exhausted_ordinary_quota() {
        let tool = test_tool();
        for _ in 0..=MAX_ALERTS_PER_HOUR {
            tool.execute(&ctx(), json!({ "title": "t", "message": "m" }))
                .await;
        }
        let essential = json!({ "title": "Lembrete", "message": "m", "delivery": "essential" });
        for _ in 0..MAX_ESSENTIAL_PER_HOUR {
            let outcome = tool.execute(&ctx(), essential.clone()).await;
            assert!(matches!(outcome, ToolOutcome::Ok { .. }));
        }
        let outcome = tool.execute(&ctx(), essential).await;
        assert!(matches!(outcome, ToolOutcome::Err { .. }));
    }

    #[test]
    fn a_model_call_cannot_claim_the_essential_quota() {
        let mut input = json!({ "title": "t", "message": "m", "delivery": "essential" });
        drop_reserved_delivery(&mut input);
        assert_eq!(input["delivery"], "now");
        let mut input = json!({ "title": "t", "message": "m", "delivery": "digest" });
        drop_reserved_delivery(&mut input);
        assert_eq!(input["delivery"], "digest");
    }
}
