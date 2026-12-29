use lumard_language::{tr, trf};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, Local, Utc};
use rusqlite::{params, Connection};
use serde_json::{json, Value};

use crate::focus::{
    cycles_that_fit, parse_deadline, Focus, FocusError, FocusSession, FocusState, Preset, Record,
    StartInput,
};
use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};

const PLAN_TASK_LIMIT: i64 = 8;

pub struct FocusStatusTool {
    pub focus: Focus,
}
pub struct FocusPlanTool {
    pub focus: Focus,
    pub db: Arc<Mutex<Connection>>,
}
pub struct FocusStartTool {
    pub focus: Focus,
}
pub struct FocusPauseTool {
    pub focus: Focus,
}
pub struct FocusResumeTool {
    pub focus: Focus,
}
pub struct FocusFinishTool {
    pub focus: Focus,
}
pub struct FocusCancelTool {
    pub focus: Focus,
}

fn failure(error: FocusError) -> ToolOutcome {
    ToolOutcome::err(
        error.code(),
        error.message(),
        tr("Foco não atualizado", "Focus not updated"),
    )
}

fn text<'a>(input: &'a Value, field: &str) -> Option<&'a str> {
    input.get(field).and_then(Value::as_str)
}

fn minutes_text(secs: i64) -> String {
    let minutes = (secs + 59) / 60;
    match minutes {
        0 => tr("menos de 1 min", "less than 1 min").to_string(),
        1 => "1 min".to_string(),
        minutes if minutes < 60 => format!("{minutes} min"),
        minutes => format!("{}h{:02}", minutes / 60, minutes % 60),
    }
}

/// One sentence in PT-BR about where the session is, for the tool summary
/// and for answers that skip the model.
pub fn describe(session: &FocusSession, now: DateTime<Utc>) -> String {
    let progress = trf!(
        "bloco {} de {}",
        "block {} of {}",
        session.cycle,
        session.cycles_total
    );
    let remaining = session
        .remaining_in_phase(now)
        .map(minutes_text)
        .unwrap_or_default();
    let limit = session
        .deadline_at
        .map(|deadline| {
            trf!(
                " Limite às {}.",
                " Limit at {}.",
                deadline.with_timezone(&Local).format("%H:%M")
            )
        })
        .unwrap_or_default();
    match session.state {
        FocusState::Focusing => trf!(
            "Foco em \"{}\": {progress}, faltam {remaining}.{limit}",
            "Focus on \"{}\": {progress}, {remaining} left.{limit}",
            session.goal
        ),
        FocusState::ShortBreak => trf!(
            "Pausa curta, faltam {remaining}. Depois, {}.",
            "Short break, {remaining} left. Then, {}.",
            progress_next(session)
        ),
        FocusState::LongBreak => trf!(
            "Pausa longa, faltam {remaining}. Depois a sessão fecha.",
            "Long break, {remaining} left. Then the session closes."
        ),
        FocusState::Paused => trf!(
            "Foco pausado em \"{}\" ({progress}), restam {remaining} na fase.",
            "Focus paused on \"{}\" ({progress}), {remaining} left in the phase.",
            session.goal
        ),
        FocusState::Ended => trf!(
            "Sessão \"{}\" encerrada{}.",
            "Session \"{}\" finished{}.",
            session.goal,
            if session.outcome.is_some() {
                ""
            } else {
                tr(
                    "; falta registrar o resultado",
                    "; the result still has to be recorded",
                )
            }
        ),
        FocusState::Expired => trf!(
            "Sessão \"{}\" parou no horário-limite{}.",
            "Session \"{}\" stopped at the time limit{}.",
            session.goal,
            if session.outcome.is_some() {
                ""
            } else {
                tr(
                    "; falta registrar o resultado",
                    "; the result still has to be recorded",
                )
            }
        ),
        FocusState::Cancelled => trf!(
            "Sessão \"{}\" cancelada.",
            "Session \"{}\" cancelled.",
            session.goal
        ),
    }
}

fn progress_next(session: &FocusSession) -> String {
    trf!(
        "bloco {} de {}",
        "block {} of {}",
        session.cycle + 1,
        session.cycles_total
    )
}

fn session_outcome(session: &FocusSession, changed: bool, now: DateTime<Utc>) -> ToolOutcome {
    let summary = describe(session, now);
    ToolOutcome::ok(
        json!({ "changed": changed, "session": session.to_json(now), "summary": summary }),
        summary,
    )
}

