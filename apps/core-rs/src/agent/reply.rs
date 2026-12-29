use lumard_language::{tr, trf};
use rusqlite::params;
use serde_json::json;

use super::context::strip_forged_tool_markers;
use crate::events::bus::LumardEvent;
use crate::server::{publish_event, SharedState};
use crate::util::{new_id, now};

/// A cheap, deterministic check against what actually happened this turn —
/// not another LLM call, and it never rewrites the model's own words (too
/// unreliable to try to detect a specific overclaiming phrase in free
/// text). Two failure modes this guards against instead:
///
/// 1. Any write/dangerous tool this turn is still waiting on the
///    confirmation engine gets a factual note appended regardless of what
///    the model's text says, so the user never has to take its word for
///    whether an action already went through — the exact thing
///    LUMARD_SYSTEM_PROMPT.md tells the model never to claim.
/// 2. An empty reply (the model produced no text and called no tools, or
///    only ones that failed silently) never reaches storage/the UI as a
///    blank bubble.
pub(super) fn verify_reply(content: String, pending_confirmation_tools: &[String]) -> String {
    let mut content = strip_forged_tool_markers(&content);
    if !pending_confirmation_tools.is_empty() {
        let mut tools = pending_confirmation_tools.to_vec();
        tools.sort();
        tools.dedup();
        let verb = if tools.len() == 1 {
            tr("está", "is")
        } else {
            tr("estão", "are")
        };
        let note = trf!(
            "Nota: {} ainda {verb} aguardando sua confirmação antes de ser executada.",
            "Note: {} {verb} still waiting for your confirmation before running.",
            tools.join(", ")
        );
        if content.is_empty() {
            content = note;
        } else {
            content.push_str("\n\n");
            content.push_str(&note);
        }
    }
    if content.trim().is_empty() {
        content =
            tr("Não consegui gerar uma resposta para essa mensagem; pode reformular ou tentar de novo?", "I could not come up with an answer to that message; can you rephrase it or try again?")
                .to_string();
    }
    content
}

pub(super) fn publish_token(
    state: &SharedState,
    session_id: &str,
    token: &str,
    provider: &str,
    model: &str,
) {
    publish_event(
        state,
        LumardEvent::new(
            "assistant.token",
            Some(session_id.to_string()),
            json!({ "token": token, "provider": provider, "model": model }),
        ),
    );
}

pub(super) fn store_reply(
    state: &SharedState,
    session_id: &str,
    content: &str,
    provider: &str,
    model: &str,
    turn_id: &str,
    token_usage_json: Option<String>,
) -> Result<(), String> {
    let conn = state
        .db
        .lock()
        .map_err(|_| tr("Banco indisponível.", "Database unavailable.").to_string())?;
    conn.execute(
        "INSERT INTO messages (id, session_id, role, content, provider, model, token_usage_json, attachments_json, created_at, turn_id) VALUES (?1,?2,'assistant',?3,?4,?5,?6,NULL,?7,?8)",
        params![new_id(), session_id, content, provider, model, token_usage_json, now(), turn_id],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

pub(super) fn store_failure_notice(state: &SharedState, session_id: &str, notice: &str) {
    if let Ok(conn) = state.db.lock() {
        let _ = conn.execute(
            "INSERT INTO messages (id, session_id, role, content, provider, model, token_usage_json, attachments_json, created_at) VALUES (?1,?2,'assistant',?3,NULL,NULL,NULL,NULL,?4)",
            params![new_id(), session_id, notice, now()],
        );
    }
}

#[cfg(test)]
mod verify_reply_tests {
    use super::verify_reply;

    #[test]
    fn leaves_an_ordinary_reply_untouched_when_nothing_is_pending() {
        let content = verify_reply("Tudo certo por aqui!".to_string(), &[]);
        assert_eq!(content, "Tudo certo por aqui!");
    }

    #[test]
    fn appends_a_note_for_a_single_pending_confirmation() {
        let content = verify_reply(
            "Preparei a tarefa.".to_string(),
            &["task.create".to_string()],
        );
        assert_eq!(
            content,
            "Preparei a tarefa.\n\nNota: task.create ainda está aguardando sua confirmação antes de ser executada."
        );
    }

    #[test]
    fn uses_plural_phrasing_and_dedupes_for_several_pending_confirmations() {
        let content = verify_reply(
            String::new(),
            &[
                "task.update".to_string(),
                "task.create".to_string(),
                "task.update".to_string(),
            ],
        );
        assert_eq!(
            content,
            "Nota: task.create, task.update ainda estão aguardando sua confirmação antes de ser executada."
        );
    }

    #[test]
    fn falls_back_to_a_placeholder_for_a_genuinely_empty_reply() {
        let content = verify_reply(String::new(), &[]);
        assert_eq!(
            content,
            "Não consegui gerar uma resposta para essa mensagem; pode reformular ou tentar de novo?"
        );
    }
}
