use rusqlite::Row;
use serde_json::{json, Value};

pub const JOB_STATUSES: [&str; 5] = ["queued", "running", "completed", "failed", "cancelled"];

pub fn value_from_row(row: &Row<'_>) -> rusqlite::Result<Value> {
    let input: Value =
        serde_json::from_str(&row.get::<_, String>(6)?).unwrap_or_else(|_| json!({}));
    let result: Value = row
        .get::<_, Option<String>>(7)?
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or(Value::Null);
    let error: Value = row
        .get::<_, Option<String>>(8)?
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or(Value::Null);
    Ok(json!({
        "id": row.get::<_, String>(0)?, "type": row.get::<_, String>(1)?, "status": row.get::<_, String>(2)?, "channel": row.get::<_, String>(3)?,
        "projectId": row.get::<_, Option<String>>(4)?, "requestedBy": row.get::<_, String>(5)?, "input": input, "result": result, "error": error,
        "startedAt": row.get::<_, Option<String>>(9)?, "finishedAt": row.get::<_, Option<String>>(10)?, "cancelledAt": row.get::<_, Option<String>>(11)?, "createdAt": row.get::<_, String>(12)?, "updatedAt": row.get::<_, String>(13)?
    }))
}

pub fn tool_request(input: &Value) -> Option<(String, Value)> {
    let tool_name = input
        .get("toolName")
        .and_then(Value::as_str)
        .or_else(|| input.get("tool").and_then(Value::as_str))?
        .to_string();
    let arguments = input
        .get("arguments")
        .cloned()
        .or_else(|| input.get("input").cloned())
        .unwrap_or_else(|| json!({}));
    Some((tool_name, arguments))
}
