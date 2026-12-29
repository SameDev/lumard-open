use axum::body::Bytes;
use axum::extract::State;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{DateTime, Duration as ChronoDuration, NaiveDate, Utc};
use lumard_language::{tr, trf};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::sync::broadcast;

use super::error::ApiError;
use super::publish_event;
use super::routes_confirmations::{confirm_voice_id, reject_id};
use super::routes_memories::{create_memory, CreateMemoryInput};
use super::routes_sessions::{enqueue_message, SendMessageInput};
use super::routes_tools::execute_audited_tool;
use super::SharedState;
use crate::events::bus::LumardEvent;
use crate::tool_sdk::ToolOutcome;
use crate::tools::local_control::{duck_spotify, DuckSource};
use crate::util::{new_id, now};
use crate::voice;
use crate::voice_intents::{self, VoiceIntent};

fn voice_error(code: &'static str) -> ApiError {
    let message = match code {
        "VOICE_AUDIO_INVALID" => tr(
            "O áudio precisa ser um arquivo WAV válido.",
            "The audio must be a valid WAV file.",
        ),
        "VOICE_STT_NOT_INSTALLED" => tr(
            "O whisper.cpp não está instalado ou configurado.",
            "whisper.cpp is not installed or configured.",
        ),
        "VOICE_STT_MODEL_MISSING" => tr(
            "O modelo do whisper.cpp não está configurado.",
            "The whisper.cpp model is not configured.",
        ),
        "VOICE_TTS_NOT_INSTALLED" => tr(
            "Nenhum sintetizador de voz está instalado ou configurado.",
            "No speech synthesizer is installed or configured.",
        ),
        "VOICE_TTS_MODEL_MISSING" => tr(
            "O modelo de voz não está configurado.",
            "The voice model is not configured.",
        ),
        "VOICE_TTS_FAILED" => tr(
            "Não foi possível sintetizar a fala.",
            "Could not synthesize the speech.",
        ),
        _ => tr(
            "Não foi possível transcrever o áudio.",
            "Could not transcribe the audio.",
        ),
    };
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, code, message)
}

pub async fn transcribe(
    State(state): State<SharedState>,
    body: Bytes,
) -> Result<Json<serde_json::Value>, ApiError> {
    if body.len() > 5_000_000 || !voice::valid_wav(&body) {
        return Err(ApiError::bad_request(
            "VOICE_AUDIO_INVALID",
            tr(
                "O áudio precisa ser um arquivo WAV válido.",
                "The audio must be a valid WAV file.",
            ),
        ));
    }
    let text = voice::transcribe(body.to_vec(), &state.config)
        .await
        .map_err(voice_error)?;
    Ok(Json(json!({ "text": text })))
}

#[derive(Debug, Deserialize)]
pub struct SpeakInput {
    pub text: String,
}

pub async fn speak(
    State(state): State<SharedState>,
    Json(input): Json<SpeakInput>,
) -> Result<Response, ApiError> {
    let text = input.text.trim().to_string();
    if text.is_empty() || text.chars().count() > 4_000 {
        return Err(ApiError::invalid_request(tr(
            "text deve ter entre 1 e 4000 caracteres",
            "text must have between 1 and 4000 characters",
        )));
    }
    let (audio, mime) = voice::synthesize(text, &state.config)
        .await
        .map_err(voice_error)?;
    let mut response = audio.into_response();
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    Ok(response)
}

const VOICE_SESSION_IDLE_MINUTES: i64 = 30;
const VOICE_REPLY_TIMEOUT: Duration = Duration::from_secs(120);
const VOICE_STATES: [&str; 5] = ["idle", "listening", "thinking", "speaking", "muted"];

#[derive(Debug, Deserialize)]
pub struct VoiceTurnInput {
    pub text: String,
}

#[derive(Debug, PartialEq)]
struct VoiceTurnReply {
    reply: String,
    confirmations: Vec<Value>,
    completed: bool,
    streamed: bool,
}

fn voice_session(state: &SharedState) -> Result<String, rusqlite::Error> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let cutoff = (Utc::now() - ChronoDuration::minutes(VOICE_SESSION_IDLE_MINUTES)).to_rfc3339();
    if let Some(id) = conn
        .query_row(
            "SELECT id FROM sessions WHERE channel='voice' AND updated_at >= ?1 ORDER BY updated_at DESC LIMIT 1",
            params![cutoff],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    {
        return Ok(id);
    }
    let id = new_id();
    let timestamp = now();
    conn.execute(
        "INSERT INTO sessions (id,title,channel,project_id,status,started_at,ended_at,summary,created_at,updated_at) VALUES (?1,'Conversa por voz','voice',NULL,'active',?2,NULL,NULL,?2,?2)",
        params![id, timestamp],
    )?;
    Ok(id)
}

/// The raw provider error ("OpenAI (You have no credits…) HTTP 429") is
/// noise read aloud; say what happened in one sentence and leave the detail
/// in the voice session for the desktop.
fn spoken_failure(message: &str) -> String {
    let lower = message.to_lowercase();
    let reason = if ["quota", "credit", "billing"]
        .iter()
        .any(|word| lower.contains(word))
    {
        tr(
            "os modelos na nuvem estão sem crédito ou sem cota",
            "the cloud models are out of credit or quota",
        )
    } else if lower.contains("error sending request") || lower.contains("timed out") {
        tr(
            "o modelo não respondeu a tempo",
            "the model did not answer in time",
        )
    } else {
        tr("nenhum modelo respondeu", "no model answered")
    };
    trf!(
        "Não consegui responder agora: {reason}. O detalhe ficou na conversa de voz.",
        "I could not answer now: {reason}. The detail is in the voice conversation."
    )
}