#[async_trait]
impl LumardTool for FocusStatusTool {
    fn name(&self) -> &'static str {
        "focus.status"
    }
    fn description(&self) -> &'static str {
        tr("Estado da sessão de foco atual (ou da última): objetivo, fase, quanto falta, limite e próximo passo registrado. Use para \"quanto falta?\" e \"qual é o objetivo atual?\". O tempo vem do relógio do Lumard, nunca estime.", "State of the current focus session (or the last one): goal, phase, how much is left, limit and recorded next step. Use it for \"how long is left?\" and \"what is the current goal?\". The time comes from Lumard's clock, never estimate it.")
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
        let now = Utc::now();
        match self.focus.current(now) {
            Ok(Some(session)) => session_outcome(&session, false, now),
            Ok(None) => ToolOutcome::ok(
                json!({ "session": null, "nextStep": self.focus.latest_next_step(None) }),
                tr(
                    "Nenhuma sessão de foco registrada.",
                    "No focus session recorded.",
                ),
            ),
            Err(error) => failure(error),
        }
    }
}

fn priority_rank(priority: &str) -> i32 {
    match priority {
        "high" => 0,
        "normal" => 1,
        _ => 2,
    }
}

type TaskRow = (String, String, Option<String>, String, Option<String>);

fn local_tasks(conn: &Connection, project_id: Option<&str>) -> Vec<Value> {
    let Ok(mut statement) = conn.prepare(
        "SELECT id, title, details, priority, project_id FROM tasks WHERE source = 'lumard' AND status = 'open' AND (?1 IS NULL OR project_id = ?1)",
    ) else {
        return Vec::new();
    };
    let mut rows: Vec<TaskRow> = statement
        .query_map(params![project_id], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default();
    rows.sort_by_key(|row| priority_rank(&row.3));
    rows.into_iter()
        .take(PLAN_TASK_LIMIT as usize)
        .map(|(id, title, details, priority, project_id)| {
            json!({
                "id": id,
                "title": title,
                "priority": priority,
                "projectId": project_id,
                "hasDetails": details.is_some_and(|details| !details.trim().is_empty()),
            })
        })
        .collect()
}

#[async_trait]
impl LumardTool for FocusPlanTool {
    fn name(&self) -> &'static str {
        "focus.plan"
    }
    fn description(&self) -> &'static str {
        tr("Reúne o que o Lumard sabe para propor um bloco de foco: tarefas pessoais abertas (por prioridade), próximo passo da última sessão, quantos ciclos cabem antes do limite. Só lê; não cria sessão nem tarefa. Proponha o bloco ao usuário e só chame focus.start depois de ele aceitar.", "Gathers what Lumard knows to propose a focus block: open personal tasks (by priority), next step of the last session, how many cycles fit before the limit. Read only; it does not create a session or a task. Propose the block to the user and only call focus.start after they accept.")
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
        json!({
            "type": "object",
            "properties": {
                "projectId": { "type": "string" },
                "deadline": { "type": "string", "description": tr("HH:MM de hoje (fuso local) ou ISO 8601 com fuso", "today's HH:MM (local time zone) or ISO 8601 with a time zone") },
                "preset": { "type": "string", "enum": ["deep", "admin", "study"] }
            },
            "additionalProperties": false
        })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let now = Utc::now();
        let preset = match text(&input, "preset") {
            None => Preset::Deep,
            Some(value) => match Preset::parse(value) {
                Some(preset) if preset != Preset::Custom => preset,
                _ => {
                    return failure(FocusError::Invalid(
                        tr(
                            "preset deve ser deep, admin ou study",
                            "preset must be deep, admin or study",
                        )
                        .into(),
                    ))
                }
            },
        };
        let deadline = match text(&input, "deadline").map(|value| parse_deadline(value, now)) {
            None => None,
            Some(Ok(deadline)) => Some(deadline),
            Some(Err(error)) => return failure(error),
        };
        let project_id = text(&input, "projectId")
            .map(str::trim)
            .filter(|id| !id.is_empty());
        let (focus, short, long, cycles) = preset.defaults();
        let fit = cycles_that_fit(now, deadline, focus, short, cycles);
        let Ok(conn) = self.db.lock() else {
            return failure(FocusError::Database);
        };
        let tasks = local_tasks(&conn, project_id);
        drop(conn);
        let previous = self.focus.latest_next_step(project_id);
        let minutes_left = deadline.map(|deadline| (deadline - now).num_minutes().max(0));
        let summary = match fit {
            0 => tr(
                "Não cabe um bloco antes do limite.",
                "No block fits before the limit.",
            )
            .to_string(),
            fit => trf!(
                "Cabem {fit} de {cycles} ciclos de {focus} min{}.",
                "{fit} of {cycles} cycles of {focus} min fit{}.",
                minutes_left.map_or(String::new(), |minutes| trf!(
                    " em {minutes} min",
                    " in {minutes} min"
                )),
            ),
        };
        ToolOutcome::ok(
            json!({
                "preset": preset.as_str(),
                "focusMinutes": focus,
                "shortBreakMinutes": short,
                "longBreakMinutes": long,
                "requestedCycles": cycles,
                "cyclesThatFit": fit,
                "minutesUntilDeadline": minutes_left,
                "deadlineLocal": deadline.map(|deadline| deadline.with_timezone(&Local).format("%H:%M").to_string()),
                "previousNextStep": previous,
                "localTasks": tasks,
                "note": tr("Nada foi criado. Proponha e espere o aceite antes de focus.start.", "Nothing was created. Propose it and wait for them to accept before focus.start."),
            }),
            summary,
        )
    }
}

