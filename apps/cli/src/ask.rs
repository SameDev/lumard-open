use lumard_language::{tr, trf};
use std::io::Write;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

use crate::api::Api;
use crate::render::{dim, short_id};

const REPLY_TIMEOUT: Duration = Duration::from_secs(240);

#[derive(Debug, PartialEq)]
pub enum Step {
    Text(String),
    Tool(String),
    ToolFinished {
        name: String,
        ok: bool,
        summary: String,
    },
    ActivityTick,
    Pending {
        id: String,
        message: String,
    },
    SessionTitle(String),
    Done(String),
    Failed(String),
    Ignore,
}

/// One event from the Core's socket, as it matters to a chat on this session.
pub fn interpret(raw: &str, session_id: &str) -> Step {
    let Ok(event) = serde_json::from_str::<Value>(raw) else {
        return Step::Ignore;
    };
    if event.get("sessionId").and_then(Value::as_str) != Some(session_id) {
        return Step::Ignore;
    }
    let payload = event.get("payload").cloned().unwrap_or(Value::Null);
    let text = |key: &str| {
        payload
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    match event.get("type").and_then(Value::as_str).unwrap_or("") {
        "assistant.token" => Step::Text(text("token")),
        "tool.started" => Step::Tool(if text("tool").is_empty() {
            text("toolName")
        } else {
            text("tool")
        }),
        "tool.completed" | "tool.failed" => Step::ToolFinished {
            name: text("tool"),
            ok: event.get("type").and_then(Value::as_str) == Some("tool.completed"),
            summary: text("summary"),
        },
        "system.notification" if payload.get("confirmation") == Some(&Value::Bool(true)) => {
            Step::Pending {
                id: text("confirmationId"),
                message: text("message"),
            }
        }
        "assistant.message.completed" => Step::Done(text("content")),
        "session.title.updated" => Step::SessionTitle(text("title")),
        "assistant.message.failed" => Step::Failed(text("message")),
        _ => Step::Ignore,
    }
}

/// What still has to be printed once the final, verified reply is known:
/// rounds are shown as they stream, and the final text may add a note.
pub fn remainder(printed: &str, final_content: &str) -> String {
    let printed = printed.trim();
    match final_content.trim().strip_prefix(printed) {
        Some(rest) => rest.trim().to_string(),
        None if printed.is_empty() => final_content.trim().to_string(),
        None => String::new(),
    }
}

pub async fn new_session(api: &Api) -> Result<String, String> {
    let session = api
        .post(
            "/v1/sessions",
            json!({ "title": "Nova conversa", "channel": "cli" }),
        )
        .await?;
    session
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| tr("resposta sem id de sessão", "answer without a session id").to_string())
}

pub struct Answer {
    pub pending: Vec<(String, String)>,
    pub content: String,
}

pub async fn ask(api: &Api, session_id: &str, content: &str, mode: &str) -> Result<Answer, String> {
    let mut printed = String::new();
    ask_with(api, session_id, content, mode, |step| match step {
        Step::Text(text) => {
            if !printed.is_empty() {
                println!("\n");
                printed.push_str("\n\n");
            }
            print!("{text}");
            let _ = std::io::stdout().flush();
            printed.push_str(text);
        }
        Step::Tool(name) => eprintln!("{}", dim(&format!("· {name}"))),
        Step::Done(content) => {
            let rest = remainder(&printed, content);
            if !rest.is_empty() {
                if !printed.is_empty() {
                    println!("\n");
                }
                print!("{rest}");
            }
            println!();
        }
        _ => {}
    })
    .await
}

