use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Mirrors packages/tool-sdk/src/index.ts's RiskLevel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RiskLevel {
    Read,
    Write,
    Dangerous,
}

impl RiskLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            RiskLevel::Read => "read",
            RiskLevel::Write => "write",
            RiskLevel::Dangerous => "dangerous",
        }
    }
}

/// Who could have authored the text a tool's successful result carries.
/// `External` (the default, so a new integration fails closed) means
/// content from outside the user's machine — a web page, an issue body, a
/// Telegram message, a ClickUp task — that may carry injected
/// instructions; the agent loop taints the rest of the turn after one.
/// `Local` is reserved for tools that only report state Lumard or the user's
/// own machine produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentTrust {
    Local,
    External,
}

pub struct ToolContext {
    pub correlation_id: String,
    pub local_control: bool,
    /// True once this turn has read content from a tool whose
    /// `output_trust` is `External` — set by the agent loop and
    /// checked by `tools::local::local_gate` to block local-control tools
    /// for the rest of the turn, closing the indirect-prompt-injection gap
    /// where that content could otherwise steer a filesystem/terminal call.
    pub tainted: bool,
}

/// Mirrors ToolResult<T> in packages/tool-sdk: either a typed ok payload with
/// a human summary, or a {code, message, summary} failure — never a bare Err.
pub enum ToolOutcome {
    Ok {
        data: Value,
        summary: String,
    },
    Err {
        code: &'static str,
        message: String,
        summary: String,
    },
}

impl ToolOutcome {
    pub fn ok(data: Value, summary: impl Into<String>) -> Self {
        ToolOutcome::Ok {
            data,
            summary: summary.into(),
        }
    }

    pub fn err(code: &'static str, message: impl Into<String>, summary: impl Into<String>) -> Self {
        ToolOutcome::Err {
            code,
            message: message.into(),
            summary: summary.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDescriptor {
    pub name: &'static str,
    pub description: &'static str,
    pub risk: RiskLevel,
    pub timeout_ms: u64,
    pub requires_local_control: bool,
    pub parameters: Value,
}

/// Mirrors LumardTool<TInput, TOutput> in packages/tool-sdk. Each tool parses
/// its own `input: Value` instead of a generic schema-driven parse step,
/// matching this codebase's preference for dense per-tool functions over a
/// schema-generic layer.
#[async_trait]
pub trait LumardTool: Send + Sync {
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn risk(&self) -> RiskLevel;
    fn timeout_ms(&self) -> u64;
    fn parameters(&self) -> Value {
        serde_json::json!({ "type": "object", "properties": {}, "additionalProperties": false })
    }
    /// Mirrors LumardTool's optional `requiresLocalControl` field: write tools
    /// gated by the localControl opt-in and bypass manual confirmation by
    /// design; the confirmation engine rejects these tools explicitly.
    fn requires_local_control(&self) -> bool {
        false
    }
    fn output_trust(&self) -> ContentTrust {
        ContentTrust::External
    }
    async fn execute(&self, ctx: &ToolContext, input: Value) -> ToolOutcome;
}

/// Mirrors ToolRegistry in packages/tool-sdk: register/get/list/execute over
/// a name-keyed map of tools.
#[derive(Default)]
pub struct ToolRegistry {
    tools: HashMap<&'static str, Arc<dyn LumardTool>>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        ToolRegistry {
            tools: HashMap::new(),
        }
    }

    /// Panics on a duplicate name, which is a startup-time programmer error,
    /// never a runtime condition a caller should recover from.
    pub fn register(&mut self, tool: Arc<dyn LumardTool>) {
        let name = tool.name();
        if self.tools.insert(name, tool).is_some() {
            panic!("TOOL_ALREADY_REGISTERED: {name}");
        }
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn LumardTool>> {
        self.tools.get(name).cloned()
    }

    pub fn list(&self) -> Vec<ToolDescriptor> {
        let mut descriptors: Vec<ToolDescriptor> = self
            .tools
            .values()
            .map(|tool| ToolDescriptor {
                name: tool.name(),
                description: tool.description(),
                risk: tool.risk(),
                timeout_ms: tool.timeout_ms(),
                requires_local_control: tool.requires_local_control(),
                parameters: tool.parameters(),
            })
            .collect();
        descriptors.sort_by_key(|d| d.name);
        descriptors
    }

    pub async fn execute(
        &self,
        name: &str,
        input: Value,
        ctx: &ToolContext,
    ) -> Option<ToolOutcome> {
        let tool = self.get(name)?;
        Some(tool.execute(ctx, input).await)
    }
}
