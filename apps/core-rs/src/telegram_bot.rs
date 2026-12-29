use lumard_language::{tr, trf};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rusqlite::params;
use serde_json::{json, Value};

use crate::llm::LlmMode;
use crate::server::routes_confirmations::{confirm_telegram_id, reject_id};
use crate::server::routes_sessions::{enqueue_message, SendMessageInput};
use crate::server::routes_voice::{data_intent_reply, store_message};
use crate::server::SharedState;
use crate::telegram::markdown_to_telegram_html;
use crate::util::{new_id, now};
use crate::voice;

const POLL_TIMEOUT_SECONDS: i64 = 25;
const REPLY_TIMEOUT: Duration = Duration::from_secs(300);
const TELEGRAM_MESSAGE_LIMIT: usize = 4096;

static POLLING_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn is_polling_active() -> bool {
    POLLING_ACTIVE.load(Ordering::SeqCst)
}

pub fn stop_polling() {
    POLLING_ACTIVE.store(false, Ordering::SeqCst);
}

#[cfg(test)]
pub fn reset_polling_for_tests() {
    POLLING_ACTIVE.store(false, Ordering::SeqCst);
}

#[derive(Debug, PartialEq)]
enum IncomingMessage {
    Text(String),
    Audio(String),
}

pub fn start(state: SharedState) {
    if !state.telegram.configured {
        return;
    }
    if state.telegram.chat_id.trim().parse::<i64>().is_err() {
        tracing::warn!(chat_id = %state.telegram.chat_id, "TELEGRAM_CHAT_ID deve ser numérico; polling desativado");
        return;
    }
    if POLLING_ACTIVE.swap(true, Ordering::SeqCst) {
        tracing::warn!("Telegram polling já está em execução; ignorando início duplicado");
        return;
    }

    tokio::spawn(async move {
        if let Err(error) = state
            .telegram
            .set_commands(&[
                (
                    "auto",
                    tr("Resposta no modo automático", "Answer in automatic mode"),
                ),
                ("fast", tr("Resposta rápida", "Quick answer")),
                (
                    "think",
                    tr("Resposta com raciocínio", "Answer with reasoning"),
                ),
                (
                    "private",
                    tr(
                        "Resposta local, sem pesquisa externa",
                        "Local answer, without external search",
                    ),
                ),
                (
                    "help",
                    tr("Como usar o Lumard aqui", "How to use Lumard here"),
                ),
            ])
            .await
        {
            tracing::warn!(error = %error, "Telegram: não consegui registrar os comandos");
        }
        run(state).await;
        POLLING_ACTIVE.store(false, Ordering::SeqCst);
    });
}

/// Keeps the "digitando…" indicator alive while a reply is being produced.
struct TypingGuard(tokio::task::JoinHandle<()>);

impl TypingGuard {
    fn start(state: &SharedState, chat_id: &str) -> Self {
        let telegram = state.telegram.clone();
        let chat_id = chat_id.to_string();
        Self(tokio::spawn(async move {
            loop {
                let _ = telegram.send_chat_action(&chat_id, "typing").await;
                tokio::time::sleep(Duration::from_secs(4)).await;
            }
        }))
    }
}

