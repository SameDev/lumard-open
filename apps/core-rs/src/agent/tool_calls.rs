use lumard_language::{tr, trf};
use std::collections::BTreeSet;

use serde_json::{json, Value};

use super::prompt::group_guide;
use crate::llm::{LlmMessage, LlmMode, LlmToolCall, LlmToolDefinition};
use crate::questions;
use crate::security::redaction::redact_sensitive_value;
use crate::server::SharedState;
use crate::tool_router;
use crate::tool_sdk::{ContentTrust, RiskLevel, ToolOutcome, ToolRegistry};
use crate::tools::memory;
use crate::util::new_id;

/// A call is safe to run alongside others in the same round only when its
/// tool is registered and read-risk: read tools never mutate anything and
/// (per the risk check in the main loop) never require confirmation, so
/// there's nothing for concurrent execution to race on.
pub(super) fn is_parallel_read_call(
    tools: &crate::tool_sdk::ToolRegistry,
    call: &LlmToolCall,
) -> bool {
    tools
        .get(&call.name)
        .is_some_and(|tool| tool.risk() == RiskLevel::Read)
}

/// Read from the tool's own `output_trust`, not a list of names, so a new
/// integration taints by default. A successful call sets `tainted` for the
/// rest of this turn (see its declaration in `generate_reply_inner`), which
/// `tools::local::local_gate` then checks before any local-control tool.
pub(super) fn taints_turn(tools: &ToolRegistry, name: &str) -> bool {
    tools
        .get(name)
        .is_some_and(|tool| tool.output_trust() == ContentTrust::External)
}

pub(super) const CONFIRMATION_DESCRIPTION_MAX_CHARS: usize = 400;

/// What the user reads before confirming, on any channel: the real tool name
/// and its (redacted, clipped) arguments, plus a warning when the request
/// came after this turn read external content.
pub(super) fn confirmation_description(
    tool_name: &str,
    arguments: &Value,
    tainted: bool,
) -> String {
    let warning = if tainted {
        tr(
            "⚠️ Pedido após ler conteúdo externo nesta resposta. ",
            "⚠️ Requested after reading external content in this reply. ",
        )
    } else {
        ""
    };
    let head = trf!(
        "{warning}Confirmar {tool_name}",
        "{warning}Confirm {tool_name}"
    );
    let args = redact_sensitive_value(arguments).to_string();
    let room = CONFIRMATION_DESCRIPTION_MAX_CHARS.saturating_sub(head.chars().count() + 2);
    if matches!(args.as_str(), "{}" | "null") || room < 10 {
        return head;
    }
    let args = if args.chars().count() > room {
        format!("{}…", args.chars().take(room - 1).collect::<String>())
    } else {
        args
    };
    format!("{head}: {args}")
}

/// Shared by the parallel-read batch and the sequential fallback path:
/// turns a tool's outcome (or `None` if it vanished from the registry
/// between the eligibility check and execution) into the bounded JSON
/// string sent back to the model, plus a one-line trace entry recording
/// what actually happened — fed into `plan_trace` so a "hit the budget"
/// explanation can tell the user what was tried instead of just that a
/// limit was hit.
pub(super) fn render_tool_outcome(
    name: &str,
    outcome: Option<(String, ToolOutcome)>,
) -> (String, String) {
    let Some((_tool_call_id, outcome)) = outcome else {
        return (
            json!({ "ok": false, "code": "TOOL_NOT_FOUND", "message": tr("Ferramenta não encontrada.", "Tool not found.") }).to_string(),
            trf!("{name}: ferramenta não encontrada", "{name}: tool not found"),
        );
    };
    let (result_value, trace) = match outcome {
        ToolOutcome::Ok { data, summary } => (
            json!({ "ok": true, "summary": summary.clone(), "data": data }),
            format!("{name}: ok — {summary}"),
        ),
        ToolOutcome::Err {
            code,
            message,
            summary,
        } => (
            json!({ "ok": false, "code": code, "message": message, "summary": summary.clone() }),
            trf!("{name}: erro — {summary}", "{name}: error — {summary}"),
        ),
    };
    let serialized = result_value.to_string();
    let bounded = if serialized.len() > MAX_TOOL_RESULT_BYTES {
        json!({ "truncated": true, "excerpt": serialized.chars().take(MAX_TOOL_RESULT_EXCERPT_CHARS).collect::<String>() })
            .to_string()
    } else {
        serialized
    };
    (bounded, trace)
}

const MAX_TOOL_RESULT_BYTES: usize = 16_000;
const MAX_TOOL_RESULT_EXCERPT_CHARS: usize = 14_000;
const STALE_TOOL_RESULT_CHARS: usize = 1_200;

