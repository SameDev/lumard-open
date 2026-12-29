use crate::llm::LlmMessage;
use lumard_language::{tr, trf};

pub(super) fn local_day_start_utc(now: chrono::DateTime<chrono::Local>) -> String {
    now.date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|midnight| midnight.and_local_timezone(chrono::Local).earliest())
        .map(|midnight| midnight.with_timezone(&chrono::Utc).to_rfc3339())
        .unwrap_or_else(|| now.with_timezone(&chrono::Utc).to_rfc3339())
}

/// Without this the model answers "que dia é hoje?" from its training
/// cutoff — and routines that say "hoje" would query the wrong day. It rides
/// on the latest user message (never stored) instead of the system prompt so
/// the prompt prefix stays byte-identical between turns and a local model
/// can reuse its prompt cache rather than re-reading thousands of tokens.
pub(super) fn stamp_current_time(
    messages: &mut [LlmMessage],
    now: chrono::DateTime<chrono::Local>,
) {
    if let Some(last_user) = messages
        .iter_mut()
        .rev()
        .find(|message| message.role == "user")
    {
        last_user.content = trf!(
            "{}\n\n(Contexto do sistema: agora é {}.)",
            "{}\n\n(System context: it is now {}.)",
            last_user.content,
            local_now_label(now)
        );
    }
}

pub(super) fn append_to_last_user(messages: &mut [LlmMessage], line: &str) {
    if let Some(last_user) = messages
        .iter_mut()
        .rev()
        .find(|message| message.role == "user")
    {
        last_user.content = format!("{}\n{line}", last_user.content);
    }
}

pub(super) fn local_now_label(now: chrono::DateTime<chrono::Local>) -> String {
    use chrono::Datelike;
    let weekday = match now.weekday() {
        chrono::Weekday::Mon => tr("segunda-feira", "Monday"),
        chrono::Weekday::Tue => tr("terça-feira", "Tuesday"),
        chrono::Weekday::Wed => tr("quarta-feira", "Wednesday"),
        chrono::Weekday::Thu => tr("quinta-feira", "Thursday"),
        chrono::Weekday::Fri => tr("sexta-feira", "Friday"),
        chrono::Weekday::Sat => tr("sábado", "Saturday"),
        chrono::Weekday::Sun => tr("domingo", "Sunday"),
    };
    trf!(
        "{weekday}, {} (horário local, UTC{})",
        "{weekday}, {} (local time, UTC{})",
        now.format(tr("%d/%m/%Y %H:%M", "%Y-%m-%d %H:%M")),
        now.format("%:z")
    )
}

#[cfg(test)]
mod local_now_tests {
    use super::local_now_label;
    use chrono::TimeZone;

    #[test]
    fn names_the_weekday_and_date_in_portuguese() {
        let now = chrono::Local
            .with_ymd_and_hms(2026, 10, 7, 8, 30, 0)
            .single()
            .expect("unambiguous local time");
        let label = local_now_label(now);
        assert!(
            label.starts_with("quarta-feira, 07/10/2026 08:30"),
            "{label}"
        );
    }

    #[test]
    fn stamps_only_the_latest_user_message() {
        let now = chrono::Local
            .with_ymd_and_hms(2026, 10, 7, 8, 30, 0)
            .single()
            .expect("unambiguous local time");
        let mut messages = vec![
            crate::llm::LlmMessage::text("system", "regras"),
            crate::llm::LlmMessage::text("user", "oi"),
            crate::llm::LlmMessage::text("assistant", "olá"),
            crate::llm::LlmMessage::text("user", "que dia é hoje?"),
        ];
        super::stamp_current_time(&mut messages, now);
        assert_eq!(messages[0].content, "regras");
        assert_eq!(messages[1].content, "oi");
        assert!(messages[3]
            .content
            .starts_with("que dia é hoje?\n\n(Contexto do sistema: agora é quarta-feira"));
    }
}