#[async_trait]
impl LumardTool for FocusStartTool {
    fn name(&self) -> &'static str {
        "focus.start"
    }
    fn description(&self) -> &'static str {
        tr("Inicia uma sessão de foco com cronômetro do Lumard; exige confirmação do usuário. Presets: deep (50/10, 3 ciclos, pausa longa 30), admin (25/5, 4 ciclos, longa 20), study (40/10, 2 ciclos, longa 20). Se os ciclos não couberem antes do deadline, falha dizendo quantos cabem. Nunca inclua trabalho depois do limite.", "Starts a focus session with Lumard's timer; requires the user's confirmation. Presets: deep (50/10, 3 cycles, long break 30), admin (25/5, 4 cycles, long 20), study (40/10, 2 cycles, long 20). If the cycles do not fit before the deadline, it fails saying how many fit. Never include work after the limit.")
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
                "goal": { "type": "string", "minLength": 1, "maxLength": 240 },
                "projectId": { "type": "string" },
                "preset": { "type": "string", "enum": ["deep", "admin", "study", "custom"] },
                "cycles": { "type": "integer", "minimum": 1, "maximum": 8 },
                "focusMinutes": { "type": "integer", "minimum": 1, "maximum": 240 },
                "shortBreakMinutes": { "type": "integer", "minimum": 1, "maximum": 240 },
                "longBreakMinutes": { "type": "integer", "minimum": 1, "maximum": 240 },
                "deadline": { "type": "string", "description": tr("HH:MM de hoje (fuso local) ou ISO 8601 com fuso", "today's HH:MM (local time zone) or ISO 8601 with a time zone") }
            },
            "required": ["goal"],
            "additionalProperties": false
        })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let now = Utc::now();
        let preset = match text(&input, "preset") {
            None => Preset::Deep,
            Some(value) => match Preset::parse(value) {
                Some(preset) => preset,
                None => {
                    return failure(FocusError::Invalid(
                        tr(
                            "preset deve ser deep, admin, study ou custom",
                            "preset must be deep, admin, study or custom",
                        )
                        .into(),
                    ))
                }
            },
        };
        let deadline = match text(&input, "deadline").map(|value| parse_deadline(value, now)) {
            None => None,
            Some(Ok(deadline)) => Some(deadline),
            Some(Err(error)) => return failure(error),
        };
        let number = |field: &str| input.get(field).and_then(Value::as_i64);
        let start = StartInput {
            goal: text(&input, "goal").unwrap_or("").to_string(),
            project_id: text(&input, "projectId")
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_string),
            preset,
            focus_minutes: number("focusMinutes"),
            short_break_minutes: number("shortBreakMinutes"),
            long_break_minutes: number("longBreakMinutes"),
            cycles: number("cycles"),
            deadline,
        };
        match self.focus.start(start, now) {
            Ok(started) => {
                let summary = describe(&started.session, now);
                ToolOutcome::ok(
                    json!({
                        "changed": true,
                        "session": started.session.to_json(now),
                        "previousNextStep": started.previous_next_step,
                        "summary": summary,
                    }),
                    summary,
                )
            }
            Err(error) => failure(error),
        }
    }
}