async fn await_turn_reply(
    events: &mut broadcast::Receiver<LumardEvent>,
    session_id: &str,
    on_sentence: &mut (dyn FnMut(&str) + Send),
) -> VoiceTurnReply {
    let mut confirmations = Vec::new();
    let mut streamed_sentences = 0usize;
    let outcome = tokio::time::timeout(VOICE_REPLY_TIMEOUT, async {
        loop {
            match events.recv().await {
                Ok(event) if event.session_id.as_deref() == Some(session_id) => {
                    match event.kind.as_str() {
                        "system.notification"
                            if event.payload.get("confirmation") == Some(&Value::Bool(true)) =>
                        {
                            confirmations.push(json!({
                                "id": event.payload.get("confirmationId").cloned().unwrap_or(Value::Null),
                                "toolName": event.payload.get("toolName").cloned().unwrap_or(Value::Null),
                                "message": event.payload.get("message").cloned().unwrap_or(Value::Null),
                            }));
                        }
                        "assistant.sentence" => {
                            if let Some(text) = event.payload.get("text").and_then(Value::as_str) {
                                streamed_sentences += 1;
                                on_sentence(text);
                            }
                        }
                        "assistant.message.completed" => {
                            return event
                                .payload
                                .get("content")
                                .and_then(Value::as_str)
                                .unwrap_or(tr("Não recebi conteúdo na resposta.", "I got no content in the answer."))
                                .to_string();
                        }
                        "assistant.message.failed" => {
                            return spoken_failure(
                                event
                                    .payload
                                    .get("message")
                                    .and_then(Value::as_str)
                                    .unwrap_or(""),
                            );
                        }
                        _ => {}
                    }
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => {
                    return tr("O canal de eventos foi encerrado.", "The event channel was closed.").to_string();
                }
            }
        }
    })
    .await;
    match outcome {
        Ok(reply) => VoiceTurnReply {
            streamed: streamed_sentences > 0 && !reply.starts_with(tr("Não consegui responder agora", "I could not answer now")),
            reply,
            confirmations,
            completed: true,
        },
        Err(_) => VoiceTurnReply {
            reply: tr("Ainda estou trabalhando nisso. A resposta vai aparecer na conversa de voz quando terminar.", "I am still working on it. The answer will show up in the voice conversation when it is done.").to_string(),
            confirmations,
            completed: false,
            streamed: false,
        },
    }
}

pub async fn turn(
    State(state): State<SharedState>,
    Json(input): Json<VoiceTurnInput>,
) -> Result<Json<Value>, ApiError> {
    let text = input.text.trim().to_string();
    if text.is_empty() || text.chars().count() > 4_000 {
        return Err(ApiError::invalid_request(tr(
            "text deve ter entre 1 e 4000 caracteres",
            "text must have between 1 and 4000 characters",
        )));
    }
    let session_id = voice_session(&state)?;
    let images = match fast_intent(&state, &text) {
        Some(VoiceIntent::ScreenToday | VoiceIntent::ScreenNow)
            if snapshot_denial(&state).is_none() =>
        {
            snapshot_images(&state, &session_id).await
        }
        Some(intent) => {
            let reply = run_intent(&state, &session_id, &text, intent).await?;
            return Ok(Json(json!({
                "sessionId": session_id,
                "reply": reply,
                "confirmations": [],
                "completed": true,
            })));
        }
        None => Vec::new(),
    };
    let mut events = state.bus.subscribe();
    enqueue_message(
        state.clone(),
        session_id.clone(),
        SendMessageInput {
            content: text,
            mode: Some(if images.is_empty() { "fast" } else { "auto" }.to_string()),
            provider_id: None,
            model: None,
            images,
            voice: true,
        },
    )
    .await?;
    let result = await_turn_reply(&mut events, &session_id, &mut |_| {}).await;
    Ok(Json(json!({
        "sessionId": session_id,
        "reply": result.reply,
        "confirmations": result.confirmations,
        "completed": result.completed,
    })))
}

/// Same turn as `turn`, answered as newline-delimited JSON so lumard-ear can
/// start talking on the first finished sentence: `{"type":"sentence"}` lines
/// while the model writes, then one `{"type":"done"}` with the full reply,
/// the pending confirmations and `streamed` (true when the sentences already
/// carried the whole reply, so the ear must not say it again).
pub async fn turn_stream(
    State(state): State<SharedState>,
    Json(input): Json<VoiceTurnInput>,
) -> Result<Response, ApiError> {
    let text = input.text.trim().to_string();
    if text.is_empty() || text.chars().count() > 4_000 {
        return Err(ApiError::invalid_request(tr(
            "text deve ter entre 1 e 4000 caracteres",
            "text must have between 1 and 4000 characters",
        )));
    }
    let session_id = voice_session(&state)?;
    let (lines, receiver) = tokio::sync::mpsc::unbounded_channel::<String>();
    let intent = fast_intent(&state, &text);
    if let Some(intent) = intent.filter(|intent| {
        !matches!(intent, VoiceIntent::ScreenToday | VoiceIntent::ScreenNow)
            || snapshot_denial(&state).is_some()
    }) {
        let reply = run_intent(&state, &session_id, &text, intent).await?;
        let _ = lines.send(done_line(&reply, &[], true, false));
    } else {
        let images = if crate::voice_snapshot::is_request(&text) {
            snapshot_images(&state, &session_id).await
        } else {
            Vec::new()
        };
        let mut events = state.bus.subscribe();
        enqueue_message(
            state.clone(),
            session_id.clone(),
            SendMessageInput {
                content: text,
                mode: Some(if images.is_empty() { "fast" } else { "auto" }.to_string()),
                provider_id: None,
                model: None,
                images,
                voice: true,
            },
        )
        .await?;
        tokio::spawn(async move {
            let sentence_lines = lines.clone();
            let result = await_turn_reply(&mut events, &session_id, &mut |sentence| {
                let _ = sentence_lines.send(format!(
                    "{}\n",
                    json!({ "type": "sentence", "text": sentence })
                ));
            })
            .await;
            let _ = lines.send(done_line(
                &result.reply,
                &result.confirmations,
                result.completed,
                result.streamed,
            ));
        });
    }
    let body = axum::body::Body::from_stream(futures_util::stream::unfold(
        receiver,
        |mut receiver| async move {
            receiver.recv().await.map(|line| {
                (
                    Ok::<_, std::convert::Infallible>(Bytes::from(line)),
                    receiver,
                )
            })
        },
    ));
    Ok((
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/x-ndjson"),
        )],
        body,
    )
        .into_response())
}

