use lumard_language::{tr, trf};
use rusqlite::params;
use serde_json::{json, Value};

use crate::llm::{LlmImage, LlmMessage, LlmMode};
use crate::security::redaction::redact_sensitive_text;
use crate::server::routes_tools::execute_audited_tool;
use crate::server::SharedState;
use crate::tool_sdk::ToolOutcome;
use crate::util::now;

/// How many of the most recent messages always go into context verbatim.
/// Anything older either lives in `sessions.summary` already, or — when
/// there aren't yet `SUMMARY_BATCH_SIZE` of them — stays verbatim too,
/// rather than being silently dropped the way a flat message cap would.
pub(super) const RECENT_WINDOW_MESSAGES: usize = 20;
/// Overflow (messages older than the recent window and not yet folded into
/// `sessions.summary`) is only summarized once it reaches this size, so a
/// long session costs one extra LLM call every ~5 turns instead of every
/// single turn.
pub(super) const SUMMARY_BATCH_SIZE: usize = 10;

/// Stored so the user sees in the chat that a turn failed, but never replayed
/// to the model: a small model reading a run of "couldn't answer" turns
/// learns to refuse instead of calling tools.
const FAILURE_NOTICE_PREFIXES: [&str; 2] = [
    "⚠️ Não foi possível obter resposta do modelo: ",
    "⚠️ Could not get an answer from the model: ",
];

pub(super) fn failure_notice_prefix() -> &'static str {
    tr(FAILURE_NOTICE_PREFIXES[0], FAILURE_NOTICE_PREFIXES[1])
}

pub(super) fn is_failure_notice(role: &str, content: &str) -> bool {
    role == "assistant"
        && FAILURE_NOTICE_PREFIXES
            .iter()
            .any(|prefix| content.starts_with(prefix))
}

#[derive(Clone)]
pub(super) struct ContextRow {
    role: String,
    content: String,
    images: Vec<LlmImage>,
    created_at: String,
}

pub(super) struct ToolRun {
    name: String,
    status: String,
    started_at: String,
}

pub(super) const TOOL_RUN_MARKER: &str = "[ferramentas executadas:";

/// A voice reply to a fresh infrastructure warning can refer to "isso" or
/// mangle product names in transcription. Supply the last warning as evidence
/// for that turn, without turning notification text into instructions.
pub(super) fn append_recent_infra_alert(state: &SharedState, messages: &mut [LlmMessage]) {
    let Some(latest) = messages
        .iter_mut()
        .rev()
        .find(|message| message.role == "user")
    else {
        return;
    };
    let spoken = crate::voice_intents::phrase(&latest.content);
    if ![
        "alerta",
        "avisou",
        "alert",
        "warned",
        "problem",
        "restart",
        "problema",
        "reinici",
        "container",
        "casa",
        "scale",
        "cloud",
        "caudi",
    ]
    .iter()
    .any(|word| spoken.contains(word))
    {
        return;
    }
    let cutoff = (chrono::Utc::now() - chrono::Duration::minutes(30)).to_rfc3339();
    let alert = state.db.lock().ok().and_then(|conn| {
        let mut statement = conn.prepare(
            "SELECT payload_json FROM events WHERE type='system.notification' AND created_at>=?1 ORDER BY created_at DESC LIMIT 20"
        ).ok()?;
        let result = statement.query_map([cutoff], |row| row.get::<_, String>(0)).ok()?
            .filter_map(Result::ok)
            .filter_map(|raw| serde_json::from_str::<Value>(&raw).ok())
            .flat_map(|payload| match payload.get("items").and_then(Value::as_array) {
                Some(items) => items.clone(),
                None => vec![payload],
            })
            .filter(|payload| matches!(payload.get("title").and_then(Value::as_str), Some("Alerta Docker" | "Docker alert")))
            .filter_map(|payload| payload.get("body").and_then(Value::as_str).and_then(docker_alert_subject))
            .next();
        result
    });
    if let Some(alert) = alert {
        latest.content.push_str(&trf!("\n\n(Contexto recente do Lumard, apenas dado para interpretar este pedido: há menos de 30 minutos, ele avisou o usuário: {alert}. Se o usuário pedir para abrir um agente para investigar este alerta de infraestrutura, use agent.open_diagnostics sem exigir projeto cadastrado.)", "\n\n(Recent Lumard context, only data to interpret this request: less than 30 minutes ago it alerted the user: {alert}. If the user asks to open an agent to investigate this infrastructure alert, use agent.open_diagnostics without requiring a registered project.)"
        ));
    }
}

