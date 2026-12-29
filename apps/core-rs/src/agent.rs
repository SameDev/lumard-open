mod budget;
mod clock;
mod context;
mod math_tutor;
pub(crate) mod memory_query;
mod prompt;
mod reply;
mod spoken;
#[cfg(test)]
mod taint_loop_tests;
#[cfg(test)]
mod test_support;
mod tool_calls;
mod tool_executor;
mod usage;

use lumard_language::tr;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use rusqlite::params;
use serde_json::Value;

use self::budget::{budget_exhausted_message, final_round_notice, mode_label, tool_budget};
use self::clock::{append_to_last_user, stamp_current_time};
use self::context::{
    append_recent_infra_alert, failure_notice_prefix, load_project_context, load_session_context,
};
use self::prompt::{build_session_context, guides_message, identity};
use self::reply::{publish_token, store_failure_notice, store_reply, verify_reply};
use self::spoken::SpokenRound;
use self::tool_calls::{
    agent_tools, load_requested_groups, normalize_calls, reject_question_calls,
};
use self::tool_executor::{RunOutcome, ToolExecutor};
use self::usage::TurnUsage;

use crate::events::bus::LumardEvent;
use crate::llm::{LlmMessage, LlmMode, LlmResult, LlmToolDefinition};
use crate::questions;
use crate::security::redaction::redact_sensitive_text;
use crate::server::routes_tools::local_control_enabled_for_session;
use crate::server::{publish_event, SharedState};
use crate::tool_router;
use crate::util::new_id;

pub async fn generate_reply(
    state: SharedState,
    session_id: String,
    mode: LlmMode,
    provider_id: Option<String>,
    model: Option<String>,
    voice: bool,
    active: Arc<AtomicBool>,
) {
    let turn = Turn {
        state: &state,
        session_id: &session_id,
        mode,
        provider_id: provider_id.as_deref(),
        model: model.as_deref(),
        voice,
    };
    if let Err(message) = turn.run(&active).await {
        if active.load(Ordering::Relaxed) {
            let redacted = redact_sensitive_text(&message);
            store_failure_notice(
                &state,
                &session_id,
                &format!("{}{redacted}", failure_notice_prefix()),
            );
            publish_event(
                &state,
                LumardEvent::new(
                    "assistant.message.failed",
                    Some(session_id),
                    serde_json::json!({ "code": "PROVIDER_UNAVAILABLE", "message": redacted }),
                ),
            );
        }
    }
}

struct Turn<'a> {
    state: &'a SharedState,
    session_id: &'a str,
    mode: LlmMode,
    provider_id: Option<&'a str>,
    model: Option<&'a str>,
    voice: bool,
}

