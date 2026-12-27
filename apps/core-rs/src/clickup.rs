use std::time::Duration;

use reqwest::{Client, Method};
use serde_json::{json, Value};

use crate::config::Config;

const BASE_URL: &str = "https://api.clickup.com/api/v2";

#[derive(Clone)]
pub struct ClickUpClient {
    client: Client,
    token: String,
    pub configured: bool,
}

pub fn fold(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            other => other.to_ascii_lowercase(),
        })
        .collect()
}

pub fn summarize_task(task: &Value) -> Value {
    json!({
        "id": task.get("id"),
        "name": task.get("name"),
        "status": task.get("status").and_then(|s| s.get("status")),
        "assignees": task.get("assignees").and_then(Value::as_array).map(|list| list.iter().filter_map(|a| a.get("username").and_then(Value::as_str)).collect::<Vec<_>>()).unwrap_or_default(),
        "priority": task.get("priority").and_then(|p| p.get("priority")),
        "dueDate": task.get("due_date"),
        "listId": task.get("list").and_then(|l| l.get("id")),
        "listName": task.get("list").and_then(|l| l.get("name")),
        "spaceId": task.get("space").and_then(|s| s.get("id")),
        "url": task.get("url"),
    })
}

fn priority_number(name: &str) -> Option<u8> {
    match fold(name).as_str() {
        "urgente" | "urgent" => Some(1),
        "alta" | "high" => Some(2),
        "normal" => Some(3),
        "baixa" | "low" => Some(4),
        _ => None,
    }
}

impl ClickUpClient {
    pub fn from_config(config: &Config) -> Self {
        ClickUpClient {
            client: Client::builder()
                .timeout(Duration::from_secs(15))
                .build()
                .unwrap_or_else(|_| Client::new()),
            token: config.clickup_api_token.clone(),
            configured: !config.clickup_api_token.trim().is_empty(),
        }
    }

    async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, String> {
        let mut builder = self
            .client
            .request(method, format!("{BASE_URL}{path}"))
            .header("authorization", &self.token);
        if let Some(body) = body {
            builder = builder.json(&body);
        }
        let response = builder.send().await.map_err(|error| error.to_string())?;
        if !response.status().is_success() {
            return Err(format!("CLICKUP_HTTP_{}", response.status().as_u16()));
        }
        response
            .json::<Value>()
            .await
            .map_err(|error| error.to_string())
    }

    async fn team_id(&self) -> Result<String, String> {
        let teams = self.request(Method::GET, "/team", None).await?;
        teams
            .get("teams")
            .and_then(Value::as_array)
            .and_then(|list| list.first())
            .and_then(|team| team.get("id").and_then(Value::as_str))
            .map(str::to_string)
            .ok_or_else(|| "CLICKUP_NO_WORKSPACE".to_string())
    }

    async fn user_id(&self) -> Result<i64, String> {
        let user = self.request(Method::GET, "/user", None).await?;
        user.get("user")
            .and_then(|u| u.get("id"))
            .and_then(Value::as_i64)
            .ok_or_else(|| "CLICKUP_NO_USER".to_string())
    }