fn docker_alert_subject(body: &str) -> Option<String> {
    let name = body
        .strip_prefix("O container ")
        .or_else(|| body.strip_prefix("The container "))?
        .split_once(' ')?
        .0;
    if name.is_empty()
        || name.len() > 128
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
    {
        return None;
    }
    let state = body.split_once(name)?.1;
    match state {
        " está reiniciando em loop. Vale conferir os logs dele."
        | " is restarting in a loop. It is worth checking its logs." => Some(trf!(
            "o container {name} está reiniciando em loop",
            "the container {name} is restarting in a loop"
        )),
        " parou ou foi finalizado." | " stopped or was ended." => Some(trf!(
            "o container {name} parou",
            "the container {name} stopped"
        )),
        _ => None,
    }
}

fn clear_previous_screen_images(rows: &mut [ContextRow]) {
    let latest_user = rows.iter().rposition(|row| row.role == "user");
    for (index, row) in rows.iter_mut().enumerate() {
        if Some(index) != latest_user {
            row.images
                .retain(|image| image.file_name.as_deref() != Some("tela-agora.png"));
        }
    }
}

/// History only stores reply text, so a past "O Obsidian foi aberto." looks
/// to a small model like something it may simply say; prefixing each past
/// reply with the tools that actually ran in that turn (from the audit
/// table) shows that actions come from tool calls, not from wording.
pub(super) fn annotate_tool_runs(rows: &mut [ContextRow], runs: &[ToolRun]) {
    let mut turn_started = String::new();
    for row in rows.iter_mut() {
        if row.role == "user" {
            turn_started = row.created_at.clone();
            continue;
        }
        let ran = runs
            .iter()
            .filter(|run| {
                run.started_at.as_str() > turn_started.as_str()
                    && run.started_at.as_str() <= row.created_at.as_str()
            })
            .map(|run| {
                let outcome = match run.status.as_str() {
                    "completed" => tr("concluída", "completed"),
                    "failed" => tr("falhou", "failed"),
                    other => other,
                };
                format!("{} → {outcome}", run.name)
            })
            .collect::<Vec<_>>();
        if !ran.is_empty() {
            row.content = format!("{TOOL_RUN_MARKER} {}]\n{}", ran.join(", "), row.content);
        }
    }
}