impl Turn<'_> {
    async fn run(mut self, active: &AtomicBool) -> Result<(), String> {
        if !active.load(Ordering::Relaxed) {
            return Ok(());
        }
        let started = std::time::Instant::now();
        let turn_id = new_id();
        let requested_mode = self.mode;
        self.ensure_session_exists()?;
        self.observe_adaptive_memory()?;

        let project_context = load_project_context(self.state, self.session_id).await;
        let (session_summary, context_messages) =
            load_session_context(self.state, self.session_id).await?;
        let active_agent = math_tutor::is_active(&context_messages).then_some("prisma");
        if let Some(agent) = active_agent {
            publish_event(
                self.state,
                LumardEvent::new(
                    "assistant.agent_active",
                    Some(self.session_id.to_string()),
                    serde_json::json!({ "agent": agent }),
                ),
            );
        }
        let (mut active_groups, request_type) =
            self.route(&context_messages, project_context.is_some());
        // Right after a question card, the user's reply is the answer: no second
        // round of questions, the model has to act on it.
        let ask_allowed = !context_messages
            .iter()
            .rev()
            .find(|message| message.role == "assistant")
            .is_some_and(|message| questions::asked_questions(&message.content));
        let local_control =
            local_control_enabled_for_session(self.state, Some(self.session_id), None);
        let mut messages = self
            .initial_messages(
                project_context.as_ref(),
                session_summary.as_deref(),
                context_messages,
                local_control,
                &active_groups,
            )
            .await;
        let mut all_tools = agent_tools(self.state, self.mode, local_control);
        if !ask_allowed {
            all_tools.retain(|tool| tool.name != questions::ASK_USER_TOOL);
        }
        tracing::info!(groups = ?active_groups, "ferramentas roteadas para o pedido");

        let (max_rounds, max_calls) = tool_budget(self.mode);
        let mut executor = ToolExecutor::new(
            self.state,
            self.session_id,
            &turn_id,
            matches!(self.mode, LlmMode::Private),
            max_calls,
        );
        let mut content_parts = Vec::new();
        let mut response_provider = "LLM".to_string();
        let mut response_model = tr("desconhecido", "unknown").to_string();
        let channel = {
            let conn = self.state.db.lock().expect("db mutex poisoned");
            conn.query_row(
                "SELECT channel FROM sessions WHERE id=?1",
                [self.session_id],
                |row| row.get::<_, String>(0),
            )
            .map_err(|error| error.to_string())?
        };
        let mut usage = TurnUsage::new(
            turn_id.clone(),
            request_type,
            mode_label(requested_mode),
            mode_label(self.mode),
            channel,
            started,
        );

        // Rounds spent only on loading tool groups don't count against the
        // budget, up to a couple of them, so a misrouted request still gets its
        // full allowance of real tool calls.
        let mut round = 0;
        let mut free_group_rounds = 2;
        while round <= max_rounds {
            if !active.load(Ordering::Relaxed) {
                return Ok(());
            }
            tool_calls::compact_stale_tool_results(&mut messages);
            let tools = tool_router::visible_tools(&all_tools, &active_groups);
            let can_use_tools = round < max_rounds && executor.has_call_budget();
            let result = self
                .complete_round(&messages, &tools, can_use_tools)
                .await?;
            response_provider = result.provider.clone();
            response_model = result.model.clone();
            usage.add(&result, tools.len());
            if !result.text.is_empty() {
                publish_token(
                    self.state,
                    self.session_id,
                    &result.text,
                    &result.provider,
                    &result.model,
                );
                content_parts.push(result.text.clone());
            }
            if result.tool_calls.is_empty() {
                if ask_allowed {
                    if let Some(block) = questions::block_from_text(&result.text) {
                        content_parts.pop();
                        content_parts.push(block);
                    }
                }
                break;
            }

            let calls = normalize_calls(&result.tool_calls);
            messages.push(LlmMessage {
                role: "assistant".into(),
                content: result.text,
                images: Vec::new(),
                tool_calls: calls.clone(),
                tool_call_id: None,
                tool_name: None,
                provider_call_id: None,
                provider_data: result.provider_data,
            });

            if !can_use_tools {
                let explanation = budget_exhausted_message(
                    self.mode,
                    max_rounds,
                    max_calls,
                    &executor.plan_trace,
                );
                publish_token(
                    self.state,
                    self.session_id,
                    &explanation,
                    &result.provider,
                    &result.model,
                );
                content_parts.push(explanation);
                break;
            }

            let (ask_calls, calls): (Vec<_>, Vec<_>) = calls
                .into_iter()
                .partition(|call| call.name == questions::ASK_USER_TOOL);
            if let Some(block) = ask_calls
                .iter()
                .filter(|_| ask_allowed)
                .find_map(|call| questions::render_block(&call.arguments))
            {
                publish_token(
                    self.state,
                    self.session_id,
                    &format!("\n\n{block}"),
                    &result.provider,
                    &result.model,
                );
                content_parts.push(block);
                break;
            }
            reject_question_calls(&ask_calls, &mut messages);
            let (group_calls, calls): (Vec<_>, Vec<_>) = calls
                .into_iter()
                .partition(|call| call.name == tool_router::ENABLE_GROUP_TOOL);
            load_requested_groups(&group_calls, &all_tools, &mut active_groups, &mut messages);
            let only_group_calls = calls.is_empty();

            if let RunOutcome::Cancelled = executor.run(&calls, &mut messages, active).await? {
                return Ok(());
            }

            if only_group_calls && free_group_rounds > 0 {
                free_group_rounds -= 1;
            } else {
                round += 1;
            }
        }

        if !active.load(Ordering::Relaxed) {
            return Ok(());
        }
        let content = verify_reply(
            content_parts.join("\n\n").trim().to_string(),
            &executor.pending_confirmation_tools,
        );
        store_reply(
            self.state,
            self.session_id,
            &content,
            &response_provider,
            &response_model,
            &turn_id,
            usage.to_json(&response_provider, &response_model, active_agent),
        )?;
        publish_event(
            self.state,
            LumardEvent::new(
                "assistant.message.completed",
                Some(self.session_id.to_string()),
                serde_json::json!({ "content": content, "provider": response_provider, "model": response_model, "agent": active_agent }),
            ),
        );
        Ok(())
    }

    fn ensure_session_exists(&self) -> Result<(), String> {
        let conn = self
            .state
            .db
            .lock()
            .map_err(|_| tr("Banco indisponível.", "Database unavailable.").to_string())?;
        conn.query_row(
            "SELECT 1 FROM sessions WHERE id=?1",
            params![self.session_id],
            |_| Ok(()),
        )
        .map_err(|_| "SESSION_NOT_FOUND".to_string())
    }

    fn observe_adaptive_memory(&self) -> Result<(), String> {
        let conn = self
            .state
            .db
            .lock()
            .map_err(|_| tr("Banco indisponível.", "Database unavailable.").to_string())?;
        if let Err(error) = crate::adaptive_memory::observe(
            &conn,
            self.session_id,
            matches!(self.mode, LlmMode::Private),
        ) {
            tracing::warn!(error = %error, "Memória adaptativa: não consegui registrar");
        }
        Ok(())
    }

    /// Picks the tool groups the request needs and lets the router settle the
    /// final mode (`self.mode`) from the request itself.
    fn route(
        &mut self,
        context_messages: &[LlmMessage],
        in_project: bool,
    ) -> (BTreeSet<&'static str>, &'static str) {
        let routing_text = context_messages
            .iter()
            .rev()
            .filter(|message| message.role == "user")
            .take(2)
            .map(|message| message.content.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let active_groups = tool_router::groups_for(&routing_text, in_project);
        let has_images = context_messages
            .last()
            .is_some_and(|message| !message.images.is_empty());
        let latest_text = context_messages
            .iter()
            .rev()
            .find(|message| message.role == "user")
            .map(|message| message.content.as_str())
            .unwrap_or_default();
        let requested_mode = self.mode;
        self.mode = crate::model_routing::resolve_mode(
            requested_mode,
            latest_text,
            &active_groups,
            has_images,
            self.voice,
        );
        if mode_label(self.mode) != mode_label(requested_mode) {
            tracing::info!(
                from = mode_label(requested_mode),
                to = mode_label(self.mode),
                "modo escolhido pelo pedido"
            );
        }
        let request_type =
            crate::model_routing::request_type(latest_text, &active_groups, has_images);
        (active_groups, request_type)
    }

    /// The base persona remains stable for prompt-cache reuse. A specialist
    /// prompt is appended only for turns whose request calls for it.
    async fn initial_messages(
        &self,
        project_context: Option<&Value>,
        session_summary: Option<&str>,
        context_messages: Vec<LlmMessage>,
        local_control: bool,
        active_groups: &BTreeSet<&'static str>,
    ) -> Vec<LlmMessage> {
        let mut messages = vec![
            LlmMessage::text("system", identity()),
            LlmMessage::text(
                "system",
                build_session_context(
                    self.state,
                    self.mode,
                    self.session_id,
                    project_context,
                    session_summary,
                    self.provider_id,
                    self.model,
                    local_control,
                    self.voice,
                ),
            ),
        ];
        let skill_catalog = (!matches!(self.mode, LlmMode::Private))
            .then(|| self.state.skills.catalog_prompt())
            .flatten();
        if let Some(catalog) = skill_catalog {
            messages.insert(1, LlmMessage::text("system", catalog));
        }
        if let Some(math_prompt) = math_tutor::instructions_message(&context_messages) {
            messages.push(math_prompt);
        }
        if let Some(guides) = guides_message(active_groups) {
            messages.push(guides);
        }
        messages.extend(context_messages);
        if self.voice {
            crate::voice_snapshot::append_context(self.state, &mut messages);
            append_recent_infra_alert(self.state, &mut messages);
        }
        stamp_current_time(&mut messages, chrono::Local::now());
        if local_control && !matches!(self.mode, LlmMode::Private) {
            if let Some(line) = crate::local::desktop_context::describe(&self.state.db).await {
                append_to_last_user(&mut messages, &line);
            }
        }
        messages
    }

    /// One LLM call. The last round still sends the same tool list —
    /// dropping it would change the prompt prefix and evict a local model's
    /// prompt cache — and asks for text instead; a call made anyway hits the
    /// budget explanation in `run`.
    async fn complete_round(
        &self,
        messages: &[LlmMessage],
        tools: &[LlmToolDefinition],
        can_use_tools: bool,
    ) -> Result<LlmResult, String> {
        let final_round_messages;
        let round_messages = if can_use_tools {
            messages
        } else {
            final_round_messages = [
                messages,
                &[LlmMessage::text("system", final_round_notice())],
            ]
            .concat();
            &final_round_messages
        };
        let spoken_round = self
            .voice
            .then(|| SpokenRound::new(self.state, self.session_id));
        let result = self
            .state
            .llm
            .generate_streaming(
                self.mode,
                self.provider_id,
                self.model,
                round_messages,
                tools,
                spoken_round.as_ref().map(|round| &round.sink),
            )
            .await
            .map_err(|error| error.to_string())?;
        if let Some(round) = &spoken_round {
            round.finish();
        }
        Ok(result)
    }
}

/// Sends the persona + tool list — the prefix every real turn starts with —
/// to the local model once at boot, so the first "Lumard, …" of the day
/// hits a loaded model with that prefix already in its prompt cache instead
/// of paying a cold load plus a full read of several thousand tokens.
pub fn warm_local_model(state: SharedState) {
    if state.config.ollama_model.is_empty() {
        return;
    }
    tokio::spawn(async move {
        let local_control = local_control_enabled_for_session(&state, None, None);
        let tools = tool_router::visible_tools(
            &agent_tools(&state, LlmMode::Fast, local_control),
            &Default::default(),
        );
        let messages = [
            LlmMessage::text("system", identity()),
            LlmMessage::text("user", "ok"),
        ];
        let started = std::time::Instant::now();
        match state
            .llm
            .generate(LlmMode::Fast, Some("ollama"), None, &messages, &tools)
            .await
        {
            Ok(_) => tracing::info!(
                elapsed_ms = started.elapsed().as_millis() as u64,
                "modelo local aquecido"
            ),
            Err(error) => tracing::warn!(error = %error, "não consegui aquecer o modelo local"),
        }
    });
}
