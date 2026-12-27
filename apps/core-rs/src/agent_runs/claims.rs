use serde::Serialize;
use serde_json::Value;

use super::{REPORT_BEGIN, REPORT_END};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ClaimedCheck {
    pub command: String,
    pub result: String,
}

/// What the agent says it did, from the block the instruction asked for.
/// These are claims: they are reported next to the Git evidence, never in
/// place of it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct AgentClaims {
    pub files: Vec<String>,
    pub checks: Vec<ClaimedCheck>,
    pub failures: Vec<String>,
    pub decisions: Vec<String>,
}

fn strings(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(|text| text.chars().take(300).collect())
                .collect()
        })
        .unwrap_or_default()
}

fn is_placeholder(text: &str) -> bool {
    let text = text.trim();
    text.starts_with('<') && text.ends_with('>')
}

fn parse_claims(block: &str) -> Option<AgentClaims> {
    let value: Value = serde_json::from_str(block.trim()).ok()?;
    let mut claims = AgentClaims {
        files: strings(&value, "arquivos"),
        failures: strings(&value, "falhas"),
        decisions: strings(&value, "decisoes"),
        ..AgentClaims::default()
    };
    for check in value
        .get("verificacoes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        claims.checks.push(ClaimedCheck {
            command: check
                .get("comando")
                .and_then(Value::as_str)
                .unwrap_or("")
                .chars()
                .take(200)
                .collect(),
            result: check
                .get("resultado")
                .and_then(Value::as_str)
                .unwrap_or("")
                .chars()
                .take(40)
                .collect(),
        });
    }
    let all_text = claims
        .files
        .iter()
        .chain(&claims.failures)
        .chain(&claims.decisions)
        .chain(claims.checks.iter().map(|check| &check.command))
        .chain(claims.checks.iter().map(|check| &check.result));
    if all_text.into_iter().any(|text| is_placeholder(text)) {
        return None;
    }
    Some(claims)
}

/// The last well-formed report block in the terminal text. The block the
/// instruction itself shows (with `<placeholders>`) is skipped, and a block
/// that does not parse is ignored rather than guessed at.
pub fn extract_claims(terminal_text: &str) -> Option<AgentClaims> {
    let mut found = None;
    let mut rest = terminal_text;
    while let Some(start) = rest.find(REPORT_BEGIN) {
        let after = &rest[start + REPORT_BEGIN.len()..];
        let Some(end) = after.find(REPORT_END) else {
            break;
        };
        if let Some(claims) = parse_claims(&after[..end]) {
            found = Some(claims);
        }
        rest = &after[end + REPORT_END.len()..];
    }
    found
}