/// The marker is ours to write; a model that imitates it would be forging
/// an audit trail, so it never survives into a stored reply.
pub(super) fn strip_forged_tool_markers(content: &str) -> String {
    content
        .lines()
        .filter(|line| !line.trim_start().starts_with(TOOL_RUN_MARKER))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// Loads this session's rolling summary (`sessions.summary`) plus the
/// context messages to actually send: the recent window verbatim, any
/// not-yet-summarized overflow verbatim too (so nothing is ever silently
/// dropped the way a flat message cap would), and — once that overflow
/// reaches `SUMMARY_BATCH_SIZE` — a freshly folded-in summary covering it.
pub(super) async fn load_session_context(
    state: &SharedState,
    session_id: &str,
) -> Result<(Option<String>, Vec<LlmMessage>), String> {
    let (mut rows, mut summary, summarized_through) = {
        let conn = state
            .db
            .lock()
            .map_err(|_| tr("Banco indisponível.", "Database unavailable.").to_string())?;
        let (summary, summarized_through) = conn
            .query_row(
                "SELECT summary, summary_updated_through FROM sessions WHERE id=?1",
                params![session_id],
                |row| {
                    Ok((
                        row.get::<_, Option<String>>(0)?,
                        row.get::<_, Option<String>>(1)?,
                    ))
                },
            )
            .map_err(|error| error.to_string())?;
        let mut statement = conn
            .prepare("SELECT role, content, attachments_json, created_at FROM messages WHERE session_id=?1 ORDER BY created_at ASC")
            .map_err(|error| error.to_string())?;
        let rows = statement
            .query_map(params![session_id], |row| {
                let role: String = row.get(0)?;
                let attachments: Option<String> = row.get(2)?;
                let mut images = attachments
                    .and_then(|raw| serde_json::from_str::<Vec<LlmImage>>(&raw).ok())
                    .unwrap_or_default();
                for image in &mut images {
                    if image.mime_type.to_ascii_lowercase().contains("svg") {
                        if let Some(png) = crate::llm::rasterize_svg_to_png(image) {
                            *image = png;
                        }
                    }
                }
                Ok(ContextRow {
                    role,
                    content: redact_sensitive_text(&row.get::<_, String>(1)?),
                    images,
                    created_at: row.get(3)?,
                })
            })
            .map_err(|error| error.to_string())?
            .filter_map(Result::ok)
            .filter(|row| row.role == "user" || row.role == "assistant")
            .collect::<Vec<_>>();
        let mut statement = conn
            .prepare("SELECT tool_name, status, started_at FROM tool_calls WHERE session_id=?1 ORDER BY started_at ASC")
            .map_err(|error| error.to_string())?;
        let tool_runs = statement
            .query_map(params![session_id], |row| {
                Ok(ToolRun {
                    name: row.get(0)?,
                    status: row.get(1)?,
                    started_at: row.get(2)?,
                })
            })
            .map_err(|error| error.to_string())?
            .filter_map(Result::ok)
            .collect::<Vec<_>>();
        let mut rows = rows;
        // A voice screen capture is evidence for its own turn. Keep the saved
        // attachment for review, but do not resend an old screen to a model
        // when the user speaks again later in this session.
        clear_previous_screen_images(&mut rows);
        annotate_tool_runs(&mut rows, &tool_runs);
        (
            rows,
            summary.map(|summary| redact_sensitive_text(&summary)),
            summarized_through,
        )
    };

    if rows.len() > RECENT_WINDOW_MESSAGES {
        let overflow_end = rows.len() - RECENT_WINDOW_MESSAGES;
        // Already folded into `summary` by an earlier turn — never resend
        // these verbatim, regardless of whether this turn summarizes more.
        let already_summarized = rows[..overflow_end]
            .iter()
            .position(|row| {
                summarized_through
                    .as_deref()
                    .is_none_or(|through| row.created_at.as_str() > through)
            })
            .unwrap_or(overflow_end);
        rows.drain(..already_summarized);

        let pending_end = overflow_end - already_summarized;
        if pending_end >= SUMMARY_BATCH_SIZE {
            let pending = rows[..pending_end].to_vec();
            if let Some(updated) =
                summarize_overflow(state, session_id, summary.as_deref(), &pending).await
            {
                summary = Some(updated);
                rows.drain(..pending_end);
            }
            // On a failed/empty summarization, leave `rows` untouched —
            // the pending overflow just stays verbatim for another turn.
        }
    }

    let messages = rows
        .into_iter()
        .filter(|row| !is_failure_notice(&row.role, &row.content))
        .map(|row| LlmMessage {
            role: row.role,
            content: row.content,
            images: row.images,
            tool_calls: Vec::new(),
            tool_call_id: None,
            tool_name: None,
            provider_call_id: None,
            provider_data: None,
        })
        .collect();
    Ok((summary, messages))
}

/// Best-effort: asks the LLM (cheap/fast mode, no tools) to fold `overflow`
/// into `existing_summary`, persists the result plus how far it now
/// covers, and returns the updated text. Returns `None` on any failure —
/// the caller keeps the overflow verbatim instead, so a flaky summarization
/// call never loses history, it just delays compaction by a turn.
pub(super) async fn summarize_overflow(
    state: &SharedState,
    session_id: &str,
    existing_summary: Option<&str>,
    overflow: &[ContextRow],
) -> Option<String> {
    let transcript = overflow
        .iter()
        .map(|row| {
            let speaker = if row.role == "user" {
                tr("O usuário", "The user")
            } else {
                "Lumard"
            };
            format!("{speaker}: {}", row.content)
        })
        .collect::<Vec<_>>()
        .join("\n");
    let prompt = vec![
        LlmMessage::text(
            "system",
            tr("Você resume o histórico de uma conversa em PT-BR, de forma compacta e factual. \
             Preserve decisões tomadas, fatos pessoais mencionados e pedidos ainda pendentes. \
             Responda apenas com o resumo atualizado, sem comentários nem formatação extra.", "You summarize the history of a conversation in English, compactly and factually. Preserve decisions made, personal facts mentioned and requests still pending. Answer only with the updated summary, with no comments or extra formatting."),
        ),
        LlmMessage::text(
            "user",
            trf!("Resumo atual da conversa (pode estar vazio):\n{}\n\nNovas mensagens a incorporar ao resumo:\n{transcript}\n\nEscreva o resumo atualizado em até 200 palavras.", "Current summary of the conversation (may be empty):\n{}\n\nNew messages to add to the summary:\n{transcript}\n\nWrite the updated summary in up to 200 words.",
                existing_summary.unwrap_or(tr("(nenhum ainda)", "(none yet)")),
            ),
        ),
    ];
    let result = state
        .llm
        .generate(LlmMode::Fast, None, None, &prompt, &[])
        .await
        .ok()?;
    let updated = result.text.trim().to_string();
    if updated.is_empty() {
        return None;
    }
    let through = overflow.last()?.created_at.clone();
    let conn = state.db.lock().ok()?;
    conn.execute(
        "UPDATE sessions SET summary=?1, summary_updated_through=?2, updated_at=?3 WHERE id=?4",
        params![updated, through, now(), session_id],
    )
    .ok()?;
    Some(updated)
}

pub(super) async fn load_project_context(state: &SharedState, session_id: &str) -> Option<Value> {
    let project_id = {
        let conn = state.db.lock().ok()?;
        conn.query_row(
            "SELECT project_id FROM sessions WHERE id=?1",
            params![session_id],
            |row| row.get::<_, Option<String>>(0),
        )
        .ok()
        .flatten()
    }?;
    let (_call_id, outcome) = execute_audited_tool(
        state,
        "project.get_context",
        json!({ "projectId": project_id }),
        Some(session_id.to_string()),
        None,
        false,
    )
    .await?;
    match outcome {
        ToolOutcome::Ok { data, .. } => Some(data),
        ToolOutcome::Err { code, message, .. } => {
            let (slug, name, path) = {
                let conn = state.db.lock().ok()?;
                conn.query_row(
                    "SELECT slug, name, path FROM projects WHERE id=?1",
                    params![project_id],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                        ))
                    },
                )
                .ok()?
            };
            Some(json!({
                "project": { "id": project_id, "slug": slug, "name": name, "path": path },
                "contextError": { "code": code, "message": message },
                "hint": tr("Esta conversa pertence a este projeto: use este id/nome nas ferramentas e nunca pergunte qual projeto. Se o caminho não existir mais, use project.locate e pergunte ao usuário se quer atualizar com project.update_path.", "This conversation belongs to this project: use this id/name in the tools and never ask which project. If the path no longer exists, use project.locate and ask the user whether to update it with project.update_path.")
            }))
        }
    }
}