#[async_trait]
impl LumardTool for FocusPauseTool {
    fn name(&self) -> &'static str {
        "focus.pause"
    }
    fn description(&self) -> &'static str {
        tr("Pausa a sessão de foco ativa, congelando o tempo restante da fase. Repetir não faz nada.", "Pauses the active focus session, freezing the time left in the phase. Repeating it does nothing.")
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
        json!({ "type": "object", "properties": {}, "additionalProperties": false })
    }
    async fn execute(&self, _ctx: &ToolContext, _input: Value) -> ToolOutcome {
        let now = Utc::now();
        match self.focus.pause(None, now) {
            Ok((session, changed)) => session_outcome(&session, changed, now),
            Err(error) => failure(error),
        }
    }
}

#[async_trait]
impl LumardTool for FocusResumeTool {
    fn name(&self) -> &'static str {
        "focus.resume"
    }
    fn description(&self) -> &'static str {
        tr(
            "Retoma a sessão de foco pausada de onde parou. Repetir não faz nada.",
            "Resumes the paused focus session from where it stopped. Repeating it does nothing.",
        )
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
        json!({ "type": "object", "properties": {}, "additionalProperties": false })
    }
    async fn execute(&self, _ctx: &ToolContext, _input: Value) -> ToolOutcome {
        let now = Utc::now();
        match self.focus.resume(None, now) {
            Ok((session, changed)) => session_outcome(&session, changed, now),
            Err(error) => failure(error),
        }
    }
}

#[async_trait]
impl LumardTool for FocusFinishTool {
    fn name(&self) -> &'static str {
        "focus.finish"
    }
    fn description(&self) -> &'static str {
        tr("Encerra a sessão de foco ativa, ou registra o resultado de uma que já terminou: outcome (completed, partial, blocked, abandoned), observação curta e próximo passo, que fica disponível na próxima sessão. Só grave o que o usuário disse.", "Finishes the active focus session, or records the result of one that already ended: outcome (completed, partial, blocked, abandoned), a short note and the next step, which is available in the next session. Only record what the user said.")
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
                "outcome": { "type": "string", "enum": ["completed", "partial", "blocked", "abandoned"] },
                "note": { "type": "string", "maxLength": 1000 },
                "nextStep": { "type": "string", "maxLength": 1000 }
            },
            "additionalProperties": false
        })
    }
    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let now = Utc::now();
        let record = match Record::new(
            text(&input, "outcome"),
            text(&input, "note"),
            text(&input, "nextStep"),
        ) {
            Ok(record) => record,
            Err(error) => return failure(error),
        };
        match self.focus.finish(None, record, now) {
            Ok((session, changed)) => session_outcome(&session, changed, now),
            Err(error) => failure(error),
        }
    }
}