fn done_line(reply: &str, confirmations: &[Value], completed: bool, streamed: bool) -> String {
    format!(
        "{}\n",
        json!({
            "type": "done",
            "reply": reply,
            "confirmations": confirmations,
            "completed": completed,
            "streamed": streamed,
        })
    )
}

pub async fn cancel(State(state): State<SharedState>) -> Result<Json<Value>, ApiError> {
    let session_id = {
        let conn = state.db.lock().expect("db mutex poisoned");
        conn.query_row(
            "SELECT id FROM sessions WHERE channel='voice' ORDER BY updated_at DESC LIMIT 1",
            [],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    };
    let flag = session_id.and_then(|id| {
        state
            .generation_flags
            .lock()
            .expect("generation mutex poisoned")
            .get(&id)
            .cloned()
    });
    let cancelled = flag.is_some_and(|flag| {
        flag.store(false, std::sync::atomic::Ordering::Relaxed);
        true
    });
    Ok(Json(json!({ "cancelled": cancelled })))
}

pub(crate) fn store_message(
    state: &SharedState,
    session_id: &str,
    role: &str,
    content: &str,
) -> Result<(), rusqlite::Error> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let timestamp = now();
    let provider = (role == "assistant").then_some("Lumard");
    let model = (role == "assistant").then_some(tr("atalho de voz", "voice shortcut"));
    let message_id = new_id();
    conn.execute(
        "INSERT INTO messages (id,session_id,role,content,provider,model,token_usage_json,attachments_json,created_at) VALUES (?1,?2,?3,?4,?5,?6,NULL,NULL,?7)",
        params![message_id, session_id, role, content, provider, model, timestamp],
    )?;
    if role == "user" {
        crate::shadow::record_user_message(&conn, &message_id, session_id, content);
    }
    conn.execute(
        "UPDATE sessions SET updated_at=?1 WHERE id=?2",
        params![timestamp, session_id],
    )?;
    Ok(())
}

/// Built-in commands first; then the phrases of the user's own protocols.
fn fast_intent(state: &SharedState, text: &str) -> Option<VoiceIntent> {
    voice_intents::parse(text).or_else(|| {
        let conn = state.db.lock().ok()?;
        crate::custom_protocols::match_phrase(&conn, text)
            .map(|id| VoiceIntent::CustomProtocol { id })
    })
}

fn snapshot_denial(state: &SharedState) -> Option<&'static str> {
    if (state.session_locked)() {
        Some(tr(
            "A tela está bloqueada; desbloqueie-a para eu poder vê-la.",
            "The screen is locked; unlock it so I can see it.",
        ))
    } else if super::routes_terminals::enabled(state).is_err() {
        Some(tr(
            "Ative o Controle local nas Configurações para eu poder ver a tela.",
            "Turn on Local control in Settings so I can see the screen.",
        ))
    } else {
        None
    }
}

async fn snapshot_images(state: &SharedState, session_id: &str) -> Vec<crate::llm::LlmImage> {
    match crate::voice_snapshot::capture_screen().await {
        Ok(image) => {
            publish_event(
                state,
                LumardEvent::new(
                    "voice.screen_captured",
                    Some(session_id.to_string()),
                    json!({ "fileName": "tela-agora.png" }),
                ),
            );
            vec![image]
        }
        Err(error) => {
            tracing::warn!(error = %error, "não consegui capturar a tela para o turno de voz");
            publish_event(
                state,
                LumardEvent::new(
                    "voice.screen_capture_failed",
                    Some(session_id.to_string()),
                    json!({ "reason": error }),
                ),
            );
            Vec::new()
        }
    }
}