impl Drop for TypingGuard {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn react(state: &SharedState, chat_id: &str, message_id: Option<i64>, emoji: &str) {
    if let Some(message_id) = message_id {
        let _ = state
            .telegram
            .set_reaction(chat_id, message_id, Some(emoji))
            .await;
    }
}

fn message_id_of(update: &Value) -> Option<i64> {
    update.get("message")?.get("message_id")?.as_i64()
}

fn confirmation_buttons(id: &str, dangerous: bool) -> Vec<(&'static str, String)> {
    if dangerous {
        vec![(tr("❌ Rejeitar", "❌ Reject"), format!("r:{id}"))]
    } else {
        vec![
            (tr("✅ Confirmar", "✅ Confirm"), format!("c:{id}")),
            (tr("❌ Rejeitar", "❌ Reject"), format!("r:{id}")),
        ]
    }
}

async fn handle_callback(state: &SharedState, callback: &Value) {
    let Some(callback_id) = callback.get("id").and_then(Value::as_str) else {
        return;
    };
    let message = callback.get("message");
    let chat_id = message
        .and_then(|message| message.get("chat"))
        .and_then(|chat| chat.get("id"))
        .and_then(Value::as_i64)
        .map(|id| id.to_string());
    if chat_id.as_deref() != Some(state.telegram.chat_id.as_str()) {
        tracing::warn!("Botão do Telegram ignorado: chat não autorizado");
        let _ = state
            .telegram
            .answer_callback(callback_id, tr("Não autorizado.", "Not authorized."))
            .await;
        return;
    }
    let chat_id = state.telegram.chat_id.clone();
    let message_id = message
        .and_then(|message| message.get("message_id"))
        .and_then(Value::as_i64);
    let original = message
        .and_then(|message| message.get("text"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let data = callback.get("data").and_then(Value::as_str).unwrap_or("");
    let outcome = match data.split_once(':') {
        Some(("c", id)) => match confirm_telegram_id(state, id, None).await {
            Ok((status, value)) if status.is_success() => Ok(trf!(
                "✅ Confirmado: {}",
                "✅ Confirmed: {}",
                value
                    .get("summary")
                    .and_then(Value::as_str)
                    .unwrap_or(tr("execução concluída", "run completed"))
            )),
            Ok((_, value)) => Err(value
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or(tr("erro desconhecido", "unknown error"))
                .to_string()),
            Err(error) => Err(error.message),
        },
        Some(("r", id)) => reject_id(state, id)
            .map(|_| tr("❌ Rejeitado.", "❌ Rejected.").to_string())
            .map_err(|error| error.message),
        _ => Err(tr("Botão desconhecido.", "Unknown button.").to_string()),
    };
    match outcome {
        Ok(result) => {
            let _ = state.telegram.answer_callback(callback_id, &result).await;
            if let Some(message_id) = message_id {
                let html = format!(
                    "{}\n\n{}",
                    crate::telegram::escape_html(original),
                    crate::telegram::escape_html(&result)
                );
                let _ = state
                    .telegram
                    .edit_message_html(&chat_id, message_id, &html)
                    .await;
            }
        }
        Err(message) => {
            let _ = state.telegram.answer_callback(callback_id, &message).await;
            if message_id.is_some() {
                send_text(state, &chat_id, &format!("⚠️ {message}")).await;
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ProcessUpdateOutcome {
    Processed(i64),
    SkippedDuplicate(i64),
    Ignored(i64),
}

pub(crate) async fn process_single_update(
    state: &SharedState,
    update: &Value,
    offset: &mut Option<i64>,
) -> Option<ProcessUpdateOutcome> {
    let update_id = update.get("update_id").and_then(Value::as_i64)?;

    // Deduplication: if offset has already reached or passed update_id + 1,
    // this update was already received and processed/acknowledged. Skip it!
    if let Some(curr_offset) = *offset {
        if update_id < curr_offset {
            tracing::debug!(
                update_id,
                curr_offset,
                "Telegram update já processado; ignorando duplicata"
            );
            return Some(ProcessUpdateOutcome::SkippedDuplicate(update_id));
        }
    }

    // Advance offset monotonically in memory and persist immediately to SQLite
    // before executing long-running turn handling. This guarantees that process
    // restarts, crashes, or subsequent polls will not re-fetch or re-execute this update.
    *offset = Some((*offset).map_or(update_id + 1, |curr| curr.max(update_id + 1)));
    save_offset(state, *offset);

    if let Some(callback) = update.get("callback_query") {
        handle_callback(state, callback).await;
        return Some(ProcessUpdateOutcome::Processed(update_id));
    }

    let Some((chat_id, incoming)) = message_from_update(update) else {
        return Some(ProcessUpdateOutcome::Ignored(update_id));
    };
    if chat_id != state.telegram.chat_id {
        tracing::warn!(chat_id = %chat_id, "Mensagem do Telegram ignorada: chat não autorizado");
        return Some(ProcessUpdateOutcome::Ignored(update_id));
    }

    let message_id = message_id_of(update);
    match incoming {
        IncomingMessage::Text(text) => handle_message(state, &chat_id, &text, message_id).await,
        IncomingMessage::Audio(file_id) => {
            handle_audio(state, &chat_id, &file_id, message_id).await
        }
    }
    Some(ProcessUpdateOutcome::Processed(update_id))
}

async fn run(state: SharedState) {
    let mut offset = load_offset(&state);
    tracing::info!(chat_id = %state.telegram.chat_id, "Telegram bot polling iniciado");

    while POLLING_ACTIVE.load(Ordering::Relaxed) {
        if let Some(db_offset) = load_offset(&state) {
            offset = Some(offset.map_or(db_offset, |curr| curr.max(db_offset)));
        }

        let updates = match state
            .telegram
            .get_updates_with_timeout(offset, 20, POLL_TIMEOUT_SECONDS)
            .await
        {
            Ok(updates) => updates,
            Err(error) => {
                tracing::warn!(error = %error, "Telegram polling falhou; nova tentativa em 5s");
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            }
        };

        let Some(updates) = updates.as_array() else {
            tracing::warn!("Telegram retornou uma lista de atualizações inválida");
            continue;
        };

        for update in updates {
            process_single_update(&state, update, &mut offset).await;
        }
    }
}

fn message_from_update(update: &Value) -> Option<(String, IncomingMessage)> {
    let message = update.get("message")?;
    let chat_id = message
        .get("chat")
        .and_then(|chat| chat.get("id"))
        .and_then(|id| {
            id.as_i64()
                .map(|value| value.to_string())
                .or_else(|| id.as_str().map(str::to_string))
        })?;
    if let Some(text) = message.get("text").and_then(Value::as_str) {
        let text = text.trim();
        if !text.is_empty() {
            return Some((chat_id, IncomingMessage::Text(text.to_string())));
        }
    }
    let file_id = message
        .get("voice")
        .or_else(|| message.get("audio"))
        .and_then(|audio| audio.get("file_id"))
        .and_then(Value::as_str)
        .filter(|file_id| !file_id.is_empty())?;
    Some((chat_id, IncomingMessage::Audio(file_id.to_string())))
}

async fn handle_audio(state: &SharedState, chat_id: &str, file_id: &str, message_id: Option<i64>) {
    react(state, chat_id, message_id, "👀").await;
    let _typing = TypingGuard::start(state, chat_id);
    let result = async {
        let file_path = state
            .telegram
            .get_file(file_id)
            .await
            .map_err(|error| error.to_string())?;
        let bytes = state
            .telegram
            .download_file(&file_path)
            .await
            .map_err(|error| error.to_string())?;
        let wav = voice::convert_to_wav(bytes).await.map_err(str::to_string)?;
        voice::transcribe(wav, &state.config)
            .await
            .map_err(str::to_string)
    }
    .await;
    match result {
        Ok(text) => handle_message(state, chat_id, &text, message_id).await,
        Err(error) => {
            react(state, chat_id, message_id, "👎").await;
            send_text(
                state,
                chat_id,
                &trf!(
                    "Não consegui transcrever o áudio: {error}",
                    "I could not transcribe the audio: {error}"
                ),
            )
            .await
        }
    }
}

/// "Lumard, confirma" / "rejeita" typed in the chat mean the same as
/// `/confirm` / `/reject`, which is what the nudges tell the user to say. The
/// command keeps its safety rules: it only acts when exactly one action is
/// pending, and a sensitive one still needs the tool name.
pub(crate) fn confirmation_shortcut(text: &str) -> Option<&'static str> {
    if text.trim_start().starts_with('/') {
        return None;
    }
    match crate::voice_intents::parse(text)? {
        crate::voice_intents::VoiceIntent::Confirm(true) => Some("/confirm"),
        crate::voice_intents::VoiceIntent::Confirm(false) => Some("/reject"),
        _ => None,
    }
}

async fn handle_message(state: &SharedState, chat_id: &str, text: &str, message_id: Option<i64>) {
    // A bare "não" or "cancela" is also ordinary conversation, so a rejection
    // phrase only counts while something is actually waiting for an answer.
    let text = match confirmation_shortcut(text) {
        Some("/reject") if pending_confirmations(state).is_empty() => text,
        Some(command) => command,
        None => text,
    };
    let normalized = text.to_ascii_lowercase();
    if normalized == "/start" || normalized == "/help" {
        send_text(
            state,
            chat_id,
        tr("Oi. Eu sou o Lumard. Envie uma mensagem ou áudio para conversar; use /private para uma resposta local sem pesquisa externa e /auto para usar o Gemini.", "Hi. I am Lumard. Send a message or audio to talk; use /private for a local answer without external search and /auto to use Gemini."),
        )
        .await;
        return;
    }
    if let Some(argument) = command_with_optional_argument(text, "/confirm") {
        let pending = pending_confirmations(state);
        let (id, confirm_text) = match resolve_confirm_target(argument, &pending) {
            ConfirmTarget::Id(id, confirm_text) => (id, confirm_text),
            ConfirmTarget::NothingPending => {
                send_text(
                    state,
                    chat_id,
                    tr(
                        "Não há nenhuma ação esperando confirmação.",
                        "There is no action waiting for confirmation.",
                    ),
                )
                .await;
                return;
            }
            ConfirmTarget::Ambiguous => {
                send_text(state, chat_id, &pending_list("/confirm", &pending)).await;
                return;
            }
        };
        match confirm_telegram_id(state, &id, confirm_text).await {
            Ok((status, value)) if status.is_success() => {
                send_text(
                    state,
                    chat_id,
                    &trf!(
                        "Ação confirmada: {}",
                        "Action confirmed: {}",
                        value
                            .get("summary")
                            .and_then(Value::as_str)
                            .unwrap_or(tr("execução concluída", "run completed"))
                    ),
                )
                .await;
            }
            Ok((_, value)) => {
                send_text(
                    state,
                    chat_id,
                    &trf!(
                        "A confirmação não executou a ação: {}",
                        "The confirmation did not run the action: {}",
                        value
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or(tr("erro desconhecido", "unknown error"))
                    ),
                )
                .await
            }
            Err(error) => send_text(state, chat_id, &error.message).await,
        }
        return;
    }
    if let Some(argument) = command_with_optional_argument(text, "/reject") {
        let pending = pending_confirmations(state);
        let id = match resolve_confirm_target(argument, &pending) {
            ConfirmTarget::Id(id, _) => id,
            ConfirmTarget::NothingPending => {
                send_text(
                    state,
                    chat_id,
                    tr(
                        "Não há nenhuma ação esperando confirmação.",
                        "There is no action waiting for confirmation.",
                    ),
                )
                .await;
                return;
            }
            ConfirmTarget::Ambiguous => {
                send_text(state, chat_id, &pending_list("/reject", &pending)).await;
                return;
            }
        };
        match reject_id(state, &id) {
            Ok(_) => send_text(state, chat_id, tr("Ação rejeitada.", "Action rejected.")).await,
            Err(error) => send_text(state, chat_id, &error.message).await,
        }
        return;
    }

    // "me lembra às 15h de…", "anota pra mim: …": the user's own data, saved
    // right here instead of going through a model that has no tool for it.
    if !text.starts_with('/') {
        if let Some(intent) = crate::voice_intents::parse(text) {
            if let Ok(session_id) = telegram_session(state) {
                if let Some(reply) = data_intent_reply(state, &session_id, &intent).await {
                    let _ = store_message(state, &session_id, "user", text);
                    let _ = store_message(state, &session_id, "assistant", &reply);
                    send_text(state, chat_id, &reply).await;
                    react(state, chat_id, message_id, "👍").await;
                    return;
                }
            }
        }
    }

    let (mode, content) = match text.split_once(' ') {
        Some((command, content))
            if matches!(
                command.to_ascii_lowercase().as_str(),
                "/private" | "/fast" | "/think" | "/auto"
            ) && !content.trim().is_empty() =>
        {
            let mode = match command.to_ascii_lowercase().as_str() {
                "/private" => LlmMode::Private,
                "/fast" => LlmMode::Fast,
                "/think" => LlmMode::Think,
                _ => LlmMode::Auto,
            };
            (mode, content.trim().to_string())
        }
        _ if matches!(
            normalized.as_str(),
            "/private" | "/fast" | "/think" | "/auto"
        ) =>
        {
            send_text(
                state,
                chat_id,
                tr("Use /private, /fast, /think ou /auto seguido da sua mensagem. Sem comando, uso o modo automático.", "Use /private, /fast, /think or /auto followed by your message. Without a command, I use automatic mode."),
            )
            .await;
            return;
        }
        _ => (LlmMode::Auto, text.to_string()),
    };

    let session_id = match telegram_session(state) {
        Ok(id) => id,
        Err(error) => {
            send_text(
                state,
                chat_id,
                &trf!(
                    "Não consegui abrir a sessão: {error}",
                    "I could not open the session: {error}"
                ),
            )
            .await;
            return;
        }
    };
    react(state, chat_id, message_id, "👀").await;
    let _typing = TypingGuard::start(state, chat_id);
    let mut events = state.bus.subscribe();
    let input = SendMessageInput {
        content,
        mode: Some(mode_name(mode).to_string()),
        // Not pinned to one provider: a pinned provider gets no fallback, so a
        // spent Gemini quota left the bot answering "não consegui responder".
        provider_id: None,
        model: None,
        images: Vec::new(),
        voice: false,
    };
    if let Err(error) = enqueue_message(state.clone(), session_id.clone(), input).await {
        react(state, chat_id, message_id, "👎").await;
        send_text(state, chat_id, &error.message).await;
        return;
    }

    let reply = tokio::time::timeout(REPLY_TIMEOUT, async {
        let mut prompted = HashSet::new();
        loop {
            match events.recv().await {
                Ok(event) if event.session_id.as_deref() == Some(session_id.as_str()) => {
                    if event.kind == "system.notification"
                        && event.payload.get("confirmation") == Some(&Value::Bool(true))
                    {
                        if let Some(id) = event
                            .payload
                            .get("confirmationId")
                            .and_then(Value::as_str)
                            .filter(|id| should_prompt_confirmation(&mut prompted, id))
                        {
                            let tool_name = event.payload.get("toolName").and_then(Value::as_str).unwrap_or("");
                            let is_dangerous = event.payload.get("risk").and_then(Value::as_str) == Some("dangerous");
                            let instructions = if is_dangerous {
                                trf!("Ação sensível: para confirmar envie /confirm {tool_name}", "Sensitive action: to confirm, send /confirm {tool_name}")
                            } else {
                                tr("Toque em um botão ou use /confirm e /reject.", "Tap a button or use /confirm and /reject.").to_string()
                            };
                            let text = trf!("⚠️ Confirmação necessária\n{}\n{instructions}", "⚠️ Confirmation needed\n{}\n{instructions}",
                                event
                                    .payload
                                    .get("message")
                                    .and_then(Value::as_str)
                                    .unwrap_or(tr("Ação pendente", "Pending action")),
                            );
                            let html = markdown_to_telegram_html(&text);
                            if let Err(error) = state
                                .telegram
                                .send_message_with_buttons(chat_id, &html, &confirmation_buttons(id, is_dangerous))
                                .await
                            {
                                tracing::warn!(error = %error, "Falha ao enviar confirmação com botões ao Telegram");
                            }
                        }
                        continue;
                    }
                    if event.kind == "assistant.message.completed" {
                        break event
                            .payload
                            .get("content")
                            .and_then(Value::as_str)
                            .unwrap_or(tr("Não recebi conteúdo na resposta.", "I got no content in the answer."))
                            .to_string();
                    }
                    if event.kind == "assistant.message.failed" {
                        break trf!("Não consegui responder: {}", "I could not answer: {}",
                            event
                                .payload
                                .get("message")
                                .and_then(Value::as_str)
                                .unwrap_or(tr("erro desconhecido", "unknown error"))
                        );
                    }
                }
                Ok(_) => {}
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                    break tr("O canal de eventos foi encerrado.", "The event channel was closed.").to_string();
                }
            }
        }
    })
    .await
    .unwrap_or_else(|_| tr("A resposta demorou mais que o limite do Telegram. Ela pode aparecer no desktop quando terminar.", "The answer took longer than the Telegram limit. It may show up on the desktop when it is done.").to_string());

    send_text(state, chat_id, &crate::questions::plain_text(&reply)).await;
    let failed = [
        "Não consegui responder",
        "A resposta demorou",
        "O canal de eventos",
        "I could not answer",
        "The answer took longer",
        "The event channel",
    ]
    .iter()
    .any(|start| reply.starts_with(start));
    react(state, chat_id, message_id, if failed { "👎" } else { "👍" }).await;
}

/// One prompt per confirmation id within a turn, however many times the
/// event reaches the loop.
fn should_prompt_confirmation(prompted: &mut HashSet<String>, id: &str) -> bool {
    prompted.insert(id.to_string())
}

pub(crate) struct PendingConfirmation {
    id: String,
    tool_name: String,
    description: String,
    risk: String,
    channel: String,
}

/// Every pending confirmation still inside its TTL, from any channel —
/// newest first.
pub(crate) fn pending_confirmations(state: &SharedState) -> Vec<PendingConfirmation> {
    let Ok(conn) = state.db.lock() else {
        return Vec::new();
    };
    conn.prepare(
        "SELECT id, tool_name, description, risk, channel FROM confirmations WHERE confirmed_at IS NULL AND rejected_at IS NULL AND expires_at > ?1 ORDER BY expires_at DESC",
    )
    .and_then(|mut statement| {
        statement
            .query_map(params![now()], |row| {
                Ok(PendingConfirmation {
                    id: row.get(0)?,
                    tool_name: row.get(1)?,
                    description: row.get(2)?,
                    risk: row.get(3)?,
                    channel: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()
    })
    .unwrap_or_default()
}

#[derive(Debug, PartialEq)]
pub(crate) enum ConfirmTarget<'a> {
    Id(String, Option<&'a str>),
    NothingPending,
    Ambiguous,
}

pub(crate) fn pending_list(command: &str, pending: &[PendingConfirmation]) -> String {
    let lines = pending
        .iter()
        .map(|item| {
            let suffix = if item.risk == "dangerous" && command == "/confirm" {
                format!(" {}", item.tool_name)
            } else {
                String::new()
            };
            format!(
                "- `{command} {}{suffix}` — {} ({}, {})",
                item.id, item.description, item.risk, item.channel
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    trf!("Há {} ações esperando confirmação; não vou escolher uma às cegas. Envie o comando da ação certa:\n{lines}", "There are {} actions waiting for confirmation; I will not pick one blindly. Send the command of the right action:\n{lines}",
        pending.len()
    )
}

fn looks_like_id(value: &str) -> bool {
    let first = value.split_whitespace().next().unwrap_or("");
    first.len() == 36 && first.matches('-').count() == 4
}

/// A full id always wins. Otherwise the target must be unambiguous: the one
/// pending action whose tool name was typed (what a `dangerous` one asks
/// for anyway), or the only pending action at all. With several candidates
/// nothing is picked — the user gets the list instead of a blind confirm.
pub(crate) fn resolve_confirm_target<'a>(
    argument: &'a str,
    pending: &[PendingConfirmation],
) -> ConfirmTarget<'a> {
    if looks_like_id(argument) {
        let (id, text) = parse_confirm_command(argument);
        return ConfirmTarget::Id(id.to_string(), text);
    }
    let typed = (!argument.is_empty()).then_some(argument);
    let named: Vec<&PendingConfirmation> = pending
        .iter()
        .filter(|item| typed.is_some_and(|text| item.tool_name.eq_ignore_ascii_case(text)))
        .collect();
    let target = match (named.as_slice(), pending) {
        ([only], _) => Some(*only),
        ([], [only]) => Some(only),
        ([], []) => return ConfirmTarget::NothingPending,
        _ => None,
    };
    match target {
        Some(item) => ConfirmTarget::Id(item.id.clone(), typed),
        None => ConfirmTarget::Ambiguous,
    }
}

pub(crate) fn command_with_optional_argument<'a>(text: &'a str, command: &str) -> Option<&'a str> {
    let (candidate, argument) = match text.split_once(char::is_whitespace) {
        Some((candidate, argument)) => (candidate, argument.trim()),
        None => (text, ""),
    };
    candidate.eq_ignore_ascii_case(command).then_some(argument)
}

/// Splits `/confirm`'s argument into the confirmation id and, for a
/// `dangerous` confirmation, the typed tool name after it — `write` ignores
/// the second part entirely, so this is harmless for the common case.
fn parse_confirm_command(argument: &str) -> (&str, Option<&str>) {
    match argument.split_once(char::is_whitespace) {
        Some((id, rest)) => (id, Some(rest.trim())),
        None => (argument, None),
    }
}

async fn send_text(state: &SharedState, chat_id: &str, text: &str) {
    let html = markdown_to_telegram_html(text);
    for chunk in html
        .chars()
        .collect::<Vec<_>>()
        .chunks(TELEGRAM_MESSAGE_LIMIT)
        .map(|chunk| chunk.iter().collect::<String>())
    {
        if let Err(error) = state.telegram.send_message_html(chat_id, &chunk).await {
            tracing::warn!(error = %error, "Falha ao enviar resposta para o Telegram");
            break;
        }
    }
}

fn telegram_session(state: &SharedState) -> Result<String, rusqlite::Error> {
    let conn = state.db.lock().expect("db mutex poisoned");
    if let Ok(id) = conn.query_row(
        "SELECT id FROM sessions WHERE channel='telegram' ORDER BY updated_at DESC LIMIT 1",
        [],
        |row| row.get::<_, String>(0),
    ) {
        return Ok(id);
    }

    let id = new_id();
    let timestamp = now();
    conn.execute(
        "INSERT INTO sessions (id,title,channel,project_id,status,started_at,ended_at,summary,created_at,updated_at) VALUES (?1,'Telegram','telegram',NULL,'active',?2,NULL,NULL,?2,?2)",
        params![id, timestamp],
    )?;
    Ok(id)
}

pub(crate) fn load_offset(state: &SharedState) -> Option<i64> {
    state
        .db
        .lock()
        .ok()?
        .query_row(
            "SELECT value_json FROM settings WHERE key='telegram.polling.offset'",
            [],
            |row| row.get::<_, String>(0),
        )
        .ok()
        .and_then(|value| serde_json::from_str::<i64>(&value).ok())
}

pub(crate) fn save_offset(state: &SharedState, offset: Option<i64>) {
    let Some(offset) = offset else {
        return;
    };
    if let Ok(conn) = state.db.lock() {
        let _ = conn.execute(
            "INSERT INTO settings (key,value_json,sensitivity,updated_at) VALUES ('telegram.polling.offset',?1,'internal',?2) ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json, updated_at=excluded.updated_at",
            params![json!(offset).to_string(), now()],
        );
    }
}

pub(crate) fn mode_name(mode: LlmMode) -> &'static str {
    match mode {
        LlmMode::Auto => "auto",
        LlmMode::Private => "private",
        LlmMode::Fast => "fast",
        LlmMode::Think => "think",
    }
}

#[cfg(test)]
mod tests {
    use super::{
        command_with_optional_argument, confirmation_buttons, confirmation_shortcut,
        message_from_update, message_id_of, parse_confirm_command, pending_list,
        resolve_confirm_target, ConfirmTarget, IncomingMessage, PendingConfirmation,
    };
    use crate::telegram::markdown_to_telegram_html;
    use serde_json::json;

    #[test]
    fn parse_confirm_command_extracts_only_the_id_for_a_plain_confirm() {
        assert_eq!(parse_confirm_command("abc123"), ("abc123", None));
    }

    #[test]
    fn parse_confirm_command_extracts_the_typed_tool_name_after_the_id() {
        assert_eq!(
            parse_confirm_command("abc123 infra.container_remove"),
            ("abc123", Some("infra.container_remove"))
        );
    }

    #[test]
    fn parse_confirm_command_trims_trailing_whitespace_from_the_typed_text() {
        assert_eq!(
            parse_confirm_command("abc123   infra.container_remove  "),
            ("abc123", Some("infra.container_remove"))
        );
    }

    #[test]
    fn extracts_authorized_message_shape() {
        let update =
            json!({ "update_id": 7, "message": { "chat": { "id": 123 }, "text": " oi " } });
        assert_eq!(
            message_from_update(&update),
            Some(("123".to_string(), IncomingMessage::Text("oi".to_string())))
        );
    }

    #[test]
    fn extracts_voice_message_shape() {
        let update = json!({ "update_id": 8, "message": { "chat": { "id": 123 }, "voice": { "file_id": "voice-file" } } });
        assert_eq!(
            message_from_update(&update),
            Some((
                "123".to_string(),
                IncomingMessage::Audio("voice-file".to_string())
            ))
        );
    }

    #[test]
    fn ignores_non_text_updates() {
        assert_eq!(message_from_update(&json!({ "update_id": 7 })), None);
        assert_eq!(
            message_from_update(&json!({ "message": { "chat": { "id": 123 } } })),
            None
        );
    }

    #[test]
    fn formats_markdown_for_telegram_html() {
        assert_eq!(
            markdown_to_telegram_html("- **Sistema:** funcionando\nVeja `status`."),
            "- <b>Sistema:</b> funcionando\nVeja <code>status</code>."
        );
    }

    #[test]
    fn write_confirmations_get_both_buttons_and_dangerous_only_reject() {
        let both = confirmation_buttons("abc", false);
        assert_eq!(
            both.iter()
                .map(|(_, data)| data.as_str())
                .collect::<Vec<_>>(),
            ["c:abc", "r:abc"]
        );
        let only_reject = confirmation_buttons("abc", true);
        assert_eq!(only_reject.len(), 1);
        assert_eq!(only_reject[0].1, "r:abc");
    }

    #[test]
    fn reads_the_message_id_to_react_to() {
        let update = json!({ "update_id": 1, "message": { "message_id": 42, "chat": { "id": 1 }, "text": "oi" } });
        assert_eq!(message_id_of(&update), Some(42));
    }

    fn pending(id: &str, tool_name: &str, risk: &str, channel: &str) -> PendingConfirmation {
        PendingConfirmation {
            id: id.to_string(),
            tool_name: tool_name.to_string(),
            description: format!("Confirmar {tool_name}"),
            risk: risk.to_string(),
            channel: channel.to_string(),
        }
    }

    #[test]
    fn bare_confirm_targets_the_only_pending_action_from_any_channel() {
        let only = [pending("a", "task.create", "write", "desktop")];
        assert_eq!(
            command_with_optional_argument("/confirm", "/confirm"),
            Some("")
        );
        assert_eq!(
            resolve_confirm_target("", &only),
            ConfirmTarget::Id("a".to_string(), None)
        );
    }

    #[test]
    fn never_confirms_blindly_with_several_pending_actions() {
        let several = [
            pending("a", "task.create", "write", "desktop"),
            pending("b", "obsidian.write_note", "write", "telegram"),
        ];
        assert_eq!(
            resolve_confirm_target("", &several),
            ConfirmTarget::Ambiguous
        );
        assert_eq!(
            resolve_confirm_target("qualquer coisa", &several),
            ConfirmTarget::Ambiguous
        );
    }

    #[test]
    fn the_typed_tool_name_picks_among_several_and_rides_along_as_confirm_text() {
        let several = [
            pending("a", "task.create", "write", "desktop"),
            pending("b", "infra.container_remove", "dangerous", "desktop"),
        ];
        assert_eq!(
            resolve_confirm_target("infra.container_remove", &several),
            ConfirmTarget::Id("b".to_string(), Some("infra.container_remove"))
        );
    }

    #[test]
    fn two_pending_actions_of_the_same_tool_stay_ambiguous() {
        let twins = [
            pending("a", "task.create", "write", "desktop"),
            pending("b", "task.create", "write", "telegram"),
        ];
        assert_eq!(
            resolve_confirm_target("task.create", &twins),
            ConfirmTarget::Ambiguous
        );
    }

    #[test]
    fn reports_when_nothing_is_pending() {
        assert_eq!(
            resolve_confirm_target("", &[]),
            ConfirmTarget::NothingPending
        );
    }

    #[test]
    fn a_full_id_still_works() {
        let id = "cebb0863-ae6c-4f97-9702-c5ea2b5256b2";
        assert_eq!(
            resolve_confirm_target(id, &[]),
            ConfirmTarget::Id(id.to_string(), None)
        );
        assert_eq!(
            resolve_confirm_target(&format!("{id} infra.container_remove"), &[]),
            ConfirmTarget::Id(id.to_string(), Some("infra.container_remove"))
        );
    }

    #[test]
    fn the_pending_list_asks_dangerous_actions_for_the_typed_tool_name() {
        let list = pending_list(
            "/confirm",
            &[
                pending("a", "task.create", "write", "desktop"),
                pending("b", "infra.container_remove", "dangerous", "telegram"),
            ],
        );
        assert!(list.contains("`/confirm a` — Confirmar task.create (write, desktop)"));
        assert!(list.contains("`/confirm b infra.container_remove`"));
        let reject = pending_list(
            "/reject",
            &[pending(
                "b",
                "infra.container_remove",
                "dangerous",
                "telegram",
            )],
        );
        assert!(reject.contains("`/reject b` —"));
    }

    #[test]
    fn confirm_and_reject_phrases_act_like_the_commands() {
        assert_eq!(confirmation_shortcut("Lumard, confirma"), Some("/confirm"));
        assert_eq!(confirmation_shortcut("lumard confirma"), Some("/confirm"));
        assert_eq!(confirmation_shortcut("confirma"), Some("/confirm"));
        assert_eq!(confirmation_shortcut("Lumard, rejeita"), Some("/reject"));
        assert_eq!(confirmation_shortcut("/confirm abc"), None);
        assert_eq!(
            confirmation_shortcut("confirma que eu fui almoçar e bati o ponto"),
            None
        );
        assert_eq!(confirmation_shortcut("que horas são?"), None);
    }

    use super::{
        is_polling_active, load_offset, process_single_update, reset_polling_for_tests,
        save_offset, start, stop_polling, ProcessUpdateOutcome,
    };
    use crate::config::Config;
    use crate::events::bus::EventBus;
    use crate::local::terminal::TerminalManager;
    use crate::obsidian::ObsidianClient;
    use crate::server::AppState;
    use crate::telegram::TelegramClient;
    use crate::tool_sdk::ToolRegistry;
    use crate::util::now;
    use rusqlite::params;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    fn test_state() -> crate::server::SharedState {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("lumard.db");
        std::mem::forget(dir);
        let conn = crate::db::open(&db_path).expect("open db");
        let timestamp = now();
        conn.execute(
            "INSERT INTO sessions (id, title, channel, status, started_at, created_at, updated_at) VALUES ('telegram_test', 'Telegram', 'telegram', 'active', ?1, ?1, ?1)",
            params![timestamp],
        )
        .unwrap();
        let mut config = Config::test_default();
        config.telegram_bot_token = "fake-token".to_string();
        config.telegram_chat_id = "123".to_string();
        Arc::new(AppState {
            token: "test".to_string(),
            db: Arc::new(Mutex::new(conn)),
            bus: EventBus::new(),
            config: config.clone(),
            tools: ToolRegistry::new(),
            llm: Arc::new(crate::llm::LlmRouter::new(config.clone())),
            generation_flags: Arc::new(Mutex::new(HashMap::new())),
            terminals: TerminalManager::default(),
            obsidian: ObsidianClient::from_config(&config),
            telegram: TelegramClient::from_config(&config),
            browser: crate::browser::BrowserClient::from_config(&config),
            infra: crate::infra::InfraHub::disabled(),
            skills: crate::skills::SkillIndex::empty(),
            session_locked: Arc::new(|| false),
        })
    }

    #[test]
    fn save_and_load_offset_roundtrip() {
        let state = test_state();
        assert_eq!(load_offset(&state), None);
        save_offset(&state, Some(500));
        assert_eq!(load_offset(&state), Some(500));
        save_offset(&state, Some(501));
        assert_eq!(load_offset(&state), Some(501));
    }

    #[tokio::test]
    async fn duplicate_update_is_skipped_and_not_reprocessed() {
        let state = test_state();
        let mut offset = None;
        let update = json!({
            "update_id": 100,
            "message": {
                "message_id": 1,
                "chat": { "id": 123 },
                "text": "/help"
            }
        });

        let first = process_single_update(&state, &update, &mut offset).await;
        assert_eq!(first, Some(ProcessUpdateOutcome::Processed(100)));
        assert_eq!(offset, Some(101));
        assert_eq!(load_offset(&state), Some(101));

        // Delivering the same update_id again must be recognized as duplicate and skipped:
        let second = process_single_update(&state, &update, &mut offset).await;
        assert_eq!(second, Some(ProcessUpdateOutcome::SkippedDuplicate(100)));
        // Offset remains at 101, no second processing:
        assert_eq!(offset, Some(101));
    }

    #[tokio::test]
    async fn process_restart_preserves_offset_and_skips_redelivered_update() {
        let state = test_state();
        let mut initial_offset = None;
        let update_100 = json!({
            "update_id": 100,
            "message": {
                "message_id": 1,
                "chat": { "id": 123 },
                "text": "/help"
            }
        });

        let outcome = process_single_update(&state, &update_100, &mut initial_offset).await;
        assert_eq!(outcome, Some(ProcessUpdateOutcome::Processed(100)));
        assert_eq!(load_offset(&state), Some(101));

        // Simulate server restart: new loop reads persisted offset from DB
        let mut restarted_offset = load_offset(&state);
        assert_eq!(restarted_offset, Some(101));

        // Telegram re-delivers update 100 because Telegram offset was not yet confirmed:
        let redelivery = process_single_update(&state, &update_100, &mut restarted_offset).await;
        assert_eq!(
            redelivery,
            Some(ProcessUpdateOutcome::SkippedDuplicate(100))
        );

        // Valid subsequent update 101 arrives and is processed normally:
        let update_101 = json!({
            "update_id": 101,
            "message": {
                "message_id": 2,
                "chat": { "id": 123 },
                "text": "/help"
            }
        });
        let next_outcome = process_single_update(&state, &update_101, &mut restarted_offset).await;
        assert_eq!(next_outcome, Some(ProcessUpdateOutcome::Processed(101)));
        assert_eq!(restarted_offset, Some(102));
        assert_eq!(load_offset(&state), Some(102));
    }

    #[test]
    fn a_confirmation_id_is_prompted_once_and_distinct_ids_each_get_a_prompt() {
        let mut prompted = std::collections::HashSet::new();
        assert!(super::should_prompt_confirmation(&mut prompted, "a"));
        assert!(!super::should_prompt_confirmation(&mut prompted, "a"));
        assert!(super::should_prompt_confirmation(&mut prompted, "b"));
    }

    #[tokio::test]
    async fn polling_start_is_idempotent() {
        reset_polling_for_tests();
        assert!(!is_polling_active());

        let state = test_state();
        start(state.clone());
        assert!(is_polling_active());

        // Second call must be rejected idempotently without spawning another poller:
        start(state.clone());
        assert!(is_polling_active());

        stop_polling();
        assert!(!is_polling_active());
    }

    #[tokio::test]
    async fn batch_updates_processed_in_order_without_loss() {
        let state = test_state();
        let mut offset = None;

        for id in 50..53 {
            let update = json!({
                "update_id": id,
                "message": {
                    "message_id": id,
                    "chat": { "id": 123 },
                    "text": "/help"
                }
            });
            let outcome = process_single_update(&state, &update, &mut offset).await;
            assert_eq!(outcome, Some(ProcessUpdateOutcome::Processed(id)));
        }

        assert_eq!(offset, Some(53));
        assert_eq!(load_offset(&state), Some(53));
    }
}