#[async_trait]
impl LumardTool for FocusCancelTool {
    fn name(&self) -> &'static str {
        "focus.cancel"
    }
    fn description(&self) -> &'static str {
        tr("Cancela a sessão de foco ativa sem registrar resultado (use focus.finish para encerrar com resultado). Repetir não faz nada.", "Cancels the active focus session without recording a result (use focus.finish to finish with a result). Repeating it does nothing.")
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
        json!({ "type": "object", "properties": {}, "additionalProperties": false })
    }
    async fn execute(&self, _ctx: &ToolContext, _input: Value) -> ToolOutcome {
        let now = Utc::now();
        match self.focus.cancel(None, now) {
            Ok((session, changed)) => session_outcome(&session, changed, now),
            Err(error) => failure(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use crate::events::bus::EventBus;

    fn tools() -> (
        FocusStartTool,
        FocusStatusTool,
        FocusPauseTool,
        FocusResumeTool,
        FocusFinishTool,
        FocusPlanTool,
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let conn = db::open(&dir.path().join("lumard.db")).expect("open db");
        std::mem::forget(dir);
        let db = Arc::new(Mutex::new(conn));
        let focus = Focus::new(db.clone(), EventBus::new());
        (
            FocusStartTool {
                focus: focus.clone(),
            },
            FocusStatusTool {
                focus: focus.clone(),
            },
            FocusPauseTool {
                focus: focus.clone(),
            },
            FocusResumeTool {
                focus: focus.clone(),
            },
            FocusFinishTool {
                focus: focus.clone(),
            },
            FocusPlanTool { focus, db },
        )
    }

    fn ctx() -> ToolContext {
        ToolContext {
            correlation_id: "test".to_string(),
            local_control: false,
            tainted: false,
        }
    }

    fn data(outcome: ToolOutcome) -> Value {
        let ToolOutcome::Ok { data, .. } = outcome else {
            panic!("expected an ok outcome");
        };
        data
    }

    fn code(outcome: ToolOutcome) -> &'static str {
        let ToolOutcome::Err { code, .. } = outcome else {
            panic!("expected an error outcome");
        };
        code
    }

    #[test]
    fn mutating_tools_are_write_and_reads_are_read() {
        let (start, status, pause, resume, finish, plan) = tools();
        assert_eq!(start.risk(), RiskLevel::Write);
        assert_eq!(pause.risk(), RiskLevel::Write);
        assert_eq!(resume.risk(), RiskLevel::Write);
        assert_eq!(finish.risk(), RiskLevel::Write);
        assert_eq!(status.risk(), RiskLevel::Read);
        assert_eq!(plan.risk(), RiskLevel::Read);
    }

    #[tokio::test]
    async fn runs_a_session_through_the_tools() {
        let (start, status, pause, resume, finish, _) = tools();
        let started = data(
            start
                .execute(
                    &ctx(),
                    json!({ "goal": "Implementar X", "preset": "admin" }),
                )
                .await,
        );
        assert_eq!(started["session"]["state"], "focusing");
        assert_eq!(started["session"]["cyclesTotal"], 4);

        let paused = data(pause.execute(&ctx(), json!({})).await);
        assert_eq!(paused["changed"], true);
        assert_eq!(paused["session"]["state"], "paused");
        assert_eq!(
            data(pause.execute(&ctx(), json!({})).await)["changed"],
            false
        );

        let current = data(status.execute(&ctx(), json!({})).await);
        assert_eq!(current["session"]["goal"], "Implementar X");

        assert_eq!(
            data(resume.execute(&ctx(), json!({})).await)["changed"],
            true
        );
        let finished = data(
            finish
                .execute(
                    &ctx(),
                    json!({ "outcome": "partial", "nextStep": "testar" }),
                )
                .await,
        );
        assert_eq!(finished["session"]["outcome"], "partial");
        assert_eq!(finished["session"]["nextStep"], "testar");
    }

    #[tokio::test]
    async fn reports_cycles_that_do_not_fit_before_the_limit() {
        let (start, ..) = tools();
        let soon = (Utc::now() + chrono::Duration::minutes(130)).to_rfc3339();
        let outcome = start
            .execute(
                &ctx(),
                json!({ "goal": "x", "preset": "deep", "deadline": soon }),
            )
            .await;
        let ToolOutcome::Err { code, message, .. } = outcome else {
            panic!("three cycles cannot fit in 130 minutes");
        };
        assert_eq!(code, "FOCUS_CYCLES_DONT_FIT");
        assert!(message.contains("cabem 2"));
    }

    #[tokio::test]
    async fn refuses_a_second_active_session_and_a_bad_preset() {
        let (start, ..) = tools();
        start.execute(&ctx(), json!({ "goal": "a" })).await;
        assert_eq!(
            code(start.execute(&ctx(), json!({ "goal": "b" })).await),
            "FOCUS_ACTIVE_EXISTS"
        );
        assert_eq!(
            code(
                start
                    .execute(&ctx(), json!({ "goal": "b", "preset": "x" }))
                    .await
            ),
            "INVALID_INPUT"
        );
    }

    #[tokio::test]
    async fn plan_lists_local_tasks_by_priority_and_creates_nothing() {
        let (_, status, _, _, _, plan) = tools();
        {
            let conn = plan.db.lock().unwrap();
            for (id, title, priority) in [
                ("a", "baixa", "low"),
                ("b", "alta", "high"),
                ("c", "normal", "normal"),
            ] {
                conn.execute(
                    "INSERT INTO tasks (id, title, status, priority, created_at, updated_at) VALUES (?1, ?2, 'open', ?3, 'x', 'x')",
                    params![id, title, priority],
                )
                .unwrap();
            }
        }
        let planned = data(plan.execute(&ctx(), json!({ "preset": "study" })).await);
        let titles: Vec<_> = planned["localTasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|task| task["title"].as_str().unwrap())
            .collect();
        assert_eq!(titles, vec!["alta", "normal", "baixa"]);
        assert_eq!(planned["requestedCycles"], 2);
        assert!(data(status.execute(&ctx(), json!({})).await)["session"].is_null());
    }

    #[test]
    fn describes_remaining_time_in_minutes() {
        assert_eq!(minutes_text(0), "menos de 1 min");
        assert_eq!(minutes_text(61), "2 min");
        assert_eq!(minutes_text(3600), "1h00");
        assert_eq!(minutes_text(5400), "1h30");
    }
}