    pub async fn spaces(&self, name_filter: Option<&str>) -> Result<Vec<Value>, String> {
        let team = self.team_id().await?;
        let value = self
            .request(
                Method::GET,
                &format!("/team/{team}/space?archived=false"),
                None,
            )
            .await?;
        let wanted = name_filter.map(fold);
        Ok(value
            .get("spaces")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|space| match &wanted {
                Some(wanted) => space
                    .get("name")
                    .and_then(Value::as_str)
                    .map(|name| fold(name).contains(wanted.as_str()))
                    .unwrap_or(false),
                None => true,
            })
            .collect())
    }

    pub async fn lists(&self, space_name: Option<&str>) -> Result<Vec<Value>, String> {
        let mut out = Vec::new();
        for space in self.spaces(space_name).await? {
            let Some(space_id) = space.get("id").and_then(Value::as_str) else {
                continue;
            };
            let space_label = space.get("name").cloned().unwrap_or(Value::Null);
            let folders = self
                .request(
                    Method::GET,
                    &format!("/space/{space_id}/folder?archived=false"),
                    None,
                )
                .await?;
            for folder in folders
                .get("folders")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                for list in folder
                    .get("lists")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    out.push(json!({
                        "id": list.get("id"),
                        "name": list.get("name"),
                        "folder": folder.get("name"),
                        "space": space_label,
                        "taskCount": list.get("task_count"),
                    }));
                }
            }
            let loose = self
                .request(
                    Method::GET,
                    &format!("/space/{space_id}/list?archived=false"),
                    None,
                )
                .await?;
            for list in loose
                .get("lists")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                out.push(json!({
                    "id": list.get("id"),
                    "name": list.get("name"),
                    "folder": Value::Null,
                    "space": space_label,
                    "taskCount": list.get("task_count"),
                }));
            }
        }
        Ok(out)
    }

    pub async fn tasks(
        &self,
        space_name: Option<&str>,
        only_mine: bool,
    ) -> Result<Vec<Value>, String> {
        let team = self.team_id().await?;
        let spaces = self.spaces(space_name).await?;
        if spaces.is_empty() {
            return Ok(Vec::new());
        }
        let mut query = String::from("subtasks=true&include_closed=false&order_by=due_date");
        for space in &spaces {
            if let Some(id) = space.get("id").and_then(Value::as_str) {
                query.push_str(&format!("&space_ids%5B%5D={id}"));
            }
        }
        if only_mine {
            query.push_str(&format!("&assignees%5B%5D={}", self.user_id().await?));
        }
        let value = self
            .request(Method::GET, &format!("/team/{team}/task?{query}"), None)
            .await?;
        Ok(value
            .get("tasks")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default())
    }

    pub async fn create_task(
        &self,
        list_id: &str,
        name: &str,
        description: Option<&str>,
        status: Option<&str>,
        priority: Option<&str>,
        assign_to_me: bool,
    ) -> Result<Value, String> {
        let mut body = json!({ "name": name });
        if let Some(description) = description.filter(|d| !d.trim().is_empty()) {
            body["description"] = json!(description);
        }
        if let Some(status) = status.filter(|s| !s.trim().is_empty()) {
            body["status"] = json!(status);
        }
        if let Some(priority) = priority.and_then(priority_number) {
            body["priority"] = json!(priority);
        }
        if assign_to_me {
            body["assignees"] = json!([self.user_id().await?]);
        }
        self.request(Method::POST, &format!("/list/{list_id}/task"), Some(body))
            .await
    }

    pub async fn update_task_status(&self, task_id: &str, status: &str) -> Result<Value, String> {
        self.request(
            Method::PUT,
            &format!("/task/{task_id}"),
            Some(json!({ "status": status })),
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fold_ignores_accents_and_case() {
        assert_eq!(fold("Clínica Exemplo"), "clinica exemplo");
        assert_eq!(fold("Agência"), "agencia");
    }

    #[test]
    fn priority_names_map_to_clickup_numbers() {
        assert_eq!(priority_number("Urgente"), Some(1));
        assert_eq!(priority_number("alta"), Some(2));
        assert_eq!(priority_number("baixa"), Some(4));
        assert_eq!(priority_number("qualquer"), None);
    }

    #[test]
    fn summarize_task_picks_flat_fields() {
        let task = json!({
            "id": "abc",
            "name": "Fix",
            "status": { "status": "to do" },
            "assignees": [{ "username": "Ana" }],
            "priority": null,
            "due_date": null,
            "list": { "id": "1", "name": "Sprint 13" },
            "space": { "id": "2" },
            "url": "https://app.clickup.com/t/abc"
        });
        let summary = summarize_task(&task);
        assert_eq!(summary["status"], "to do");
        assert_eq!(summary["assignees"], json!(["Ana"]));
        assert_eq!(summary["listId"], "1");
    }
}