/// Tool results from earlier rounds were already read by the model; the
/// request resends them on every following round, so everything before the
/// latest assistant turn is cut down to a head and a marker.
pub(super) fn compact_stale_tool_results(messages: &mut [LlmMessage]) {
    let Some(latest_assistant) = messages
        .iter()
        .rposition(|message| message.role == "assistant")
    else {
        return;
    };
    for message in &mut messages[..latest_assistant] {
        if message.role != "tool" || message.content.chars().count() <= STALE_TOOL_RESULT_CHARS {
            continue;
        }
        let head: String = message
            .content
            .chars()
            .take(STALE_TOOL_RESULT_CHARS)
            .collect();
        message.content = trf!(
            "{head}…[resultado antigo truncado]",
            "{head}…[old result truncated]"
        );
    }
}

pub(super) fn tool_message(call: &LlmToolCall, content: String) -> LlmMessage {
    LlmMessage {
        role: "tool".into(),
        content,
        images: Vec::new(),
        tool_calls: Vec::new(),
        tool_call_id: Some(call.id.clone()),
        tool_name: Some(call.name.clone()),
        provider_call_id: call.provider_call_id.clone(),
        provider_data: None,
    }
}

pub(super) fn agent_tools(
    state: &SharedState,
    mode: LlmMode,
    local_control: bool,
) -> Vec<LlmToolDefinition> {
    state
        .tools
        .list()
        .into_iter()
        .filter(|tool| local_control || !tool.requires_local_control)
        // Local knowledge can contain arbitrary machine documents. Keep its
        // snippets and graph context out of hosted provider requests.
        .filter(|tool| !tool.name.starts_with("knowledge.") || matches!(mode, LlmMode::Private))
        .filter(|tool| {
            !matches!(mode, LlmMode::Private)
                || !matches!(
                    tool.name,
                    "web.search"
                        | "browser.open_page"
                        | "media.generate"
                        | "media.get_result"
                        | memory::SAVE_TOOL
                )
        })
        .map(|tool| LlmToolDefinition {
            name: tool.name.to_string(),
            description: tool.description.to_string(),
            parameters: tool.parameters,
        })
        .chain(std::iter::once(questions::definition()))
        .collect()
}

/// Provider ids can be empty or unbounded; the loop needs a stable, short one
/// to pair each result with its call.
pub(super) fn normalize_calls(calls: &[LlmToolCall]) -> Vec<LlmToolCall> {
    calls
        .iter()
        .map(|call| LlmToolCall {
            id: if call.id.trim().is_empty() {
                new_id()
            } else {
                call.id.chars().take(120).collect()
            },
            name: call.name.clone(),
            arguments: call.arguments.clone(),
            provider_call_id: call.provider_call_id.clone(),
        })
        .collect()
}

pub(super) fn reject_question_calls(calls: &[LlmToolCall], messages: &mut Vec<LlmMessage>) {
    for call in calls {
        messages.push(tool_message(call, json!({ "ok": false, "code": "INVALID_QUESTIONS", "message": tr("Não é possível perguntar agora: o usuário já respondeu ou as perguntas estão malformadas (cada uma precisa de texto e de 2 a 6 opções). Aja com o que já sabe.", "Asking is not possible now: the user already answered or the questions are malformed (each one needs text and 2 to 6 options). Act on what you already know.") }).to_string()));
    }
}

pub(super) fn load_requested_groups(
    calls: &[LlmToolCall],
    all_tools: &[LlmToolDefinition],
    active_groups: &mut BTreeSet<&'static str>,
    messages: &mut Vec<LlmMessage>,
) {
    for call in calls {
        let requested = call
            .arguments
            .get("group")
            .and_then(Value::as_str)
            .unwrap_or("");
        let result = tool_router::enable_group_result(requested, all_tools);
        if result["ok"] == true {
            if let Some(group) = tool_router::group_id(requested) {
                if active_groups.insert(group) {
                    if let Some(guide) = group_guide(group) {
                        messages.push(LlmMessage::text("system", guide.trim()));
                    }
                }
                tracing::info!(group, "grupo de ferramentas carregado pelo modelo");
            }
        }
        messages.push(tool_message(call, result.to_string()));
    }
}

#[cfg(test)]
mod confirmation_description_tests {
    use super::{confirmation_description, CONFIRMATION_DESCRIPTION_MAX_CHARS};
    use serde_json::json;

    #[test]
    fn names_the_real_tool_instead_of_a_hardcoded_integration() {
        let description = confirmation_description(
            "obsidian.write_note",
            &json!({ "path": "diario.md" }),
            false,
        );
        assert_eq!(
            description,
            "Confirmar obsidian.write_note: {\"path\":\"diario.md\"}"
        );
    }

    #[test]
    fn omits_empty_arguments() {
        assert_eq!(
            confirmation_description("power.cancel", &json!({}), false),
            "Confirmar power.cancel"
        );
    }

    #[test]
    fn warns_when_the_turn_read_external_content() {
        assert!(
            confirmation_description("telegram.send_message", &json!({}), true)
                .starts_with("⚠️ Pedido após ler conteúdo externo")
        );
    }

    #[test]
    fn stays_within_the_confirmation_engine_limit() {
        let description = confirmation_description(
            "task.create",
            &json!({ "details": "x".repeat(2_000) }),
            true,
        );
        assert_eq!(
            description.chars().count(),
            CONFIRMATION_DESCRIPTION_MAX_CHARS
        );
        assert!(description.ends_with('…'));
    }
}

