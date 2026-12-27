use std::sync::LazyLock;

use regex::{Regex, RegexBuilder};
use serde_json::Value;

static PEM_KEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----")
        .unwrap()
});
static BEARER: LazyLock<Regex> = LazyLock::new(|| {
    RegexBuilder::new(r"\bBearer\s+[A-Za-z0-9._~+/-]+=*")
        .case_insensitive(true)
        .build()
        .unwrap()
});
static CREDENTIAL_FIELD: LazyLock<Regex> = LazyLock::new(|| {
    RegexBuilder::new(
        r#"((?:["']?(?:api[_-]?key|access[_-]?token|refresh[_-]?token|client[_-]?secret|password|passwd|secret|credential)["']?\s*[:=]\s*))(?:("[^"\\]*(?:\\.[^"\\]*)*")|('[^'\\]*(?:\\.[^'\\]*)*')|([^\s"'`]+))"#,
    )
    .case_insensitive(true)
    .build()
    .unwrap()
});
static OPENAI_KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bsk-[A-Za-z0-9_-]{16,}\b").unwrap());
static STRIPE_KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bsk_(?:live|test)_[A-Za-z0-9]{16,}\b").unwrap());
static GITHUB_KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bgh[pousr]_[A-Za-z0-9]{20,}\b").unwrap());
static SLACK_KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bxox[baprs]-[A-Za-z0-9-]{16,}\b").unwrap());
static GOOGLE_KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bAIza[A-Za-z0-9_-]{30,}\b").unwrap());
static AWS_KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bAKIA[A-Z0-9]{16}\b").unwrap());
static SENSITIVE_KEY_NAME: LazyLock<Regex> = LazyLock::new(|| {
    RegexBuilder::new(r"(?:api[_-]?key|token|secret|password|credential)")
        .case_insensitive(true)
        .build()
        .unwrap()
});

static COMMAND_LINE_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    RegexBuilder::new(
        r#"(--?[A-Za-z0-9_-]*(?:token|password|passwd|secret|api[_-]?key|credential)[A-Za-z0-9_-]*)(?:=|\s+)(?:"[^"]*"|'[^']*'|\S+)"#,
    )
    .case_insensitive(true)
    .build()
    .unwrap()
});

/// A process command line: the usual redaction plus `--token xxx` /
/// `--password=xxx` style flags, which carry the secret as the next word.
pub fn redact_command_line(value: &str) -> String {
    let flags = COMMAND_LINE_SECRET.replace_all(value, "$1=[REDACTED]");
    redact_sensitive_text(&flags)
}

/// Redacts credential-shaped text before it crosses the model, log or storage boundary.
pub fn redact_sensitive_text(value: &str) -> String {
    let value = PEM_KEY.replace_all(value, "[PRIVATE KEY REDACTED]");
    let value = BEARER.replace_all(&value, "Bearer [REDACTED]");
    let value = CREDENTIAL_FIELD.replace_all(&value, |caps: &regex::Captures| {
        let prefix = &caps[1];
        if caps.get(2).is_some() {
            format!(r#"{}"[REDACTED]""#, prefix)
        } else if caps.get(3).is_some() {
            format!("{}'[REDACTED]'", prefix)
        } else {
            format!("{}[REDACTED]", prefix)
        }
    });
    let value = OPENAI_KEY.replace_all(&value, "[REDACTED_KEY]");
    let value = STRIPE_KEY.replace_all(&value, "[REDACTED_KEY]");
    let value = GITHUB_KEY.replace_all(&value, "[REDACTED_KEY]");
    let value = SLACK_KEY.replace_all(&value, "[REDACTED_KEY]");
    let value = GOOGLE_KEY.replace_all(&value, "[REDACTED_KEY]");
    let value = AWS_KEY.replace_all(&value, "[REDACTED_KEY]");
    value.into_owned()
}

/// Direct port of redactSensitiveValue: recurses through JSON, fully replaces
/// any object value whose KEY looks credential-shaped, text-scans every other
/// string leaf.
pub fn redact_sensitive_value(value: &Value) -> Value {
    match value {
        Value::String(text) => Value::String(redact_sensitive_text(text)),
        Value::Array(items) => Value::Array(items.iter().map(redact_sensitive_value).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, nested)| {
                    let redacted = if SENSITIVE_KEY_NAME.is_match(key) {
                        Value::String("[REDACTED]".to_string())
                    } else {
                        redact_sensitive_value(nested)
                    };
                    (key.clone(), redacted)
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn removes_credential_like_values_from_text() {
        assert_eq!(
            redact_sensitive_text(
                "OPENAI_API_KEY=not-a-real-key\nAuthorization: Bearer abc.def.ghi"
            ),
            "OPENAI_API_KEY=[REDACTED]\nAuthorization: Bearer [REDACTED]"
        );
    }

    #[test]
    fn redacts_sensitive_object_fields_recursively() {
        let input =
            json!({ "token": "value", "nested": [{ "password": "value", "note": "safe" }] });
        let expected = json!({ "token": "[REDACTED]", "nested": [{ "password": "[REDACTED]", "note": "safe" }] });
        assert_eq!(redact_sensitive_value(&input), expected);
    }

    #[test]
    fn redacts_quoted_keys_and_values_with_spaces() {
        assert_eq!(
            redact_sensitive_text(r#"{"apiKey": "secret-value-123"}"#),
            r#"{"apiKey": "[REDACTED]"}"#
        );
        assert_eq!(
            redact_sensitive_text(r#"password="super secret password with spaces""#),
            r#"password="[REDACTED]""#
        );
        assert_eq!(
            redact_sensitive_text("password='another secret with spaces'"),
            "password='[REDACTED]'"
        );
        assert_eq!(
            redact_sensitive_text(r#"{"client_secret": "abc \" escaped", "access_token": 'xyz'}"#),
            r#"{"client_secret": "[REDACTED]", "access_token": '[REDACTED]'}"#
        );
    }
}

#[cfg(test)]
mod command_line_tests {
    use super::*;

    #[test]
    fn hides_secrets_passed_as_flags() {
        let line = "app --port 80 --token abc123 --db-password=hunter2 -k 'x y'";
        let out = redact_command_line(line);
        assert!(!out.contains("abc123") && !out.contains("hunter2"));
        assert!(out.contains("--port 80"));
    }
}
