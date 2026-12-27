use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::Local;
use rusqlite::Connection;
use serde_json::{json, Value};

use crate::routine_alerts::{self, AlertError, AlertInput};
use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};

pub struct RoutineAlertListTool {
    pub db: Arc<Mutex<Connection>>,
}
pub struct RoutineAlertSaveTool {
    pub db: Arc<Mutex<Connection>>,
}
pub struct RoutineAlertSkipTool {
    pub db: Arc<Mutex<Connection>>,
}

fn failure(error: AlertError) -> ToolOutcome {
    ToolOutcome::err(
        error.code(),
        error.message(),
        "Aviso de rotina não atualizado",
    )
}

fn unavailable() -> ToolOutcome {
    failure(AlertError::Database)
}

fn text(input: &Value, field: &str) -> String {
    input
        .get(field)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn days(input: &Value) -> Vec<String> {
    input
        .get("weekdays")
        .and_then(Value::as_array)
        .map(|days| {
            days.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

#[async_trait]
impl LumardTool for RoutineAlertListTool {
    fn name(&self) -> &'static str {
        "routine_alert.list"
    }
    fn description(&self) -> &'static str {
        "Lista os avisos recorrentes da rotina do usuário (horário, dias da semana, ativo, se foi pulado hoje)."
    }
    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }
    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }
    fn timeout_ms(&self) -> u64 {
        5_000
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": {}, "additionalProperties": false })
    }
    async fn execute(&self, _ctx: &ToolContext, _input: Value) -> ToolOutcome {
        let Ok(conn) = self.db.lock() else {
            return unavailable();
        };
        match routine_alerts::list(&conn) {
            Ok(alerts) => {
                let count = alerts.len();
                ToolOutcome::ok(
                    json!({ "alerts": alerts }),
                    format!("{count} aviso(s) de rotina"),
                )
            }
            Err(error) => failure(error),
        }
    }
}

#[async_trait]
impl LumardTool for RoutineAlertSaveTool {
    fn name(&self) -> &'static str {
        "routine_alert.save"
    }
    fn description(&self) -> &'static str {
        "Cria ou atualiza (com id) um aviso recorrente da rotina; exige confirmação do usuário. Entregue pelo alerta do Lumard no horário local, só nos weekdays (seg, ter, qua, qui, sex, sab, dom). Para desligar sem apagar, enabled=false. Crie só o que o usuário pediu."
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
                "id": { "type": "string", "description": "Presente para atualizar um aviso existente" },
                "title": { "type": "string", "minLength": 1, "maxLength": 80 },
                "message": { "type": "string", "minLength": 1, "maxLength": 300 },
                "timeOfDay": { "type": "string", "description": "HH:MM, fuso local" },
                "weekdays": { "type": "array", "items": { "type": "string", "enum": ["seg", "ter", "qua", "qui", "sex", "sab", "dom"] }, "minItems": 1 },
                "enabled": { "type": "boolean" }
            },
            "required": ["title", "message", "timeOfDay", "weekdays"],
            "additionalProperties": false
        })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let alert = AlertInput {
            title: text(&input, "title"),
            message: text(&input, "message"),
            time_of_day: text(&input, "timeOfDay"),
            weekdays: days(&input),
            enabled: input
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true),
        };
        let Ok(conn) = self.db.lock() else {
            return unavailable();
        };
        let saved = match input.get("id").and_then(Value::as_str) {
            Some(id) => routine_alerts::update(&conn, id, alert),
            None => routine_alerts::create(&conn, alert),
        };
        match saved {
            Ok(alert) => {
                let summary = format!(
                    "Aviso \"{}\" às {} ({})",
                    alert.title,
                    alert.time_of_day,
                    alert.weekdays.join(", ")
                );
                ToolOutcome::ok(json!({ "alert": alert }), summary)
            }
            Err(error) => failure(error),
        }
    }
}

#[async_trait]
impl LumardTool for RoutineAlertSkipTool {
    fn name(&self) -> &'static str {
        "routine_alert.skip_today"
    }
    fn description(&self) -> &'static str {
        "Pula só a ocorrência de hoje de um aviso de rotina (dia ruim ou caótico), mantendo a regra; skip=false desfaz. Exige confirmação do usuário."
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
                "id": { "type": "string", "minLength": 1 },
                "skip": { "type": "boolean" }
            },
            "required": ["id"],
            "additionalProperties": false
        })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let skip = input.get("skip").and_then(Value::as_bool).unwrap_or(true);
        let Ok(conn) = self.db.lock() else {
            return unavailable();
        };
        match routine_alerts::set_skip_today(
            &conn,
            &text(&input, "id"),
            skip,
            Local::now().date_naive(),
        ) {
            Ok(alert) => {
                let summary = if skip {
                    format!("Aviso \"{}\" pulado hoje", alert.title)
                } else {
                    format!("Aviso \"{}\" volta a valer hoje", alert.title)
                };
                ToolOutcome::ok(json!({ "alert": alert }), summary)
            }
            Err(error) => failure(error),
        }
    }
}
