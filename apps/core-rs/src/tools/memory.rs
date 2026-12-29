mod guards;
mod proposal;
#[cfg(test)]
mod tests;

pub(crate) use self::guards::{looks_like_instruction, sensitive_reason, transient_reason};
pub use self::proposal::{prepare_proposal, ProposalContext};

use self::guards::{clip, redact_memory_text};
use self::proposal::{find_duplicate, load_memory, text_field, validated_proposal};
use lumard_language::{tr, trf};

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use crate::tool_router::normalize;
use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};
use crate::util::{new_id, now};

pub const SAVE_TOOL: &str = "memory.save";
pub const FORGET_TOOL: &str = "memory.forget";

/// What Lumard may propose on its own: durable context worth carrying
/// across conversations. Identity, ideas and general knowledge stay with
/// the user's explicit "lembra que…" and the app.
const PROPOSABLE_CATEGORIES: &[&str] = &["preference", "decision", "person", "project", "pending"];
const BASES: &[&str] = &["explicit", "inferred"];
const TITLE_MAX_CHARS: usize = 80;
const CONTENT_MAX_CHARS: usize = 500;
const EVIDENCE_MIN_CHARS: usize = 8;
const EVIDENCE_MAX_CHARS: usize = 300;
/// Evidence must come from one of the user's latest messages in this
/// session — the subject of a proposal is what he just said, not something
/// from an hour-long scrollback.
const EVIDENCE_USER_MESSAGES: i64 = 6;
const PROPOSALS_PER_TURN: usize = 1;
const DUPLICATE_SIMILARITY: f64 = 0.8;
const REJECTED_LOOKBACK_DAYS: i64 = 30;
const DESCRIPTION_MAX_CHARS: usize = 400;
/// A rejected confirmation only keeps its (clipped) description, so the
/// match against it uses the start of the content.
const REJECTED_MATCH_CHARS: usize = 120;

/// Why a memory call was turned down — sent back to the model as a tool
/// result before any confirmation exists, or as the tool's own error.
#[derive(Debug)]
pub struct Refusal {
    pub code: &'static str,
    pub message: String,
}

impl Refusal {
    pub fn to_json(&self) -> Value {
        json!({ "ok": false, "code": self.code, "message": self.message })
    }

    fn into_outcome(self) -> ToolOutcome {
        ToolOutcome::err(self.code, self.message.clone(), self.message)
    }
}

pub fn is_memory_tool(name: &str) -> bool {
    matches!(name, SAVE_TOOL | FORGET_TOOL)
}

fn refusal(code: &'static str, message: impl Into<String>) -> Refusal {
    Refusal {
        code,
        message: message.into(),
    }
}

fn unavailable_refusal() -> Refusal {
    refusal(
        "DATABASE_UNAVAILABLE",
        tr("Banco de dados indisponível.", "Database unavailable."),
    )
}
/// Saves (or corrects) a memory Lumard proposed. Only reachable through the
/// confirmation engine: `risk` is `write` and the agent loop vets every
pub struct MemorySaveTool {
    pub db: Arc<Mutex<Connection>>,
}

/// Deletes a memory after the user asked for it and confirmed.
pub struct MemoryForgetTool {
    pub db: Arc<Mutex<Connection>>,
}

