use serde_json::Value;

pub(super) fn extract_error_detail(body: &str) -> Option<String> {
    let payload = serde_json::from_str::<Value>(body).ok()?;
    if let Some(msg) = payload.get("error").and_then(Value::as_str) {
        let trimmed = msg.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.chars().take(200).collect());
        }
    }
    if let Some(msg) = payload
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
    {
        let trimmed = msg.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.chars().take(200).collect());
        }
    }
    if let Some(msg) = payload.get("message").and_then(Value::as_str) {
        let trimmed = msg.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.chars().take(200).collect());
        }
    }
    None
}

pub(super) fn unique(values: Vec<String>) -> Vec<String> {
    let mut output = Vec::new();
    for value in values
        .into_iter()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    {
        if !output.iter().any(|known| known == &value) {
            output.push(value);
        }
    }
    output
}

pub(super) fn trim_slash(value: &str) -> String {
    value.trim_end_matches('/').to_string()
}

pub(super) fn urlencoding(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}
