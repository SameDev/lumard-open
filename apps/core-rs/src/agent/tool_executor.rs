use lumard_language::{tr, trf};
use std::sync::atomic::{AtomicBool, Ordering};

use futures_util::future::join_all;
use serde_json::json;

use super::tool_calls::{
    confirmation_description, is_parallel_read_call, render_tool_outcome, taints_turn, tool_message,
};
use crate::llm::{LlmMessage, LlmToolCall};
use crate::server::routes_confirmations::create_pending_confirmation;
use crate::server::routes_tools::execute_audited_tool_for_turn;
use crate::server::SharedState;
use crate::tool_sdk::{RiskLevel, ToolOutcome};
use crate::tools::memory;

pub(super) enum RunOutcome {
    Finished,
    Cancelled,
}

/// Runs the tool calls of one reply and carries what has to survive from one
/// round to the next: the call budget, the taint flag and the confirmations
/// still waiting on the user.
pub(super) struct ToolExecutor<'a> {
    state: &'a SharedState,
    session_id: &'a str,
    turn_id: &'a str,
    private: bool,
    max_calls: usize,
    calls_used: usize,
    /// Set once this turn reads content from a tool whose `output_trust` is
    /// `External` (web, GitHub, ClickUp, Telegram updates…)
    /// and never cleared again this turn — see `tools::local::local_gate`. A
    /// single user message can span several rounds of tool calls, and that
    /// content could otherwise steer a later filesystem/terminal call within
    /// the same message.
    tainted: bool,
    memory_proposals: usize,
    /// One line per tool call this reply, in order — not fed back to the
    /// model (it already sees every call/result in `messages`), just so the
    /// wrap-up message can tell the user what was actually tried instead of a
    /// generic "hit a limit" with no trace of the attempted plan.
    pub(super) plan_trace: Vec<String>,
    /// Names of write/dangerous tools this turn parked on the confirmation
    /// engine instead of running — fed into `verify_reply` so the user never
    /// has to take the model's own words for whether a write already went
    /// through (see AGENTS.md's "never claim an action happened when it
    /// didn't").
    pub(super) pending_confirmation_tools: Vec<String>,
}

impl<'a> ToolExecutor<'a> {
    pub(super) fn new(
        state: &'a SharedState,
        session_id: &'a str,
        turn_id: &'a str,
        private: bool,
        max_calls: usize,
    ) -> Self {
        ToolExecutor {
            state,
            session_id,
            turn_id,
            private,
            max_calls,
            calls_used: 0,
            tainted: false,
            memory_proposals: 0,
            plan_trace: Vec::new(),
            pending_confirmation_tools: Vec::new(),
        }
    }

    pub(super) fn has_call_budget(&self) -> bool {
        self.calls_used < self.max_calls
    }

    pub(super) async fn run(
        &mut self,
        calls: &[LlmToolCall],
        messages: &mut Vec<LlmMessage>,
        active: &AtomicBool,
    ) -> Result<RunOutcome, String> {
        let mut index = 0;
        while index < calls.len() {
            if !active.load(Ordering::Relaxed) {
                return Ok(RunOutcome::Cancelled);
            }
            if self.has_call_budget() && is_parallel_read_call(&self.state.tools, &calls[index]) {
                index = self.run_read_batch(calls, index, messages).await;
            } else {
                self.run_one(&calls[index], messages).await?;
                index += 1;
            }
        }
        Ok(RunOutcome::Finished)
    }

    /// Read-risk calls never mutate anything and never need confirmation, so a
    /// consecutive run of them is safe to fire concurrently instead of paying
    /// their latency one by one. Returns the index of the first call after
    /// the batch.
    async fn run_read_batch(
        &mut self,
        calls: &[LlmToolCall],
        start: usize,
        messages: &mut Vec<LlmMessage>,
    ) -> usize {
        let available = self.max_calls - self.calls_used;
        let mut end = start + 1;
        while end < calls.len()
            && end - start < available
            && is_parallel_read_call(&self.state.tools, &calls[end])
        {
            end += 1;
        }
        let batch = &calls[start..end];
        self.calls_used += batch.len();

        let outcomes = join_all(batch.iter().map(|call| {
            execute_audited_tool_for_turn(
                self.state,
                &call.name,
                call.arguments.clone(),
                self.session_id.to_string(),
                self.turn_id,
                self.tainted,
            )
        }))
        .await;
        for (call, outcome) in batch.iter().zip(outcomes) {
            self.record_outcome(call, outcome, messages);
        }
        end
    }