#[async_trait]
impl LumardTool for MemorySaveTool {
    fn name(&self) -> &'static str {
        SAVE_TOOL
    }
    fn description(&self) -> &'static str {
        tr("Propõe guardar (ou corrigir, com replacesId) uma memória duradoura sobre o usuário: preferência estável, decisão de projeto, contexto de pessoa/projeto ou pendência real. evidence é um trecho literal de uma mensagem dele nesta conversa; basis explicit só se ele disse isso, senão inferred. Só grava após confirmação do usuário.", "Proposes saving (or correcting, with replacesId) a lasting memory about the user: stable preference, project decision, context about a person/project or a real to-do. evidence is a literal excerpt of a message of theirs in this conversation; basis explicit only if they said that, otherwise inferred. Only saved after the user's confirmation.")
    }
    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }
    fn timeout_ms(&self) -> u64 {
        5_000
    }
    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "category": { "type": "string", "enum": PROPOSABLE_CATEGORIES },
                "title": { "type": "string", "minLength": 1, "maxLength": TITLE_MAX_CHARS },
                "content": { "type": "string", "minLength": 1, "maxLength": CONTENT_MAX_CHARS },
                "basis": { "type": "string", "enum": BASES },
                "evidence": { "type": "string", "minLength": EVIDENCE_MIN_CHARS, "maxLength": EVIDENCE_MAX_CHARS },
                "replacesId": { "type": "string" }
            },
            "required": ["category", "title", "content", "basis", "evidence"],
            "additionalProperties": false
        })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let proposal = match validated_proposal(&input) {
            Ok(proposal) => proposal,
            Err(refusal) => return refusal.into_outcome(),
        };
        let evidence = input["evidence"]
            .as_str()
            .map(|evidence| clip(&redact_memory_text(evidence.trim()), EVIDENCE_MAX_CHARS));
        let source_message_id = input["sourceMessageId"].as_str().map(str::to_string);
        let Ok(conn) = self.db.lock() else {
            return unavailable_refusal().into_outcome();
        };
        let source_session_id = match input["sourceSessionId"].as_str() {
            Some(id) => match conn
                .query_row("SELECT 1 FROM sessions WHERE id = ?1", params![id], |_| {
                    Ok(())
                })
                .optional()
            {
                Ok(Some(())) => Some(id.to_string()),
                Ok(None) => None,
                Err(_) => return unavailable_refusal().into_outcome(),
            },
            None => None,
        };
        match find_duplicate(&conn, &proposal.content, proposal.replaces_id.as_deref()) {
            Ok(Some(existing)) => {
                return ToolOutcome::err(
                    "MEMORY_DUPLICATE",
                    trf!(
                        "Já existe a memória «{}».",
                        "The memory «{}» already exists.",
                        existing.title
                    ),
                    tr("Memória já existente", "Memory already exists"),
                )
            }
            Ok(None) => {}
            Err(_) => return unavailable_refusal().into_outcome(),
        }
        let timestamp = now();
        let (id, verb) = match &proposal.replaces_id {
            Some(id) => {
                let updated = conn.execute(
                    "UPDATE memories SET category=?1, title=?2, content=?3, basis=?4, evidence=?5, source_message_id=?6, source_session_id=COALESCE(?7, source_session_id), updated_at=?8 WHERE id=?9",
                    params![proposal.category, proposal.title, proposal.content, proposal.basis, evidence, source_message_id, source_session_id, timestamp, id],
                );
                match updated {
                    Ok(0) => {
                        return ToolOutcome::err(
                            "MEMORY_NOT_FOUND",
                            tr(
                                "A memória a corrigir não existe mais.",
                                "The memory to correct no longer exists.",
                            ),
                            tr("Memória não encontrada", "Memory not found"),
                        )
                    }
                    Ok(_) => (id.clone(), tr("corrigida", "corrected")),
                    Err(_) => return unavailable_refusal().into_outcome(),
                }
            }
            None => {
                let id = new_id();
                if conn
                    .execute(
                        "INSERT INTO memories (id, category, title, content, source_session_id, basis, evidence, source_message_id, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?9)",
                        params![id, proposal.category, proposal.title, proposal.content, source_session_id, proposal.basis, evidence, source_message_id, timestamp],
                    )
                    .is_err()
                {
                    return unavailable_refusal().into_outcome();
                }
                (id, tr("salva", "saved"))
            }
        };
        match load_memory(&conn, &id) {
            Ok(Some(memory)) => ToolOutcome::ok(
                json!({ "memory": memory }),
                trf!("Memória {verb}: {}", "Memory {verb}: {}", memory.title),
            ),
            _ => unavailable_refusal().into_outcome(),
        }
    }
}

#[async_trait]
impl LumardTool for MemoryForgetTool {
    fn name(&self) -> &'static str {
        FORGET_TOOL
    }
    fn description(&self) -> &'static str {
        tr("Propõe apagar uma memória carregada (pelo id) quando o usuário pede para esquecê-la; evidence é o trecho literal do pedido dele. Só apaga após confirmação.", "Proposes deleting a loaded memory (by id) when the user asks to forget it; evidence is the literal excerpt of their request. Only deleted after confirmation.")
    }
    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Write
    }
    fn timeout_ms(&self) -> u64 {
        5_000
    }
    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": { "type": "string" },
                "evidence": { "type": "string", "minLength": EVIDENCE_MIN_CHARS, "maxLength": EVIDENCE_MAX_CHARS }
            },
            "required": ["id", "evidence"],
            "additionalProperties": false
        })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let id = match text_field(&input, "id", 100) {
            Ok(id) => id,
            Err(refusal) => return refusal.into_outcome(),
        };
        let Ok(conn) = self.db.lock() else {
            return unavailable_refusal().into_outcome();
        };
        let title = match load_memory(&conn, &id) {
            Ok(Some(memory)) => memory.title,
            Ok(None) => {
                return ToolOutcome::err(
                    "MEMORY_NOT_FOUND",
                    tr("A memória não existe mais.", "The memory no longer exists."),
                    tr("Memória não encontrada", "Memory not found"),
                )
            }
            Err(refusal) => return refusal.into_outcome(),
        };
        match conn.execute("DELETE FROM memories WHERE id = ?1", params![id]) {
            Ok(_) => ToolOutcome::ok(
                json!({ "id": id }),
                trf!("Memória apagada: {title}", "Memory deleted: {title}"),
            ),
            Err(_) => unavailable_refusal().into_outcome(),
        }
    }
}