/// Runs a recognized command straight through the audited tool path (same
/// local-control gate, same `tool_calls` row and events as an agent call)
/// and answers with one short sentence, recording both sides in the voice
/// session so the conversation history stays truthful.
async fn run_intent(
    state: &SharedState,
    session_id: &str,
    text: &str,
    intent: VoiceIntent,
) -> Result<String, ApiError> {
    store_message(state, session_id, "user", text)?;
    let direct_reply = match &intent {
        VoiceIntent::Confirm(accept) => Some(answer_confirmation(state, *accept).await),
        VoiceIntent::Sitrep => {
            let report = crate::sitrep::build_sitrep(&state.db).await;
            Some(report.spoken)
        }
        VoiceIntent::ScreenToday | VoiceIntent::ScreenNow => Some(
            snapshot_denial(state)
                .unwrap_or(tr(
                    "Não consegui preparar a captura da tela.",
                    "I could not prepare the screen capture.",
                ))
                .to_string(),
        ),
        VoiceIntent::CustomProtocol { id } => Some(
            crate::custom_protocols::run(state, id)
                .await
                .map(|run| run.message())
                .unwrap_or_else(|| {
                    tr(
                        "Esse protocolo não existe mais.",
                        "That protocol no longer exists.",
                    )
                    .to_string()
                }),
        ),
        VoiceIntent::Protocol { kind, project } => {
            let kind = match kind.as_str() {
                "fim_de_expediente" => crate::protocols::ProtocolKind::EndOfDay,
                _ => crate::protocols::ProtocolKind::Focus {
                    project: project.clone(),
                },
            };
            let outcome = crate::protocols::run_protocol(&state.db, kind).await;
            Some(outcome.message)
        }
        other => data_intent_reply(state, session_id, other).await,
    };
    if let Some(reply) = direct_reply {
        store_message(state, session_id, "assistant", &reply)?;
        publish_event(
            state,
            LumardEvent::new(
                "assistant.message.completed",
                Some(session_id.to_string()),
                json!({ "content": reply, "provider": "Lumard", "model": tr("atalho de voz", "voice shortcut") }),
            ),
        );
        return Ok(reply);
    }
    let Some((tool, input)) = intent_tool(&intent) else {
        return Ok(tr(
            "Essa ação não está disponível agora.",
            "That action is not available now.",
        )
        .to_string());
    };
    let outcome = execute_audited_tool(
        state,
        tool,
        input,
        Some(session_id.to_string()),
        None,
        false,
    )
    .await;
    let reply = intent_reply(&intent, outcome.map(|(_, outcome)| outcome));
    store_message(state, session_id, "assistant", &reply)?;
    publish_event(
        state,
        LumardEvent::new(
            "assistant.message.completed",
            Some(session_id.to_string()),
            json!({ "content": reply, "provider": "Lumard", "model": tr("atalho de voz", "voice shortcut") }),
        ),
    );
    Ok(reply)
}

fn intent_tool(intent: &VoiceIntent) -> Option<(&'static str, Value)> {
    Some(match intent {
        VoiceIntent::PlayTrack(query) => ("media.play_track", json!({ "track": query })),
        VoiceIntent::PlayPlaylist(name) => ("media.play_playlist", json!({ "playlist": name })),
        VoiceIntent::OpenApp(app) => ("desktop.open_app", json!({ "app": app })),
        VoiceIntent::OpenSite { site, query } => {
            ("desktop.open_url", json!({ "site": site, "query": query }))
        }
        VoiceIntent::FocusWindow(query) => ("desktop.focus_window", json!({ "app": query })),
        VoiceIntent::Workspace(number) => ("desktop.set_workspace", json!({ "number": number })),
        VoiceIntent::Media(action) => ("media.control", json!({ "action": action })),
        VoiceIntent::ResumeProject(_) => return None,
        VoiceIntent::Focus(tool) => (tool, json!({})),
        VoiceIntent::Confirm(_)
        | VoiceIntent::Remember { .. }
        | VoiceIntent::Reminder { .. }
        | VoiceIntent::Sitrep
        | VoiceIntent::ScreenToday
        | VoiceIntent::ScreenNow
        | VoiceIntent::Protocol { .. }
        | VoiceIntent::CustomProtocol { .. } => return None,
    })
}

/// The intents that only write the user's own data (a memory, a reminder),
/// shared by the voice route and the Telegram bot: he asked for it in so
/// many words, so it needs no confirmation and no model.
pub(crate) async fn data_intent_reply(
    state: &SharedState,
    session_id: &str,
    intent: &VoiceIntent,
) -> Option<String> {
    match intent {
        VoiceIntent::Remember { content, pending } => {
            Some(save_memory(state, session_id, content, *pending).await)
        }
        VoiceIntent::Reminder { text, due, when } => {
            Some(save_reminder(state, session_id, text, *due, when))
        }
        VoiceIntent::Focus(tool) => Some(focus_reply(state, session_id, tool).await),
        VoiceIntent::ResumeProject(name) => {
            Some(project_resume_reply(state, session_id, name.as_deref()).await)
        }
        _ => None,
    }
}