pub async fn ask_with(
    api: &Api,
    session_id: &str,
    content: &str,
    mode: &str,
    mut on_step: impl FnMut(&Step),
) -> Result<Answer, String> {
    let socket_url = format!("{}/v1/events", api.settings.url.replacen("http", "ws", 1));
    let mut request = socket_url
        .into_client_request()
        .map_err(|error| error.to_string())?;
    request.headers_mut().insert(
        "authorization",
        format!("Bearer {}", api.settings.token)
            .parse()
            .map_err(|_| tr("token inválido", "invalid token").to_string())?,
    );
    let (mut socket, _) = tokio_tungstenite::connect_async(request)
        .await
        .map_err(|error| {
            trf!(
                "não consegui abrir o canal de eventos: {error}",
                "could not open the event channel: {error}"
            )
        })?;

    api.post(
        &format!("/v1/conversations/{session_id}/messages"),
        json!({ "content": content, "mode": mode, "images": [], "voice": false }),
    )
    .await?;

    let mut pending: Vec<(String, String)> = Vec::new();
    let deadline = tokio::time::Instant::now() + REPLY_TIMEOUT;
    let mut activity_tick = tokio::time::interval(Duration::from_millis(120));
    activity_tick.tick().await;
    loop {
        let next = tokio::select! {
            _ = activity_tick.tick() => {
                on_step(&Step::ActivityTick);
                continue;
            }
            next = tokio::time::timeout_at(deadline, socket.next()) => {
                next.map_err(|_| tr("o Lumard não terminou a resposta a tempo", "Lumard did not finish the answer in time").to_string())?
            }
        };
        let Some(message) = next else {
            return Err(tr(
                "o canal de eventos fechou antes do fim da resposta",
                "the event channel closed before the end of the answer",
            )
            .to_string());
        };
        let Message::Text(raw) = message.map_err(|error| error.to_string())? else {
            continue;
        };
        let step = interpret(&raw, session_id);
        on_step(&step);
        match step {
            Step::Text(_)
            | Step::Tool(_)
            | Step::ToolFinished { .. }
            | Step::ActivityTick
            | Step::SessionTitle(_) => {}
            Step::Pending { id, message } => pending.push((id, message)),
            Step::Done(content) => {
                return Ok(Answer { pending, content });
            }
            Step::Failed(message) => {
                return Err(trf!(
                    "o Lumard não conseguiu responder: {message}",
                    "Lumard could not answer: {message}"
                ))
            }
            Step::Ignore => {}
        }
    }
}

pub fn print_pending(answer: &Answer) {
    for (id, message) in &answer.pending {
        eprintln!(
            "{}",
            dim(&trf!(
                "⏳ aguardando GO ({}): {message}  →  lumard go {}",
                "⏳ waiting for GO ({}): {message}  →  lumard go {}",
                short_id(id),
                short_id(id)
            ))
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(kind: &str, session: &str, payload: Value) -> String {
        json!({ "eventId": "e", "timestamp": "t", "type": kind, "sessionId": session, "payload": payload }).to_string()
    }

    #[test]
    fn follows_only_this_sessions_events() {
        assert_eq!(
            interpret(
                &event("assistant.token", "s1", json!({ "token": "Oi" })),
                "s1"
            ),
            Step::Text("Oi".into())
        );
        assert_eq!(
            interpret(
                &event("assistant.token", "s2", json!({ "token": "Oi" })),
                "s1"
            ),
            Step::Ignore
        );
        assert_eq!(interpret("não é json", "s1"), Step::Ignore);
        assert_eq!(
            interpret(&event("voice.state", "s1", json!({})), "s1"),
            Step::Ignore
        );
    }

    #[test]
    fn reads_tools_confirmations_and_the_end() {
        assert_eq!(
            interpret(
                &event("tool.started", "s1", json!({ "toolName": "infra.status" })),
                "s1"
            ),
            Step::Tool("infra.status".into())
        );
        assert_eq!(
            interpret(
                &event(
                    "system.notification",
                    "s1",
                    json!({ "confirmation": true, "confirmationId": "c1", "message": "Parar x" })
                ),
                "s1"
            ),
            Step::Pending {
                id: "c1".into(),
                message: "Parar x".into()
            }
        );
        assert_eq!(
            interpret(
                &event("system.notification", "s1", json!({ "alert": true })),
                "s1"
            ),
            Step::Ignore
        );
        assert_eq!(
            interpret(
                &event(
                    "assistant.message.completed",
                    "s1",
                    json!({ "content": "fim" })
                ),
                "s1"
            ),
            Step::Done("fim".into())
        );
        assert_eq!(
            interpret(
                &event(
                    "assistant.message.failed",
                    "s1",
                    json!({ "message": "quota" })
                ),
                "s1"
            ),
            Step::Failed("quota".into())
        );
    }

    #[test]
    fn prints_only_what_the_final_reply_adds() {
        assert_eq!(
            remainder(
                "Vou checar.",
                "Vou checar.\n\nNota: aguardando confirmação."
            ),
            "Nota: aguardando confirmação."
        );
        assert_eq!(remainder("Pronto.", "Pronto."), "");
        assert_eq!(remainder("", "Resposta inteira."), "Resposta inteira.");
        assert_eq!(remainder("texto diferente", "outra coisa"), "");
    }
}
