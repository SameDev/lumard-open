use lumard_language::{tr, trf};
use std::time::Duration;

use async_trait::async_trait;
use reqwest::Client;
use serde_json::{json, Value};
use tokio::sync::Mutex;

use super::docker::normalize_state;
use super::{ContainerAction, InfraContainer, InfraHost, InfraProvider, InfraSource};
use crate::config::Config;

pub struct CasaOsProvider {
    base_url: String,
    username: String,
    password: String,
    http: Client,
    token: Mutex<Option<String>>,
}

pub(super) fn json_number(value: &Value, path: &[&str]) -> Option<f64> {
    path.iter()
        .try_fold(value, |node, key| node.get(*key))
        .and_then(Value::as_f64)
}

pub(super) fn parse_casaos_utilization(data: &Value) -> InfraHost {
    let bytes = |path: &[&str]| json_number(data, path).map(|value| value as u64);
    let net: Vec<&Value> = data
        .get("net")
        .and_then(Value::as_array)
        .map(|interfaces| interfaces.iter().collect())
        .unwrap_or_default();
    let sum = |key: &str| {
        net.iter()
            .filter_map(|interface| interface.get(key).and_then(Value::as_f64))
            .sum::<f64>() as u64
    };
    InfraHost {
        cpu_percent: json_number(data, &["cpu", "percent"]),
        temperature_celsius: json_number(data, &["cpu", "temperature"]),
        memory_used_bytes: bytes(&["mem", "used"]).unwrap_or(0),
        memory_total_bytes: bytes(&["mem", "total"]).unwrap_or(0),
        disk_used_bytes: bytes(&["sys_disk", "used"]),
        disk_total_bytes: bytes(&["sys_disk", "size"]),
        net_rx_bytes: (!net.is_empty()).then(|| sum("bytesRecv")),
        net_tx_bytes: (!net.is_empty()).then(|| sum("bytesSent")),
        uptime_seconds: None,
    }
}

pub(super) fn parse_casaos_apps(data: &Value) -> Vec<InfraContainer> {
    data.as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let text = |key: &str| {
                        item.get(key)
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string()
                    };
                    let id = text("name");
                    if id.is_empty() {
                        return None;
                    }
                    let name = if text("app_type") == "container" {
                        id.chars().take(12).collect()
                    } else {
                        id.clone()
                    };
                    let ports = match item.get("port") {
                        Some(Value::String(port)) if !port.is_empty() => vec![port.clone()],
                        Some(Value::Number(port)) => vec![port.to_string()],
                        _ => Vec::new(),
                    };
                    Some(InfraContainer {
                        id,
                        name,
                        image: text("image"),
                        state: normalize_state(&text("status")).to_string(),
                        status: text("status"),
                        cpu_percent: None,
                        memory_bytes: None,
                        ports,
                        controllable: false,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

impl CasaOsProvider {
    pub fn from_config(config: &Config) -> Self {
        CasaOsProvider {
            base_url: config.casaos_base_url.trim_end_matches('/').to_string(),
            username: config.casaos_username.clone(),
            password: config.casaos_password.clone(),
            http: Client::builder()
                .timeout(Duration::from_secs(6))
                .user_agent(concat!("lumard/", env!("CARGO_PKG_VERSION")))
                .build()
                .unwrap_or_default(),
            token: Mutex::new(None),
        }
    }

    pub fn configured(&self) -> bool {
        !self.base_url.is_empty() && !self.username.is_empty() && !self.password.is_empty()
    }

    async fn login(&self) -> Result<String, String> {
        let response = self
            .http
            .post(format!("{}/v1/users/login", self.base_url))
            .json(&json!({ "username": self.username, "password": self.password }))
            .send()
            .await
            .map_err(|_| tr("O CasaOS não respondeu.", "CasaOS did not answer.").to_string())?;
        if !response.status().is_success() {
            return Err(trf!(
                "O CasaOS recusou o login (HTTP {}).",
                "CasaOS refused the login (HTTP {}).",
                response.status().as_u16()
            ));
        }
        let body: Value = response.json().await.map_err(|_| {
            tr(
                "Resposta de login do CasaOS ilegível.",
                "Unreadable login answer from CasaOS.",
            )
            .to_string()
        })?;
        let token = body
            .pointer("/data/token/access_token")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                tr(
                    "O CasaOS não devolveu token de acesso.",
                    "CasaOS did not return an access token.",
                )
                .to_string()
            })?
            .to_string();
        *self.token.lock().await = Some(token.clone());
        Ok(token)
    }

    async fn get(&self, path: &str) -> Result<Value, String> {
        for attempt in 0..2 {
            let cached = self.token.lock().await.clone();
            let token = match cached {
                Some(token) if attempt == 0 => token,
                _ => self.login().await?,
            };
            let response = self
                .http
                .get(format!("{}{}", self.base_url, path))
                .header("Authorization", token)
                .send()
                .await
                .map_err(|_| tr("O CasaOS não respondeu.", "CasaOS did not answer.").to_string())?;
            if response.status().as_u16() == 401 && attempt == 0 {
                continue;
            }
            if !response.status().is_success() {
                return Err(trf!(
                    "O CasaOS respondeu HTTP {} em {path}.",
                    "CasaOS answered HTTP {} at {path}.",
                    response.status().as_u16()
                ));
            }
            let body: Value = response.json().await.map_err(|_| {
                trf!(
                    "Resposta ilegível do CasaOS em {path}.",
                    "Unreadable answer from CasaOS at {path}."
                )
            })?;
            return Ok(body.get("data").cloned().unwrap_or(body));
        }
        Err(tr(
            "O CasaOS recusou as credenciais.",
            "CasaOS refused the credentials.",
        )
        .to_string())
    }
}

#[async_trait]
impl InfraProvider for CasaOsProvider {
    fn id(&self) -> &'static str {
        "casaos"
    }

    fn label(&self) -> &'static str {
        "CasaOS"
    }

    async fn snapshot(&self) -> Result<InfraSource, String> {
        let utilization = self.get("/v1/sys/utilization").await?;
        let containers = self
            .get("/v2/app_management/web/appgrid")
            .await
            .unwrap_or(Value::Null);
        Ok(InfraSource {
            id: self.id().to_string(),
            label: self.label().to_string(),
            online: true,
            error: None,
            host: Some(parse_casaos_utilization(&utilization)),
            containers: parse_casaos_apps(&containers),
        })
    }

    async fn container_action(
        &self,
        _container_id: &str,
        _action: ContainerAction,
    ) -> Result<String, String> {
        Err(tr(
            "Ações em containers do CasaOS ainda não estão disponíveis; só leitura.",
            "Actions on CasaOS containers are not available yet; read only.",
        )
        .to_string())
    }
}