#[cfg(test)]
mod parallel_read_tests {
    use super::{compact_stale_tool_results, is_parallel_read_call, render_tool_outcome};
    use crate::llm::LlmMessage;
    use crate::llm::LlmToolCall;
    use crate::tool_sdk::{LumardTool, RiskLevel, ToolContext, ToolOutcome, ToolRegistry};
    use async_trait::async_trait;
    use serde_json::{json, Value};
    use std::sync::Arc;

    struct FakeReadTool;
    #[async_trait]
    impl LumardTool for FakeReadTool {
        fn name(&self) -> &'static str {
            "test.fake_read"
        }
        fn description(&self) -> &'static str {
            "test-only read tool"
        }
        fn risk(&self) -> RiskLevel {
            RiskLevel::Read
        }
        fn timeout_ms(&self) -> u64 {
            1_000
        }
        async fn execute(&self, _ctx: &ToolContext, _input: Value) -> ToolOutcome {
            ToolOutcome::ok(json!({}), "noop")
        }
    }

    struct FakeWriteTool;
    #[async_trait]
    impl LumardTool for FakeWriteTool {
        fn name(&self) -> &'static str {
            "test.fake_write"
        }
        fn description(&self) -> &'static str {
            "test-only write tool"
        }
        fn risk(&self) -> RiskLevel {
            RiskLevel::Write
        }
        fn timeout_ms(&self) -> u64 {
            1_000
        }
        async fn execute(&self, _ctx: &ToolContext, _input: Value) -> ToolOutcome {
            ToolOutcome::ok(json!({}), "noop")
        }
    }

    fn call(name: &str) -> LlmToolCall {
        LlmToolCall {
            id: "call-1".into(),
            name: name.to_string(),
            arguments: json!({}),
            provider_call_id: None,
        }
    }

    fn registry() -> ToolRegistry {
        let mut tools = ToolRegistry::new();
        tools.register(Arc::new(FakeReadTool));
        tools.register(Arc::new(FakeWriteTool));
        tools
    }

    #[test]
    fn a_registered_read_tool_is_parallel_eligible() {
        assert!(is_parallel_read_call(&registry(), &call("test.fake_read")));
    }

    #[test]
    fn a_registered_write_tool_is_not_parallel_eligible() {
        assert!(!is_parallel_read_call(
            &registry(),
            &call("test.fake_write")
        ));
    }

    #[test]
    fn an_unknown_tool_name_is_not_parallel_eligible() {
        assert!(!is_parallel_read_call(
            &registry(),
            &call("test.does_not_exist")
        ));
    }

    #[test]
    fn renders_a_successful_outcome() {
        let (rendered, trace) = render_tool_outcome(
            "test.tool",
            Some(("id".into(), ToolOutcome::ok(json!({ "x": 1 }), "deu certo"))),
        );
        let value: Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(value["ok"], true);
        assert_eq!(value["summary"], "deu certo");
        assert_eq!(value["data"]["x"], 1);
        assert_eq!(trace, "test.tool: ok — deu certo");
    }

    #[test]
    fn renders_a_failed_outcome() {
        let (rendered, trace) = render_tool_outcome(
            "test.tool",
            Some((
                "id".into(),
                ToolOutcome::err("SOME_ERROR", "mensagem", "resumo"),
            )),
        );
        let value: Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(value["ok"], false);
        assert_eq!(value["code"], "SOME_ERROR");
        assert_eq!(trace, "test.tool: erro — resumo");
    }

    #[test]
    fn renders_a_missing_tool_as_tool_not_found() {
        let (rendered, trace) = render_tool_outcome("test.tool", None);
        let value: Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(value["ok"], false);
        assert_eq!(value["code"], "TOOL_NOT_FOUND");
        assert_eq!(trace, "test.tool: ferramenta não encontrada");
    }

    #[test]
    fn compacts_only_tool_results_before_the_latest_assistant_turn() {
        let tool = |content: &str| LlmMessage {
            role: "tool".into(),
            ..LlmMessage::text("tool", content)
        };
        let big = "y".repeat(5_000);
        let mut messages = vec![
            LlmMessage::text("user", "oi"),
            LlmMessage::text("assistant", "chamando"),
            tool(&big),
            LlmMessage::text("assistant", "chamando de novo"),
            tool(&big),
        ];
        compact_stale_tool_results(&mut messages);
        assert!(messages[2].content.ends_with("[resultado antigo truncado]"));
        assert!(messages[2].content.chars().count() < 1_300);
        assert_eq!(messages[4].content, big);
        assert_eq!(messages[0].content, "oi");
    }

    #[test]
    fn truncates_an_oversized_outcome() {
        let huge = "x".repeat(50_000);
        let (rendered, _trace) = render_tool_outcome(
            "test.tool",
            Some((
                "id".into(),
                ToolOutcome::ok(json!({ "big": huge }), "resumo"),
            )),
        );
        let value: Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(value["truncated"], true);
    }
}