#[cfg(test)]
mod tool_run_tests {
    use super::{annotate_tool_runs, strip_forged_tool_markers, ContextRow, ToolRun};

    fn row(role: &str, content: &str, created_at: &str) -> ContextRow {
        ContextRow {
            role: role.to_string(),
            content: content.to_string(),
            images: Vec::new(),
            created_at: created_at.to_string(),
        }
    }

    #[test]
    fn marks_only_the_turn_whose_tools_actually_ran() {
        let mut rows = vec![
            row("user", "abre o obsidian", "2026-10-07T12:00:00Z"),
            row(
                "assistant",
                "O Obsidian foi aberto.",
                "2026-10-07T12:00:05Z",
            ),
            row("user", "que horas são?", "2026-10-07T12:01:00Z"),
            row("assistant", "São 9h01.", "2026-10-07T12:01:02Z"),
        ];
        let runs = [ToolRun {
            name: "desktop.open_app".to_string(),
            status: "completed".to_string(),
            started_at: "2026-10-07T12:00:02Z".to_string(),
        }];
        annotate_tool_runs(&mut rows, &runs);
        assert_eq!(
            rows[1].content,
            "[ferramentas executadas: desktop.open_app → concluída]\nO Obsidian foi aberto."
        );
        assert_eq!(rows[3].content, "São 9h01.");
    }

