use lumard_language::{tr, trf};
use std::time::Duration;

use reqwest::{Client, Method};
use serde_json::Value;

use crate::config::Settings;

pub struct Api {
    pub settings: Settings,
    http: Client,
}

impl Api {
    pub fn new(settings: Settings) -> Self {
        Api {
            settings,
            http: Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(60))
                .build()
                .unwrap_or_default(),
        }
    }

    pub async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, String> {
        let mut request = self
            .http
            .request(method, format!("{}{}", self.settings.url, path))
            .bearer_auth(&self.settings.token);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request
            .send()
            .await
            .map_err(|error| explain_network_error(&error))?;
        let status = response.status();
        let body: Value = response.json().await.unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(body);
        }
        let message = body
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| {
                trf!(
                    "o servidor respondeu {status}",
                    "the server answered {status}"
                )
            });
        Err(match status.as_u16() {
            401 => tr(
                "Token recusado. Rode `lumard login` de novo.",
                "Token refused. Run `lumard login` again.",
            )
            .to_string(),
            403 => trf!(
                "Origem não permitida pelo servidor ({message}).",
                "Origin not allowed by the server ({message})."
            ),
            429 => message,
            _ => message,
        })
    }

    pub async fn get(&self, path: &str) -> Result<Value, String> {
        self.request(Method::GET, path, None).await
    }

    pub async fn post(&self, path: &str, body: Value) -> Result<Value, String> {
        self.request(Method::POST, path, Some(body)).await
    }

    /// Git fetch/pull/push can run repository hooks, so give them the Core's
    /// 180-second operation window instead of the normal 60-second API limit.
    pub async fn post_long(&self, path: &str, body: Value) -> Result<Value, String> {
        let request = self
            .http
            .post(format!("{}{}", self.settings.url, path))
            .bearer_auth(&self.settings.token)
            .json(&body)
            .timeout(Duration::from_secs(180));
        let response = request
            .send()
            .await
            .map_err(|error| explain_network_error(&error))?;
        let status = response.status();
        let body: Value = response.json().await.unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(body);
        }
        let message = body
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| {
                trf!(
                    "o servidor respondeu {status}",
                    "the server answered {status}"
                )
            });
        Err(match status.as_u16() {
            401 => tr(
                "Token recusado. Rode `lumard login` de novo.",
                "Token refused. Run `lumard login` again.",
            )
            .to_string(),
            403 => trf!(
                "Origem não permitida pelo servidor ({message}).",
                "Origin not allowed by the server ({message})."
            ),
            429 => message,
            _ => message,
        })
    }
}

fn explain_network_error(error: &reqwest::Error) -> String {
    if error.is_connect() || error.is_timeout() {
        tr("Não consegui falar com o Lumard. Confira se o Tailscale está ligado e se o core tem LUMARD_REMOTE_ADDRS.", "I could not reach Lumard. Check that Tailscale is on and that the core has LUMARD_REMOTE_ADDRS.").to_string()
    } else {
        error.to_string()
    }
}

/// A pending confirmation id may be given as a prefix; it must pick exactly one.
pub fn resolve_prefix(ids: &[String], prefix: &str) -> Result<String, String> {
    let matches: Vec<&String> = ids.iter().filter(|id| id.starts_with(prefix)).collect();
    match matches.as_slice() {
        [one] => Ok((*one).clone()),
        [] => Err(trf!(
            "Nenhuma confirmação pendente começa com \"{prefix}\".",
            "No pending confirmation starts with \"{prefix}\"."
        )),
        _ => Err(trf!(
            "Mais de uma confirmação começa com \"{prefix}\"; use mais caracteres.",
            "More than one confirmation starts with \"{prefix}\"; use more characters."
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_unique_prefixes_only() {
        let ids = vec![
            "abc123".to_string(),
            "abd456".to_string(),
            "xyz789".to_string(),
        ];
        assert_eq!(resolve_prefix(&ids, "xy").as_deref(), Ok("xyz789"));
        assert!(resolve_prefix(&ids, "ab")
            .expect_err("ambiguous")
            .contains("Mais de uma"));
        assert!(resolve_prefix(&ids, "zz")
            .expect_err("none")
            .contains("Nenhuma"));
    }
}