    /// Anything that isn't a parallel read — a write/dangerous tool, an
    /// unknown name — runs one at a time in its original position.
    async fn run_one(
        &mut self,
        call: &LlmToolCall,
        messages: &mut Vec<LlmMessage>,
    ) -> Result<(), String> {
        if self.calls_used >= self.max_calls {
            messages.push(tool_message(call, json!({ "ok": false, "code": "TOOL_LIMIT_REACHED", "message": tr("Limite de ferramentas nesta resposta atingido.", "Tool limit for this reply reached.") }).to_string()));
            return Ok(());
        }
        self.calls_used += 1;
        let Some(tool) = self.state.tools.get(&call.name) else {
            self.plan_trace.push(trf!(
                "{}: ferramenta indisponível",
                "{}: tool unavailable",
                call.name
            ));
            messages.push(tool_message(
                call,
                json!({ "ok": false, "code": "TOOL_NOT_ALLOWED", "message": tr("Ferramenta indisponível; nenhuma ação foi executada.", "Tool unavailable; no action was run.") })
                    .to_string(),
            ));
            return Ok(());
        };
        if self.private && call.name == "media.generate" {
            messages.push(tool_message(call, json!({"ok":false,"code":"PRIVATE_MODE", "message":tr("Geração de mídia hospedada indisponível no modo Privado.", "Hosted media generation is not available in Private mode.")}).to_string()));
            return Ok(());
        }
        if tool.risk() != RiskLevel::Read && !tool.requires_local_control() {
            return self.park_for_confirmation(call, messages);
        }
        let outcome = execute_audited_tool_for_turn(
            self.state,
            &call.name,
            call.arguments.clone(),
            self.session_id.to_string(),
            self.turn_id,
            self.tainted,
        )
        .await;
        self.record_outcome(call, outcome, messages);
        Ok(())
    }

    fn record_outcome(
        &mut self,
        call: &LlmToolCall,
        outcome: Option<(String, ToolOutcome)>,
        messages: &mut Vec<LlmMessage>,
    ) {
        if taints_turn(&self.state.tools, &call.name)
            && matches!(outcome, Some((_, ToolOutcome::Ok { .. })))
        {
            self.tainted = true;
        }
        let (rendered, trace) = render_tool_outcome(&call.name, outcome);
        self.plan_trace.push(trace);
        messages.push(tool_message(call, rendered));
    }

    fn park_for_confirmation(
        &mut self,
        call: &LlmToolCall,
        messages: &mut Vec<LlmMessage>,
    ) -> Result<(), String> {
        let (mut arguments, description) = if memory::is_memory_tool(&call.name) {
            let proposal = {
                let conn =
                    self.state.db.lock().map_err(|_| {
                        tr("Banco indisponível.", "Database unavailable.").to_string()
                    })?;
                memory::prepare_proposal(
                    &conn,
                    &call.name,
                    &call.arguments,
                    &memory::ProposalContext {
                        session_id: self.session_id,
                        tainted: self.tainted,
                        private: self.private,
                        proposals_this_turn: self.memory_proposals,
                    },
                )
            };
            match proposal {
                Ok(prepared) => {
                    self.memory_proposals += 1;
                    prepared
                }
                Err(refusal) => {
                    self.plan_trace.push(trf!(
                        "{}: recusada ({})",
                        "{}: refused ({})",
                        call.name,
                        refusal.code
                    ));
                    messages.push(tool_message(call, refusal.to_json().to_string()));
                    return Ok(());
                }
            }
        } else {
            (
                call.arguments.clone(),
                confirmation_description(&call.name, &call.arguments, self.tainted),
            )
        };
        if call.name == "media.generate" {
            arguments["sessionId"] = json!(self.session_id);
        }
        let confirmation = create_pending_confirmation(
            self.state,
            &call.name,
            arguments,
            description,
            Some(self.session_id.to_string()),
        )
        .map_err(|error| error.message)?;
        self.plan_trace.push(trf!(
            "{}: aguardando confirmação do usuário",
            "{}: waiting for the user's confirmation",
            call.name
        ));
        self.pending_confirmation_tools.push(call.name.clone());
        messages.push(tool_message(call, json!({ "ok": false, "code": "CONFIRMATION_REQUIRED", "message": tr("A ação foi preparada e aguarda confirmação do usuário.", "The action was prepared and is waiting for the user's confirmation."), "confirmation": confirmation }).to_string()));
        Ok(())
    }
}