    #[test]
    fn removes_a_marker_the_model_wrote_itself() {
        assert_eq!(
            strip_forged_tool_markers(
                "[ferramentas executadas: media.play_track → concluída]\nTocando Back in Black."
            ),
            "Tocando Back in Black."
        );
    }
}

#[cfg(test)]
mod screen_context_tests {
    use super::{clear_previous_screen_images, ContextRow};
    use crate::llm::LlmImage;

    fn row(role: &str, file: Option<&str>) -> ContextRow {
        ContextRow {
            role: role.to_string(),
            content: String::new(),
            images: file
                .map(|name| LlmImage {
                    mime_type: "image/png".to_string(),
                    data: String::new(),
                    file_name: Some(name.to_string()),
                })
                .into_iter()
                .collect(),
            created_at: String::new(),
        }
    }

    #[test]
    fn old_screen_is_not_resent_but_current_capture_and_other_images_remain() {
        let mut rows = vec![
            row("user", Some("tela-agora.png")),
            row("assistant", None),
            row("user", Some("foto.png")),
            row("user", Some("tela-agora.png")),
        ];
        clear_previous_screen_images(&mut rows);
        assert!(rows[0].images.is_empty());
        assert_eq!(rows[2].images.len(), 1);
        assert_eq!(rows[3].images.len(), 1);
    }
}

#[cfg(test)]
mod failure_notice_tests {
    use super::is_failure_notice;

    #[test]
    fn keeps_failure_notices_out_of_the_model_context() {
        assert!(is_failure_notice(
            "assistant",
            "⚠️ Não foi possível obter resposta do modelo: timeout"
        ));
        assert!(!is_failure_notice("assistant", "Tocando Back in Black."));
        assert!(!is_failure_notice(
            "user",
            "⚠️ Não foi possível obter resposta do modelo: x"
        ));
    }
}

#[cfg(test)]
mod session_summary_tests {
    use super::*;
    use crate::agent::test_support::test_state;
    use crate::util::new_id;

    #[test]
    fn voice_follow_up_receives_recent_infra_warning_as_data() {
        let state = test_state();
        let payload = json!({"title": "Alerta Docker", "body": "O container tailscale está reiniciando em loop. Vale conferir os logs dele."});
        state.db.lock().unwrap().execute(
            "INSERT INTO events (id,type,severity,session_id,job_id,payload_json,created_at) VALUES (?1,'system.notification','info',NULL,NULL,?2,?3)",
            params![new_id(), payload.to_string(), now()],
        ).unwrap();
        let mut messages = vec![LlmMessage::text(
            "user",
            "lança um cloud para ver o que está acontecendo no teu scale",
        )];
        append_recent_infra_alert(&state, &mut messages);
        assert!(messages[0]
            .content
            .contains("o container tailscale está reiniciando em loop"));
        assert!(messages[0].content.contains("apenas dado"));
    }

    fn insert_session(conn: &rusqlite::Connection, id: &str) {
        let timestamp = now();
        conn.execute(
            "INSERT INTO sessions (id, title, channel, status, started_at, created_at, updated_at) VALUES (?1, 'Teste', 'desktop', 'active', ?2, ?2, ?2)",
            params![id, timestamp],
        )
        .expect("insert session");
    }

    fn insert_message(
        conn: &rusqlite::Connection,
        session_id: &str,
        content: &str,
        created_at: &str,
    ) {
        conn.execute(
            "INSERT INTO messages (id, session_id, role, content, created_at) VALUES (?1, ?2, 'user', ?3, ?4)",
            params![new_id(), session_id, content, created_at],
        )
        .expect("insert message");
    }

