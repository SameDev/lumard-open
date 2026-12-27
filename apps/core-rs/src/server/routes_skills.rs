use axum::extract::{Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::SharedState;
use crate::skills::{search_summary, SkillEntry};

const LIST_LIMIT: usize = 40;

#[derive(Debug, Deserialize)]
pub struct SkillsQuery {
    pub q: Option<String>,
}

fn view(entry: &SkillEntry) -> Value {
    json!({
        "name": entry.name,
        "description": search_summary(entry),
        "trusted": entry.trusted,
    })
}

pub async fn list(
    State(state): State<SharedState>,
    Query(query): Query<SkillsQuery>,
) -> Json<Value> {
    let index = state.skills.clone();
    let text = query.q.unwrap_or_default().trim().to_string();
    let skills = tokio::task::spawn_blocking(move || {
        if text.is_empty() {
            let mut trusted: Vec<SkillEntry> = index
                .entries()
                .into_iter()
                .filter(|entry| entry.trusted)
                .collect();
            trusted.sort_by(|left, right| left.name.cmp(&right.name));
            trusted.iter().map(view).collect::<Vec<Value>>()
        } else {
            index
                .search(&text, LIST_LIMIT)
                .iter()
                .map(|(entry, _)| view(entry))
                .collect()
        }
    })
    .await
    .unwrap_or_default();
    Json(json!({ "skills": skills }))
}