async fn project_resume_reply(state: &SharedState, session_id: &str, name: Option<&str>) -> String {
    let project_id = if let Some(name) = name {
        let wanted = crate::tool_router::normalize(name);
        let matches = {
            let Ok(conn) = state.db.lock() else {
                return tr(
                    "Não consegui consultar os projetos agora.",
                    "I could not look up the projects now.",
                )
                .to_string();
            };
            let Ok(mut statement) = conn.prepare("SELECT id, name FROM projects") else {
                return tr(
                    "Não consegui consultar os projetos agora.",
                    "I could not look up the projects now.",
                )
                .to_string();
            };
            let Ok(rows) = statement.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            }) else {
                return tr(
                    "Não consegui consultar os projetos agora.",
                    "I could not look up the projects now.",
                )
                .to_string();
            };
            rows.filter_map(Result::ok)
                .filter(|(_, title)| crate::tool_router::normalize(title) == wanted)
                .map(|(id, _)| id)
                .collect::<Vec<_>>()
        };
        match matches.as_slice() {
            [id] => Some(id.clone()),
            [] => {
                return trf!(
                    "Não encontrei o projeto {name}.",
                    "I did not find the project {name}."
                )
            }
            _ => {
                return tr(
                    "Encontrei mais de um projeto com esse nome. Qual deles?",
                    "I found more than one project with that name. Which one?",
                )
                .to_string()
            }
        }
    } else {
        None
    };
    let input = project_id
        .map(|id| json!({ "projectId": id }))
        .unwrap_or_else(|| json!({}));
    let outcome = execute_audited_tool(
        state,
        "project.resume",
        input,
        Some(session_id.to_string()),
        None,
        false,
    )
    .await;
    match outcome.map(|(_, result)| result) {
        Some(ToolOutcome::Ok { data, .. }) => {
            let project = data["projectName"]
                .as_str()
                .unwrap_or(tr("projeto", "project"));
            if let Some(conflict) = data["conflicts"].as_array().and_then(|items| items.first()) {
                let title = conflict["title"]
                    .as_str()
                    .unwrap_or(tr("essa atividade", "that activity"));
                let focus_date = resume_date(&conflict["focus"]["recordedAt"]);
                let task_date = resume_date(&conflict["task"]["updatedAt"]);
                return if conflict["kind"] == "next_step_completed" {
                    trf!("No projeto {project}, encontrei registros divergentes: {title} aparece como próximo passo no foco{focus_date}, mas a tarefa está concluída{task_date}. Você quer refazer essa atividade ou o próximo passo ficou desatualizado?", "In project {project}, I found conflicting records: {title} shows up as the next step in focus{focus_date}, but the task is completed{task_date}. Do you want to redo that activity or is the next step out of date?")
                } else {
                    trf!("No projeto {project}, o foco de {title} foi marcado como concluído{focus_date}, mas a tarefa continua aberta{task_date}. Essa tarefa já terminou ou ainda falta algo?", "In project {project}, the focus on {title} was marked as completed{focus_date}, but the task is still open{task_date}. Is that task finished or is something still missing?")
                };
            }
            let focus_step = data["nextStep"].as_str();
            let task = data["openTasks"].as_array().and_then(|tasks| tasks.first());
            let next = focus_step.or_else(|| task.and_then(|task| task["title"].as_str()));
            let next_source = if focus_step.is_some() {
                trf!(
                    "na sessão de foco{}",
                    "in the focus session{}",
                    resume_date(&data["nextStepSource"]["recordedAt"])
                )
            } else if let Some(task) = task {
                trf!(
                    "na tarefa aberta{}",
                    "in the open task{}",
                    resume_date(&task["updatedAt"])
                )
            } else {
                String::new()
            };
            let decision = data["lastDecision"]["title"].as_str();
            let last = data["lastSession"]["title"].as_str();
            let mut reply = trf!("No projeto {project}, ", "In project {project}, ");
            match (next, decision, last) {
                (Some(next), Some(decision), _) => {
                    reply.push_str(&trf!(
                        "a última decisão foi {decision}, registrada na memória{}",
                        "the last decision was {decision}, recorded in memory{}",
                        resume_date(&data["lastDecision"]["updatedAt"])
                    ));
                    reply.push_str(&trf!(
                        ". O próximo passo é {next}, registrado {next_source}.",
                        ". The next step is {next}, recorded {next_source}."
                    ));
                }
                (Some(next), None, _) => {
                    reply.push_str(&trf!(
                        "o próximo passo é {next}, registrado {next_source}.",
                        "the next step is {next}, recorded {next_source}."
                    ));
                }
                (None, Some(decision), _) => {
                    reply.push_str(&trf!("a última decisão foi {decision}, registrada na memória{}. Ainda não há um próximo passo anotado.", "the last decision was {decision}, recorded in memory{}. There is no next step noted yet.", resume_date(&data["lastDecision"]["updatedAt"])));
                }
                (None, None, Some(last)) => {
                    reply.push_str(&trf!(
                        "a última conversa foi {last}{}. Ainda não há um próximo passo anotado.",
                        "the last conversation was {last}{}. There is no next step noted yet.",
                        resume_date(&data["lastSession"]["updatedAt"])
                    ));
                }
                _ => reply.push_str(tr(
                    "ainda não há um próximo passo registrado.",
                    "there is no next step recorded yet.",
                )),
            }
            let commit_at = data["lastCommit"]["at"].as_str();
            let session_at = data["lastSession"]["updatedAt"].as_str();
            if let Some(commit_at) = commit_at {
                let is_newer = session_at.is_none_or(|session_at| {
                    match (
                        DateTime::parse_from_rfc3339(commit_at),
                        DateTime::parse_from_rfc3339(session_at),
                    ) {
                        (Ok(commit), Ok(session)) => commit > session,
                        _ => false,
                    }
                });
                if is_newer {
                    reply.push_str(&trf!(" Também observei um commit{}{}; isso mostra atividade, mas não confirma que a tarefa foi concluída.", " I also saw a commit{}{}; that shows activity, but does not confirm the task was finished.", resume_date(&data["lastCommit"]["at"]), if session_at.is_some() { tr(" após a última conversa", " after the last conversation") } else { "" }));
                }
            }
            reply
        }
        Some(ToolOutcome::Err { message, .. }) => message,
        None => tr(
            "Não consegui consultar o projeto agora.",
            "I could not look up the project now.",
        )
        .to_string(),
    }
}

fn resume_date(value: &Value) -> String {
    value
        .as_str()
        .and_then(|raw| raw.get(..10))
        .and_then(|date| NaiveDate::parse_from_str(date, "%Y-%m-%d").ok())
        .map(|date| trf!(" em {}", " on {}", date.format(tr("%d/%m/%Y", "%Y-%m-%d"))))
        .unwrap_or_default()
}

/// Pause, resume and "quanto falta" for the focus session, through the
/// audited tool path like any agent call; these are the user's own words and
/// the timer is deterministic, so they need neither a model nor a card.
async fn focus_reply(state: &SharedState, session_id: &str, tool: &str) -> String {
    let outcome = execute_audited_tool(
        state,
        tool,
        json!({}),
        Some(session_id.to_string()),
        None,
        false,
    )
    .await;
    match outcome.map(|(_, outcome)| outcome) {
        Some(ToolOutcome::Ok { summary, .. }) => summary,
        Some(ToolOutcome::Err { message, .. }) => message,
        None => tr(
            "Essa ação não está disponível agora.",
            "That action is not available now.",
        )
        .to_string(),
    }
}