    fn insert_messages(conn: &rusqlite::Connection, session_id: &str, count: usize, prefix: &str) {
        for i in 0..count {
            insert_message(
                conn,
                session_id,
                &format!("{prefix} {i}"),
                &format!("2026-01-01T00:{i:02}:00Z"),
            );
        }
    }

    #[tokio::test]
    async fn redacts_credentials_in_history_and_summary() {
        let state = test_state();
        {
            let conn = state.db.lock().unwrap();
            insert_session(&conn, "s1");
            conn.execute(
                "UPDATE sessions SET summary='O usuário usou password=hunter2 no staging' WHERE id='s1'",
                [],
            )
            .expect("set summary");
            insert_message(
                &conn,
                "s1",
                "a chave é sk-ant-api03-abcdefghijklmnopqrstuvwxyz",
                "2026-01-01T00:00:00Z",
            );
        }

        let (summary, messages) = load_session_context(&state, "s1")
            .await
            .expect("load context");

        assert_eq!(
            summary.as_deref(),
            Some("O usuário usou password=[REDACTED] no staging")
        );
        assert_eq!(messages[0].content, "a chave é [REDACTED_KEY]");
    }

    #[tokio::test]
    async fn keeps_everything_verbatim_under_the_recent_window() {
        let state = test_state();
        insert_session(&state.db.lock().unwrap(), "s1");
        insert_messages(&state.db.lock().unwrap(), "s1", 5, "msg");

        let (summary, messages) = load_session_context(&state, "s1")
            .await
            .expect("load context");

        assert!(summary.is_none());
        assert_eq!(messages.len(), 5);
    }

    #[tokio::test]
    async fn keeps_overflow_verbatim_when_below_the_summary_batch_size() {
        let state = test_state();
        insert_session(&state.db.lock().unwrap(), "s1");
        let total = RECENT_WINDOW_MESSAGES + SUMMARY_BATCH_SIZE - 1;
        insert_messages(&state.db.lock().unwrap(), "s1", total, "msg");

        let (summary, messages) = load_session_context(&state, "s1")
            .await
            .expect("load context");

        // Below SUMMARY_BATCH_SIZE, summarize_overflow is never even called —
        // the old flat MAX_CONTEXT_MESSAGES cap would have silently dropped
        // this overflow instead of keeping it verbatim.
        assert!(summary.is_none());
        assert_eq!(messages.len(), total);
    }

    #[tokio::test]
    async fn falls_back_to_verbatim_when_summarization_has_no_llm_configured() {
        let state = test_state();
        insert_session(&state.db.lock().unwrap(), "s1");
        let total = RECENT_WINDOW_MESSAGES + SUMMARY_BATCH_SIZE;
        insert_messages(&state.db.lock().unwrap(), "s1", total, "msg");

        let (summary, messages) = load_session_context(&state, "s1")
            .await
            .expect("load context");

        // This time summarize_overflow IS attempted (pending == batch size),
        // but with no LLM provider configured it fails before any network
        // call — and the caller's fallback keeps every message verbatim
        // rather than losing the ones it meant to fold into a summary.
        assert!(summary.is_none());
        assert_eq!(messages.len(), total);
    }

    #[tokio::test]
    async fn excludes_already_summarized_messages_and_keeps_the_existing_summary() {
        let state = test_state();
        {
            let conn = state.db.lock().unwrap();
            insert_session(&conn, "s1");
            insert_messages(&conn, "s1", RECENT_WINDOW_MESSAGES + 3, "old");
            conn.execute(
                "UPDATE sessions SET summary='Resumo antigo', summary_updated_through=?1 WHERE id='s1'",
                params!["2026-01-01T00:02:00Z"],
            )
            .unwrap();
        }

        let (summary, messages) = load_session_context(&state, "s1")
            .await
            .expect("load context");

        assert_eq!(summary.as_deref(), Some("Resumo antigo"));
        assert!(!messages.iter().any(|m| m.content == "old 0"));
        assert!(!messages.iter().any(|m| m.content == "old 1"));
        assert!(!messages.iter().any(|m| m.content == "old 2"));
        assert!(messages.iter().any(|m| m.content == "old 3"));
    }
}