fn save_reminder(
    state: &SharedState,
    session_id: &str,
    text: &str,
    due: chrono::DateTime<chrono::Local>,
    when: &str,
) -> String {
    match crate::reminders::create(state, text, due.with_timezone(&Utc), Some(session_id)) {
        Ok(_) => trf!(
            "Combinado, te lembro {when}: {text}.",
            "Got it, I will remind you {when}: {text}."
        ),
        Err(error) => trf!(
            "Não consegui criar o lembrete: {error}",
            "I could not create the reminder: {error}"
        ),
    }
}

/// Same path as creating a memory in the app — the user said it, so it is
/// his entry, linked back to the voice session it came from.
async fn save_memory(
    state: &SharedState,
    session_id: &str,
    content: &str,
    pending: bool,
) -> String {
    let title: String = content
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or(content)
        .trim()
        .chars()
        .take(60)
        .collect();
    let input = CreateMemoryInput {
        category: if pending { "pending" } else { "knowledge" }.to_string(),
        title,
        content: content.to_string(),
        source_session_id: Some(session_id.to_string()),
    };
    match create_memory(State(state.clone()), Json(input)).await {
        Ok(_) if pending => trf!("Anotado nas pendências: {content}. Se quiser que eu avise num horário, diga \"me lembra às 15h de…\".", "Added to your to-dos: {content}. If you want me to alert you at a time, say \"remind me at 3 pm to…\"."
        ),
        Ok(_) if content.lines().count() > 2 => {
            trf!("Anotado, {} linhas guardadas na memória.", "Noted, {} lines kept in memory.", content.lines().count())
        }
        Ok(_) => trf!("Anotado: {content}.", "Noted: {content}."),
        Err(error) => trf!("Não consegui salvar: {}", "I could not save it: {}", error.message),
    }
}

/// "Lumard, confirma" acts on the newest pending `write` confirmation still
/// inside its TTL — what Lumard just offered or the agent just prepared.
/// Refused while the session is locked, since anyone near the mic could
/// say it.
async fn answer_confirmation(state: &SharedState, accept: bool) -> String {
    if (state.session_locked)() {
        return tr(
            "A tela está bloqueada; confirme pelo desktop ou pelo Telegram.",
            "The screen is locked; confirm on the desktop or on Telegram.",
        )
        .to_string();
    }
    let pending: Option<(String, String)> = {
        let conn = state.db.lock().expect("db mutex poisoned");
        conn.query_row(
            "SELECT id, description FROM confirmations WHERE confirmed_at IS NULL AND rejected_at IS NULL AND expires_at > ?1 AND risk='write' ORDER BY expires_at DESC LIMIT 1",
            params![now()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .ok()
        .flatten()
    };
    let Some((id, description)) = pending else {
        return tr(
            "Não há nenhuma ação esperando confirmação agora.",
            "There is no action waiting for confirmation now.",
        )
        .to_string();
    };
    if !accept {
        return match reject_id(state, &id) {
            Ok(_) => trf!("Cancelado: {description}.", "Cancelled: {description}."),
            Err(error) => error.message,
        };
    }
    match confirm_voice_id(state, &id).await {
        Ok((status, value)) if status.is_success() => trf!(
            "Feito. {}.",
            "Done. {}.",
            value
                .get("summary")
                .and_then(Value::as_str)
                .unwrap_or(&description)
        ),
        Ok((_, value)) => value
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or(tr("A ação não foi executada.", "The action was not run."))
            .to_string(),
        Err(error) => error.message,
    }
}

fn media_reply(action: &str, data: &Value) -> String {
    let track = data.get("title").and_then(Value::as_str).map(|title| {
        match data
            .get("artist")
            .and_then(Value::as_str)
            .filter(|artist| !artist.is_empty())
        {
            Some(artist) => trf!("{title}, de {artist}", "{title}, by {artist}"),
            None => title.to_string(),
        }
    });
    match (action, track) {
        ("pause", _) => tr("Pausado.", "Paused.").to_string(),
        ("resume", _) => tr("Continuando.", "Resuming.").to_string(),
        ("next", Some(track)) => trf!("Próxima: {track}.", "Next: {track}."),
        ("next", None) => tr("Pulando para a próxima.", "Skipping to the next one.").to_string(),
        ("previous", Some(track)) => trf!("Voltando para {track}.", "Going back to {track}."),
        _ => tr(
            "Voltando para a anterior.",
            "Going back to the previous one.",
        )
        .to_string(),
    }
}

fn app_label(app: &str) -> &str {
    match app {
        "spotify" => tr("o Spotify", "Spotify"),
        "obsidian" => tr("o Obsidian", "Obsidian"),
        "discord" => tr("o Discord", "Discord"),
        "firefox" => tr("o Firefox", "Firefox"),
        "chrome" => tr("o Chrome", "Chrome"),
        "code" => tr("o VS Code", "VS Code"),
        other => other,
    }
}

fn intent_reply(intent: &VoiceIntent, outcome: Option<ToolOutcome>) -> String {
    match (intent, outcome) {
        (VoiceIntent::PlayTrack(_), Some(ToolOutcome::Ok { data, .. })) => {
            let name = data
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(tr("a faixa", "the track"));
            match data
                .get("artists")
                .and_then(Value::as_str)
                .filter(|artists| !artists.is_empty())
            {
                Some(artists) => trf!(
                    "Tocando {name}, de {artists}, no Spotify.",
                    "Playing {name}, by {artists}, on Spotify."
                ),
                None => trf!("Tocando {name} no Spotify.", "Playing {name} on Spotify."),
            }
        }
        (VoiceIntent::PlayPlaylist(_), Some(ToolOutcome::Ok { data, .. })) => {
            let name = data
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(tr("a playlist", "the playlist"));
            trf!(
                "Tocando a playlist {name} no Spotify.",
                "Playing the playlist {name} on Spotify."
            )
        }
        (VoiceIntent::OpenApp(app), Some(ToolOutcome::Ok { .. })) => {
            trf!("Abrindo {}.", "Opening {}.", app_label(app))
        }
        (VoiceIntent::OpenSite { site, query: None }, Some(ToolOutcome::Ok { .. })) => {
            trf!(
                "Abrindo {}.",
                "Opening {}.",
                crate::local::web_sites::site_label(site)
            )
        }
        (
            VoiceIntent::OpenSite {
                site,
                query: Some(query),
            },
            Some(ToolOutcome::Ok { .. }),
        ) => {
            trf!(
                "Pesquisando {query} {}.",
                "Searching for {query} {}.",
                crate::local::web_sites::site_in(site)
            )
        }
        (VoiceIntent::FocusWindow(query), Some(ToolOutcome::Ok { .. })) => {
            trf!("Foquei {query}.", "Focused {query}.")
        }
        (VoiceIntent::Workspace(number), Some(ToolOutcome::Ok { .. })) => {
            format!("Workspace {number}.")
        }
        (VoiceIntent::Media(action), Some(ToolOutcome::Ok { data, .. })) => {
            media_reply(action, &data)
        }
        (VoiceIntent::Focus(_), Some(ToolOutcome::Ok { summary, .. })) => summary,
        (_, Some(ToolOutcome::Err { message, .. })) => message,
        (
            VoiceIntent::Confirm(_)
            | VoiceIntent::Remember { .. }
            | VoiceIntent::Reminder { .. }
            | VoiceIntent::ResumeProject(_)
            | VoiceIntent::Sitrep
            | VoiceIntent::ScreenToday
            | VoiceIntent::ScreenNow
            | VoiceIntent::Protocol { .. }
            | VoiceIntent::CustomProtocol { .. },
            Some(ToolOutcome::Ok { summary, .. }),
        ) => summary,
        (_, None) => tr(
            "Essa ação não está disponível agora.",
            "That action is not available now.",
        )
        .to_string(),
    }
}

const VOICE_COMMANDS: [&str; 3] = ["mute", "unmute", "listen"];

#[derive(Debug, Deserialize)]
pub struct VoiceCommandInput {
    pub command: String,
}

/// Lets the app drive lumard-ear (mute, unmute, "listen now"): broadcast
/// on the bus, which the ear already follows over the events socket.
pub async fn command(
    State(state): State<SharedState>,
    Json(input): Json<VoiceCommandInput>,
) -> Result<StatusCode, ApiError> {
    if !VOICE_COMMANDS.contains(&input.command.as_str()) {
        return Err(ApiError::invalid_request(tr(
            "command inválido",
            "invalid command",
        )));
    }
    state.bus.publish(LumardEvent::new(
        "voice.command",
        None,
        json!({ "command": input.command }),
    ));
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
pub struct VoiceStateInput {
    pub state: String,
    #[serde(default)]
    pub caption: Option<String>,
    #[serde(default, rename = "followUp")]
    pub follow_up: bool,
}

#[derive(Debug, Deserialize)]
pub struct VoiceLevelInput {
    pub level: f64,
}

/// Microphone level while lumard-ear is listening, so the desktop can draw
/// what the mic actually hears. Broadcast only, like `voice.state`.
pub async fn set_level(
    State(state): State<SharedState>,
    Json(input): Json<VoiceLevelInput>,
) -> Result<StatusCode, ApiError> {
    state.bus.publish(level_event(input.level)?);
    Ok(StatusCode::NO_CONTENT)
}

fn level_event(level: f64) -> Result<LumardEvent, ApiError> {
    if !level.is_finite() || !(0.0..=1.0).contains(&level) {
        return Err(ApiError::invalid_request(tr(
            "level deve estar entre 0 e 1",
            "level must be between 0 and 1",
        )));
    }
    Ok(LumardEvent::new(
        "voice.level",
        None,
        json!({ "level": level }),
    ))
}

pub async fn set_state(
    State(state): State<SharedState>,
    Json(input): Json<VoiceStateInput>,
) -> Result<StatusCode, ApiError> {
    if !VOICE_STATES.contains(&input.state.as_str()) {
        return Err(ApiError::invalid_request(tr(
            "state inválido",
            "invalid state",
        )));
    }
    // Ephemeral UI signal from lumard-ear: broadcast only, never persisted,
    // so a day of listening doesn't flood the `events` table.
    let caption = input
        .caption
        .map(|text| text.trim().chars().take(280).collect::<String>())
        .filter(|text| !text.is_empty());
    let quiet_music = matches!(input.state.as_str(), "listening" | "thinking" | "speaking");
    if !quiet_music || super::routes_terminals::enabled(&state).is_ok() {
        tokio::spawn(duck_spotify(DuckSource::Ear, quiet_music));
    }
    state.bus.publish(LumardEvent::new(
        "voice.state",
        None,
        json!({ "state": input.state, "caption": caption, "followUp": input.follow_up && input.state == "listening" }),
    ));
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(kind: &str, session_id: &str, payload: Value) -> LumardEvent {
        LumardEvent::new(kind, Some(session_id.to_string()), payload)
    }

    #[tokio::test]
    async fn collects_confirmations_until_the_reply_completes() {
        let bus = crate::events::bus::EventBus::new();
        let mut receiver = bus.subscribe();
        bus.publish(event("assistant.token", "other", json!({ "token": "x" })));
        bus.publish(event(
            "system.notification",
            "voice-1",
            json!({ "confirmation": true, "confirmationId": "c1", "toolName": "task.create", "message": "Confirmação pendente: tarefa" }),
        ));
        bus.publish(event(
            "assistant.message.completed",
            "other",
            json!({ "content": "não é desta sessão" }),
        ));
        bus.publish(event(
            "assistant.message.completed",
            "voice-1",
            json!({ "content": "Pronto." }),
        ));
        let result = await_turn_reply(&mut receiver, "voice-1", &mut |_| {}).await;
        assert_eq!(result.reply, "Pronto.");
        assert!(result.completed);
        assert_eq!(result.confirmations.len(), 1);
        assert_eq!(result.confirmations[0]["id"], "c1");
    }

    #[tokio::test]
    async fn reports_sentences_of_this_session_and_marks_the_reply_as_streamed() {
        let bus = crate::events::bus::EventBus::new();
        let mut receiver = bus.subscribe();
        bus.publish(event(
            "assistant.sentence",
            "outra",
            json!({ "text": "de outra sessão" }),
        ));
        bus.publish(event(
            "assistant.sentence",
            "voice-1",
            json!({ "text": "Vou checar o ponto." }),
        ));
        bus.publish(event(
            "assistant.sentence",
            "voice-1",
            json!({ "text": "Você ainda não entrou." }),
        ));
        bus.publish(event(
            "assistant.message.completed",
            "voice-1",
            json!({ "content": "Vou checar o ponto.\n\nVocê ainda não entrou." }),
        ));
        let mut heard: Vec<String> = Vec::new();
        let result = await_turn_reply(&mut receiver, "voice-1", &mut |sentence| {
            heard.push(sentence.to_string())
        })
        .await;
        assert_eq!(heard, vec!["Vou checar o ponto.", "Você ainda não entrou."]);
        assert!(result.streamed);
        assert!(result.completed);
    }

    #[tokio::test]
    async fn a_failed_generation_is_not_marked_as_streamed() {
        let bus = crate::events::bus::EventBus::new();
        let mut receiver = bus.subscribe();
        bus.publish(event(
            "assistant.sentence",
            "voice-1",
            json!({ "text": "Vou tentar uma coisa." }),
        ));
        bus.publish(event(
            "assistant.message.failed",
            "voice-1",
            json!({ "message": "timed out" }),
        ));
        let result = await_turn_reply(&mut receiver, "voice-1", &mut |_| {}).await;
        assert!(!result.streamed);
        assert!(result.reply.starts_with("Não consegui responder agora"));
    }

    #[test]
    fn builds_a_level_event_and_rejects_values_out_of_range() {
        let event = level_event(0.4).expect("valid level");
        assert_eq!(event.kind, "voice.level");
        assert_eq!(event.payload["level"], 0.4);
        for bad in [1.5, -0.1, f64::NAN, f64::INFINITY] {
            assert!(level_event(bad).is_err());
        }
    }

    #[test]
    fn done_line_carries_the_flags_the_ear_needs() {
        let line = done_line("Oi.", &[], true, true);
        assert!(line.ends_with('\n'));
        let parsed: Value = serde_json::from_str(line.trim()).expect("json");
        assert_eq!(parsed["type"], "done");
        assert_eq!(parsed["streamed"], true);
        assert_eq!(parsed["completed"], true);
    }

    #[test]
    fn answers_a_fast_command_in_one_sentence() {
        let played = ToolOutcome::ok(
            json!({ "name": "Back In Black", "artists": "AC/DC" }),
            "Tocando",
        );
        assert_eq!(
            intent_reply(
                &VoiceIntent::PlayTrack("black in black".into()),
                Some(played)
            ),
            "Tocando Back In Black, de AC/DC, no Spotify."
        );
        let opened = ToolOutcome::ok(json!({ "app": "obsidian" }), "aberto");
        assert_eq!(
            intent_reply(&VoiceIntent::OpenApp("obsidian"), Some(opened)),
            "Abrindo o Obsidian."
        );
        let failed = ToolOutcome::err("LOCAL_CONTROL_DISABLED", "Controle local desativado.", "x");
        assert_eq!(
            intent_reply(&VoiceIntent::OpenApp("obsidian"), Some(failed)),
            "Controle local desativado."
        );
    }

    #[test]
    fn names_the_new_track_after_skipping() {
        assert_eq!(
            media_reply(
                "next",
                &json!({ "title": "Hells Bells", "artist": "AC/DC" })
            ),
            "Próxima: Hells Bells, de AC/DC."
        );
        assert_eq!(media_reply("pause", &json!({})), "Pausado.");
        assert_eq!(media_reply("next", &json!({})), "Pulando para a próxima.");
    }

    #[tokio::test]
    async fn reports_a_failed_generation_as_a_spoken_reply() {
        let bus = crate::events::bus::EventBus::new();
        let mut receiver = bus.subscribe();
        bus.publish(event(
            "assistant.message.failed",
            "voice-1",
            json!({ "message": "sem provedor" }),
        ));
        let result = await_turn_reply(&mut receiver, "voice-1", &mut |_| {}).await;
        assert_eq!(
            result.reply,
            "Não consegui responder agora: nenhum modelo respondeu. O detalhe ficou na conversa de voz."
        );
        assert!(
            spoken_failure("OpenAI (You have no credits remaining.) indisponível (HTTP 429)")
                .contains("sem crédito ou sem cota")
        );
    }
}
