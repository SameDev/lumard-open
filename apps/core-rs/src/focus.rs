use lumard_language::{tr, trf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Duration as ChronoDuration, Local, NaiveTime, TimeZone, Utc};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::Notify;

use crate::events::bus::{EventBus, LumardEvent};
use crate::server::routes_tools::execute_audited_tool;
use crate::server::{record_event, SharedState};
use crate::util::{new_id, now};

const MAX_GOAL_CHARS: usize = 240;
const MAX_TEXT_CHARS: usize = 1_000;
const MAX_MINUTES: i64 = 240;
const MAX_CYCLES: i64 = 8;
const DEADLINE_WARNING: ChronoDuration = ChronoDuration::minutes(10);
const STALE_NOTICE: ChronoDuration = ChronoDuration::minutes(10);
const SAFETY_TICK: Duration = Duration::from_secs(30);
const IDLE_TICK: Duration = Duration::from_secs(600);
const PREFERENCES_KEY: &str = "focus.preferences";

static WAKE: Notify = Notify::const_new();

/// Tells the scheduler that persisted state changed, so it recomputes its
/// next wake-up instead of sleeping through a new deadline.
pub fn wake() {
    WAKE.notify_one();
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusState {
    Focusing,
    ShortBreak,
    LongBreak,
    Paused,
    Ended,
    Cancelled,
    Expired,
}

impl FocusState {
    pub fn as_str(self) -> &'static str {
        match self {
            FocusState::Focusing => "focusing",
            FocusState::ShortBreak => "short_break",
            FocusState::LongBreak => "long_break",
            FocusState::Paused => "paused",
            FocusState::Ended => "ended",
            FocusState::Cancelled => "cancelled",
            FocusState::Expired => "expired",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "focusing" => FocusState::Focusing,
            "short_break" => FocusState::ShortBreak,
            "long_break" => FocusState::LongBreak,
            "paused" => FocusState::Paused,
            "ended" => FocusState::Ended,
            "cancelled" => FocusState::Cancelled,
            "expired" => FocusState::Expired,
            _ => return None,
        })
    }

    pub fn is_active(self) -> bool {
        matches!(
            self,
            FocusState::Focusing
                | FocusState::ShortBreak
                | FocusState::LongBreak
                | FocusState::Paused
        )
    }

    fn is_running(self) -> bool {
        self.is_active() && self != FocusState::Paused
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusOutcome {
    Completed,
    Partial,
    Blocked,
    Abandoned,
}

impl FocusOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            FocusOutcome::Completed => "completed",
            FocusOutcome::Partial => "partial",
            FocusOutcome::Blocked => "blocked",
            FocusOutcome::Abandoned => "abandoned",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "completed" => FocusOutcome::Completed,
            "partial" => FocusOutcome::Partial,
            "blocked" => FocusOutcome::Blocked,
            "abandoned" => FocusOutcome::Abandoned,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    Deep,
    Admin,
    Study,
    Custom,
}

impl Preset {
    pub fn as_str(self) -> &'static str {
        match self {
            Preset::Deep => "deep",
            Preset::Admin => "admin",
            Preset::Study => "study",
            Preset::Custom => "custom",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "deep" => Preset::Deep,
            "admin" => Preset::Admin,
            "study" => Preset::Study,
            "custom" => Preset::Custom,
            _ => return None,
        })
    }

    /// (focus, short break, long break, cycles), in minutes.
    pub fn defaults(self) -> (i64, i64, i64, i64) {
        match self {
            Preset::Deep | Preset::Custom => (50, 10, 30, 3),
            Preset::Admin => (25, 5, 20, 4),
            Preset::Study => (40, 10, 20, 2),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeKind {
    Started,
    FocusEnded,
    LongBreakStarted,
    BreakEnded,
    Completed,
    NoRoomForNextCycle,
    DeadlineWarning,
    Expired,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub kind: NoticeKind,
    pub at: DateTime<Utc>,
    pub cycle: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusSession {
    pub id: String,
    pub goal: String,
    pub project_id: Option<String>,
    pub preset: Preset,
    pub focus_minutes: i64,
    pub short_break_minutes: i64,
    pub long_break_minutes: i64,
    pub cycles_total: i64,
    pub cycle: i64,
    pub state: FocusState,
    pub resume_state: Option<FocusState>,
    pub phase_ends_at: Option<DateTime<Utc>>,
    pub remaining_secs: Option<i64>,
    pub deadline_at: Option<DateTime<Utc>>,
    pub deadline_warned_at: Option<DateTime<Utc>>,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub outcome: Option<FocusOutcome>,
    pub note: Option<String>,
    pub next_step: Option<String>,
    #[serde(skip)]
    pub outbox: Vec<Notice>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FocusError {
    Invalid(String),
    ActiveExists,
    NoRoom,
    CyclesDontFit { requested: i64, fit: i64 },
    InvalidTransition(&'static str),
    NotFound,
    Database,
}

impl FocusError {
    pub fn code(&self) -> &'static str {
        match self {
            FocusError::Invalid(_) => "INVALID_INPUT",
            FocusError::ActiveExists => "FOCUS_ACTIVE_EXISTS",
            FocusError::NoRoom => "FOCUS_NO_ROOM",
            FocusError::CyclesDontFit { .. } => "FOCUS_CYCLES_DONT_FIT",
            FocusError::InvalidTransition(_) => "FOCUS_INVALID_TRANSITION",
            FocusError::NotFound => "FOCUS_NOT_FOUND",
            FocusError::Database => "DATABASE_UNAVAILABLE",
        }
    }

    pub fn message(&self) -> String {
        match self {
            FocusError::Invalid(message) => message.clone(),
            FocusError::ActiveExists => {
                tr("Já existe uma sessão de foco ativa; encerre ou cancele antes de iniciar outra.", "There is already an active focus session; finish or cancel it before starting another.")
                    .to_string()
            }
            FocusError::NoRoom => {
                tr("Não cabe nem um ciclo antes do horário-limite.", "Not even one cycle fits before the time limit.").to_string()
            }
            FocusError::CyclesDontFit { requested, fit } => trf!("{requested} ciclos não cabem antes do horário-limite; cabem {fit}. Confirme com {fit} para iniciar.", "{requested} cycles do not fit before the time limit; {fit} fit. Confirm with {fit} to start."
            ),
            FocusError::InvalidTransition(message) => message.to_string(),
            FocusError::NotFound => tr("Sessão de foco não encontrada.", "Focus session not found.").to_string(),
            FocusError::Database => tr("Banco de dados indisponível.", "Database unavailable.").to_string(),
        }
    }
}

impl From<rusqlite::Error> for FocusError {
    fn from(_: rusqlite::Error) -> Self {
        FocusError::Database
    }
}

#[derive(Debug, Clone)]
pub struct StartInput {
    pub goal: String,
    pub project_id: Option<String>,
    pub preset: Preset,
    pub focus_minutes: Option<i64>,
    pub short_break_minutes: Option<i64>,
    pub long_break_minutes: Option<i64>,
    pub cycles: Option<i64>,
    pub deadline: Option<DateTime<Utc>>,
}

fn clean(text: Option<&str>, field: &str, max: usize) -> Result<Option<String>, FocusError> {
    let Some(text) = text.map(str::trim).filter(|text| !text.is_empty()) else {
        return Ok(None);
    };
    if text.chars().count() > max {
        return Err(FocusError::Invalid(trf!(
            "{field} deve ter no máximo {max} caracteres",
            "{field} must have at most {max} characters"
        )));
    }
    Ok(Some(text.to_string()))
}

fn minutes_in_range(value: i64, field: &str) -> Result<i64, FocusError> {
    if (1..=MAX_MINUTES).contains(&value) {
        Ok(value)
    } else {
        Err(FocusError::Invalid(trf!(
            "{field} deve estar entre 1 e {MAX_MINUTES} minutos",
            "{field} must be between 1 and {MAX_MINUTES} minutes"
        )))
    }
}

/// How many of `requested` cycles (focus, then a short break between
/// cycles) end their last focus block on or before the deadline.
pub fn cycles_that_fit(
    now: DateTime<Utc>,
    deadline: Option<DateTime<Utc>>,
    focus_minutes: i64,
    short_break_minutes: i64,
    requested: i64,
) -> i64 {
    let Some(deadline) = deadline else {
        return requested;
    };
    let available = (deadline - now).num_seconds();
    (0..=requested)
        .rev()
        .find(|cycles| {
            let needed = if *cycles == 0 {
                0
            } else {
                (cycles * focus_minutes + (cycles - 1) * short_break_minutes) * 60
            };
            needed <= available
        })
        .unwrap_or(0)
}

/// Accepts an RFC 3339 instant, or "HH:MM" read in the machine's local
/// zone and required to still be ahead of `now` today.
pub fn parse_deadline(value: &str, now: DateTime<Utc>) -> Result<DateTime<Utc>, FocusError> {
    let value = value.trim();
    if let Ok(parsed) = DateTime::parse_from_rfc3339(value) {
        return Ok(parsed.with_timezone(&Utc));
    }
    let time = NaiveTime::parse_from_str(value, "%H:%M").map_err(|_| {
        FocusError::Invalid(
            tr(
                "deadline deve ser HH:MM ou ISO 8601 com fuso",
                "deadline must be HH:MM or ISO 8601 with a time zone",
            )
            .into(),
        )
    })?;
    let local_now = now.with_timezone(&Local);
    let local = Local
        .from_local_datetime(&local_now.date_naive().and_time(time))
        .single()
        .ok_or_else(|| {
            FocusError::Invalid(
                tr(
                    "horário-limite ambíguo neste fuso",
                    "ambiguous time limit in this time zone",
                )
                .into(),
            )
        })?;
    let deadline = local.with_timezone(&Utc);
    if deadline <= now {
        return Err(FocusError::Invalid(
            tr(
                "o horário-limite de hoje já passou",
                "today's time limit has already passed",
            )
            .to_string(),
        ));
    }
    Ok(deadline)
}

impl FocusSession {
    pub fn new(input: StartInput, now: DateTime<Utc>) -> Result<Self, FocusError> {
        let goal = clean(Some(&input.goal), "goal", MAX_GOAL_CHARS)?.ok_or_else(|| {
            FocusError::Invalid(tr("goal é obrigatório", "goal is required").into())
        })?;
        let (focus, short, long, cycles) = input.preset.defaults();
        let focus_minutes = minutes_in_range(input.focus_minutes.unwrap_or(focus), "focusMinutes")?;
        let short_break_minutes = minutes_in_range(
            input.short_break_minutes.unwrap_or(short),
            "shortBreakMinutes",
        )?;
        let long_break_minutes =
            minutes_in_range(input.long_break_minutes.unwrap_or(long), "longBreakMinutes")?;
        let requested = input.cycles.unwrap_or(cycles);
        if !(1..=MAX_CYCLES).contains(&requested) {
            return Err(FocusError::Invalid(trf!(
                "cycles deve estar entre 1 e {MAX_CYCLES}",
                "cycles must be between 1 and {MAX_CYCLES}"
            )));
        }
        if input.deadline.is_some_and(|deadline| deadline <= now) {
            return Err(FocusError::Invalid(
                tr(
                    "o horário-limite já passou",
                    "the time limit has already passed",
                )
                .to_string(),
            ));
        }
        let fit = cycles_that_fit(
            now,
            input.deadline,
            focus_minutes,
            short_break_minutes,
            requested,
        );
        if fit == 0 {
            return Err(FocusError::NoRoom);
        }
        if fit < requested {
            return Err(FocusError::CyclesDontFit { requested, fit });
        }
        Ok(FocusSession {
            id: new_id(),
            goal,
            project_id: input.project_id,
            preset: input.preset,
            focus_minutes,
            short_break_minutes,
            long_break_minutes,
            cycles_total: requested,
            cycle: 1,
            state: FocusState::Focusing,
            resume_state: None,
            phase_ends_at: Some(now + ChronoDuration::minutes(focus_minutes)),
            remaining_secs: None,
            deadline_at: input.deadline,
            deadline_warned_at: None,
            started_at: now,
            ended_at: None,
            outcome: None,
            note: None,
            next_step: None,
            outbox: vec![Notice {
                kind: NoticeKind::Started,
                at: now,
                cycle: 1,
            }],
            created_at: crate::util::now(),
            updated_at: crate::util::now(),
        })
    }

    fn push(&mut self, kind: NoticeKind, at: DateTime<Utc>) {
        self.outbox.push(Notice {
            kind,
            at,
            cycle: self.cycle,
        });
    }

    fn close(&mut self, state: FocusState, at: DateTime<Utc>) {
        self.state = state;
        self.resume_state = None;
        self.phase_ends_at = None;
        self.remaining_secs = None;
        self.ended_at = Some(at);
    }

    /// Replays every phase boundary up to `now` from the persisted
    /// timestamps, so a Core that was off (or a laptop that slept) lands in
    /// the same state a continuously running one would. Returns whether
    /// anything changed.
    pub fn advance(&mut self, now: DateTime<Utc>) -> bool {
        let mut changed = false;
        while self.state.is_active() {
            let phase_end = if self.state.is_running() {
                self.phase_ends_at
            } else {
                None
            };
            if let Some(deadline) = self.deadline_at {
                let overruns = phase_end.is_none_or(|end| deadline < end);
                if overruns && now >= deadline {
                    self.close(FocusState::Expired, deadline);
                    self.push(NoticeKind::Expired, deadline);
                    changed = true;
                    break;
                }
            }
            let Some(end) = phase_end.filter(|end| *end <= now) else {
                break;
            };
            changed = true;
            match self.state {
                FocusState::Focusing if self.cycle < self.cycles_total => {
                    self.state = FocusState::ShortBreak;
                    self.phase_ends_at =
                        Some(end + ChronoDuration::minutes(self.short_break_minutes));
                    self.push(NoticeKind::FocusEnded, end);
                }
                FocusState::Focusing => {
                    self.state = FocusState::LongBreak;
                    self.phase_ends_at =
                        Some(end + ChronoDuration::minutes(self.long_break_minutes));
                    self.push(NoticeKind::LongBreakStarted, end);
                }
                FocusState::ShortBreak => {
                    let next_end = end + ChronoDuration::minutes(self.focus_minutes);
                    if self.deadline_at.is_some_and(|deadline| next_end > deadline) {
                        self.close(FocusState::Ended, end);
                        self.push(NoticeKind::NoRoomForNextCycle, end);
                    } else {
                        self.cycle += 1;
                        self.state = FocusState::Focusing;
                        self.phase_ends_at = Some(next_end);
                        self.push(NoticeKind::BreakEnded, end);
                    }
                }
                FocusState::LongBreak => {
                    self.close(FocusState::Ended, end);
                    self.push(NoticeKind::Completed, end);
                }
                _ => break,
            }
        }
        if self.state.is_active() && self.deadline_warned_at.is_none() {
            if let Some(deadline) = self.deadline_at {
                let warn_at = deadline - DEADLINE_WARNING;
                if now >= warn_at && now < deadline {
                    self.deadline_warned_at = Some(now);
                    if self.started_at < warn_at {
                        self.push(NoticeKind::DeadlineWarning, now);
                    }
                    changed = true;
                }
            }
        }
        changed
    }

    pub fn pause(&mut self, now: DateTime<Utc>) -> Result<bool, FocusError> {
        self.advance(now);
        match self.state {
            FocusState::Paused => Ok(false),
            state if state.is_running() => {
                let remaining = self
                    .phase_ends_at
                    .map_or(0, |end| (end - now).num_seconds().max(0));
                self.resume_state = Some(state);
                self.remaining_secs = Some(remaining);
                self.phase_ends_at = None;
                self.state = FocusState::Paused;
                Ok(true)
            }
            _ => Err(FocusError::InvalidTransition(tr(
                "Só dá para pausar uma sessão ativa.",
                "Only an active session can be paused.",
            ))),
        }
    }

    pub fn resume(&mut self, now: DateTime<Utc>) -> Result<bool, FocusError> {
        self.advance(now);
        match self.state {
            FocusState::Paused => {
                let remaining = self.remaining_secs.unwrap_or(0);
                self.state = self.resume_state.take().unwrap_or(FocusState::Focusing);
                self.phase_ends_at = Some(now + ChronoDuration::seconds(remaining));
                self.remaining_secs = None;
                self.advance(now);
                Ok(true)
            }
            state if state.is_running() => Ok(false),
            _ => Err(FocusError::InvalidTransition(tr(
                "Só dá para retomar uma sessão pausada.",
                "Only a paused session can be resumed.",
            ))),
        }
    }

    /// Ends an active session now; on one that already ended (or expired)
    /// only fills in what the user records about it. Repeating the same call
    /// changes nothing.
    pub fn finish(&mut self, now: DateTime<Utc>, record: Record) -> Result<bool, FocusError> {
        self.advance(now);
        let mut changed = false;
        match self.state {
            state if state.is_active() => {
                self.close(FocusState::Ended, now);
                changed = true;
            }
            FocusState::Ended | FocusState::Expired => {}
            _ => {
                return Err(FocusError::InvalidTransition(tr(
                    "Uma sessão cancelada não recebe resultado.",
                    "A cancelled session does not take a result.",
                )))
            }
        }
        if let Some(outcome) = record.outcome {
            changed |= self.outcome != Some(outcome);
            self.outcome = Some(outcome);
        }
        if record.note.is_some() && record.note != self.note {
            self.note = record.note;
            changed = true;
        }
        if record.next_step.is_some() && record.next_step != self.next_step {
            self.next_step = record.next_step;
            changed = true;
        }
        Ok(changed)
    }

    pub fn cancel(&mut self, now: DateTime<Utc>) -> Result<bool, FocusError> {
        self.advance(now);
        match self.state {
            FocusState::Cancelled => Ok(false),
            state if state.is_active() => {
                self.close(FocusState::Cancelled, now);
                self.outbox.clear();
                Ok(true)
            }
            _ => Err(FocusError::InvalidTransition(tr(
                "Uma sessão que já terminou não pode ser cancelada; registre o resultado.",
                "A session that already ended cannot be cancelled; record the result.",
            ))),
        }
    }

    pub fn remaining_in_phase(&self, now: DateTime<Utc>) -> Option<i64> {
        match self.state {
            FocusState::Paused => self.remaining_secs,
            state if state.is_running() => self
                .phase_ends_at
                .map(|end| (end - now).num_seconds().max(0)),
            _ => None,
        }
    }

    pub fn next_due(&self) -> Option<DateTime<Utc>> {
        if !self.state.is_active() {
            return None;
        }
        let mut due = self.phase_ends_at;
        if let Some(deadline) = self.deadline_at {
            let mut candidates = vec![deadline];
            if self.deadline_warned_at.is_none() {
                candidates.push(deadline - DEADLINE_WARNING);
            }
            for candidate in candidates {
                due = Some(due.map_or(candidate, |current| current.min(candidate)));
            }
        }
        due
    }

    pub fn to_json(&self, now: DateTime<Utc>) -> Value {
        let mut value = serde_json::to_value(self).unwrap_or(Value::Null);
        if let Value::Object(map) = &mut value {
            map.insert(
                "remainingInPhaseSecs".into(),
                json!(self.remaining_in_phase(now)),
            );
            map.insert(
                "deadlineLocal".into(),
                json!(self
                    .deadline_at
                    .map(|deadline| deadline.with_timezone(&Local).format("%H:%M").to_string())),
            );
        }
        value
    }
}

#[derive(Debug, Clone, Default)]
pub struct Record {
    pub outcome: Option<FocusOutcome>,
    pub note: Option<String>,
    pub next_step: Option<String>,
}

impl Record {
    pub fn new(
        outcome: Option<&str>,
        note: Option<&str>,
        next_step: Option<&str>,
    ) -> Result<Self, FocusError> {
        let outcome = match outcome {
            None => None,
            Some(value) => Some(FocusOutcome::parse(value).ok_or_else(|| {
                FocusError::Invalid(
                    tr(
                        "outcome deve ser completed, partial, blocked ou abandoned",
                        "outcome must be completed, partial, blocked or abandoned",
                    )
                    .into(),
                )
            })?),
        };
        Ok(Record {
            outcome,
            note: clean(note, "note", MAX_TEXT_CHARS)?,
            next_step: clean(next_step, "nextStep", MAX_TEXT_CHARS)?,
        })
    }
}

const COLUMNS: &str = "id, goal, project_id, preset, focus_minutes, short_break_minutes, long_break_minutes, cycles_total, cycle, state, resume_state, phase_ends_at, remaining_secs, deadline_at, deadline_warned_at, started_at, ended_at, outcome, note, next_step, outbox_json, created_at, updated_at";

fn instant(row: &Row, index: usize) -> rusqlite::Result<Option<DateTime<Utc>>> {
    Ok(row
        .get::<_, Option<String>>(index)?
        .and_then(|value| DateTime::parse_from_rfc3339(&value).ok())
        .map(|parsed| parsed.with_timezone(&Utc)))
}

fn from_row(row: &Row) -> rusqlite::Result<FocusSession> {
    let corrupt = |index: usize| {
        rusqlite::Error::InvalidColumnType(
            index,
            "focus column".into(),
            rusqlite::types::Type::Text,
        )
    };
    Ok(FocusSession {
        id: row.get(0)?,
        goal: row.get(1)?,
        project_id: row.get(2)?,
        preset: Preset::parse(&row.get::<_, String>(3)?).ok_or_else(|| corrupt(3))?,
        focus_minutes: row.get(4)?,
        short_break_minutes: row.get(5)?,
        long_break_minutes: row.get(6)?,
        cycles_total: row.get(7)?,
        cycle: row.get(8)?,
        state: FocusState::parse(&row.get::<_, String>(9)?).ok_or_else(|| corrupt(9))?,
        resume_state: row
            .get::<_, Option<String>>(10)?
            .and_then(|value| FocusState::parse(&value)),
        phase_ends_at: instant(row, 11)?,
        remaining_secs: row.get(12)?,
        deadline_at: instant(row, 13)?,
        deadline_warned_at: instant(row, 14)?,
        started_at: instant(row, 15)?.ok_or_else(|| corrupt(15))?,
        ended_at: instant(row, 16)?,
        outcome: row
            .get::<_, Option<String>>(17)?
            .and_then(|value| FocusOutcome::parse(&value)),
        note: row.get(18)?,
        next_step: row.get(19)?,
        outbox: serde_json::from_str(&row.get::<_, String>(20)?).unwrap_or_default(),
        created_at: row.get(21)?,
        updated_at: row.get(22)?,
    })
}

fn stamp(value: Option<DateTime<Utc>>) -> Option<String> {
    value.map(|value| value.to_rfc3339())
}

fn insert(conn: &Connection, session: &FocusSession) -> rusqlite::Result<()> {
    conn.execute(
        &format!("INSERT INTO focus_sessions ({COLUMNS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23)"),
        params![
            session.id,
            session.goal,
            session.project_id,
            session.preset.as_str(),
            session.focus_minutes,
            session.short_break_minutes,
            session.long_break_minutes,
            session.cycles_total,
            session.cycle,
            session.state.as_str(),
            session.resume_state.map(FocusState::as_str),
            stamp(session.phase_ends_at),
            session.remaining_secs,
            stamp(session.deadline_at),
            stamp(session.deadline_warned_at),
            session.started_at.to_rfc3339(),
            stamp(session.ended_at),
            session.outcome.map(FocusOutcome::as_str),
            session.note,
            session.next_step,
            serde_json::to_string(&session.outbox).unwrap_or_else(|_| "[]".into()),
            session.created_at,
            session.updated_at,
        ],
    )?;
    Ok(())
}

fn save(conn: &Connection, session: &mut FocusSession) -> rusqlite::Result<()> {
    session.updated_at = now();
    conn.execute(
        "UPDATE focus_sessions SET cycle=?2, state=?3, resume_state=?4, phase_ends_at=?5, remaining_secs=?6, deadline_warned_at=?7, ended_at=?8, outcome=?9, note=?10, next_step=?11, outbox_json=?12, updated_at=?13 WHERE id=?1",
        params![
            session.id,
            session.cycle,
            session.state.as_str(),
            session.resume_state.map(FocusState::as_str),
            stamp(session.phase_ends_at),
            session.remaining_secs,
            stamp(session.deadline_warned_at),
            stamp(session.ended_at),
            session.outcome.map(FocusOutcome::as_str),
            session.note,
            session.next_step,
            serde_json::to_string(&session.outbox).unwrap_or_else(|_| "[]".into()),
            session.updated_at,
        ],
    )?;
    Ok(())
}

fn load_active(conn: &Connection) -> rusqlite::Result<Option<FocusSession>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM focus_sessions WHERE state IN ('focusing','short_break','long_break','paused') ORDER BY started_at DESC LIMIT 1"),
        [],
        from_row,
    )
    .optional()
}

fn load_latest(conn: &Connection) -> rusqlite::Result<Option<FocusSession>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM focus_sessions ORDER BY started_at DESC LIMIT 1"),
        [],
        from_row,
    )
    .optional()
}

fn load_by_id(conn: &Connection, id: &str) -> Result<FocusSession, FocusError> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM focus_sessions WHERE id = ?1"),
        params![id],
        from_row,
    )
    .optional()?
    .ok_or(FocusError::NotFound)
}

/// Loads the session a command targets — the given id, else the active
/// one, else the most recent — brought up to date with `now` and saved if
/// that moved it. All of it runs under the caller's single DB lock, so a
/// route, a tool and the scheduler can never apply the same boundary twice.
fn target(
    conn: &Connection,
    id: Option<&str>,
    now: DateTime<Utc>,
) -> Result<(FocusSession, bool), FocusError> {
    let mut session = match id {
        Some(id) => load_by_id(conn, id)?,
        None => match load_active(conn)? {
            Some(session) => session,
            None => load_latest(conn)?.ok_or(FocusError::NotFound)?,
        },
    };
    let advanced = session.advance(now);
    if advanced {
        save(conn, &mut session)?;
    }
    Ok((session, advanced))
}

#[derive(Clone)]
pub struct Focus {
    db: Arc<Mutex<Connection>>,
    bus: EventBus,
}

pub struct Started {
    pub session: FocusSession,
    pub previous_next_step: Option<String>,
}

impl Focus {
    pub fn new(db: Arc<Mutex<Connection>>, bus: EventBus) -> Self {
        Focus { db, bus }
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, FocusError> {
        self.db.lock().map_err(|_| FocusError::Database)
    }

    fn publish(&self, session: &FocusSession) {
        record_event(
            &self.db,
            &self.bus,
            LumardEvent::new(
                "focus.updated",
                None,
                json!({ "session": session.to_json(Utc::now()) }),
            ),
        );
        wake();
    }

    pub fn start(&self, input: StartInput, now: DateTime<Utc>) -> Result<Started, FocusError> {
        let session = FocusSession::new(input, now)?;
        let previous_next_step = {
            let conn = self.lock()?;
            if let Some(mut active) = load_active(&conn)? {
                if active.advance(now) {
                    save(&conn, &mut active)?;
                }
                if active.state.is_active() {
                    return Err(FocusError::ActiveExists);
                }
            }
            if let Some(project_id) = &session.project_id {
                let exists = conn
                    .query_row(
                        "SELECT 1 FROM projects WHERE id = ?1",
                        params![project_id],
                        |_| Ok(()),
                    )
                    .optional()?;
                if exists.is_none() {
                    return Err(FocusError::Invalid(
                        tr("Projeto não encontrado.", "Project not found.").into(),
                    ));
                }
            }
            let previous = latest_next_step(&conn, session.project_id.as_deref());
            insert(&conn, &session)?;
            previous
        };
        self.publish(&session);
        Ok(Started {
            session,
            previous_next_step,
        })
    }

    fn mutate(
        &self,
        id: Option<&str>,
        now: DateTime<Utc>,
        apply: impl FnOnce(&mut FocusSession) -> Result<bool, FocusError>,
    ) -> Result<(FocusSession, bool), FocusError> {
        let (session, changed) = {
            let conn = self.lock()?;
            let (mut session, advanced) = target(&conn, id, now)?;
            let applied = apply(&mut session)?;
            if applied {
                save(&conn, &mut session)?;
            }
            (session, applied || advanced)
        };
        if changed {
            self.publish(&session);
        }
        Ok((session, changed))
    }

    pub fn pause(
        &self,
        id: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<(FocusSession, bool), FocusError> {
        self.mutate(id, now, |session| session.pause(now))
    }

    pub fn resume(
        &self,
        id: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<(FocusSession, bool), FocusError> {
        self.mutate(id, now, |session| session.resume(now))
    }

    pub fn finish(
        &self,
        id: Option<&str>,
        record: Record,
        now: DateTime<Utc>,
    ) -> Result<(FocusSession, bool), FocusError> {
        self.mutate(id, now, |session| session.finish(now, record))
    }

    pub fn cancel(
        &self,
        id: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<(FocusSession, bool), FocusError> {
        self.mutate(id, now, |session| session.cancel(now))
    }

    /// The active session, else the most recent one, brought up to date.
    pub fn current(&self, now: DateTime<Utc>) -> Result<Option<FocusSession>, FocusError> {
        let conn = self.lock()?;
        match target(&conn, None, now) {
            Ok((session, _)) => Ok(Some(session)),
            Err(FocusError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn recent(&self, limit: i64) -> Result<Vec<FocusSession>, FocusError> {
        let conn = self.lock()?;
        let mut statement = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM focus_sessions ORDER BY started_at DESC LIMIT ?1"
        ))?;
        let sessions = statement
            .query_map(params![limit], from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(sessions)
    }

    pub fn latest_next_step(&self, project_id: Option<&str>) -> Option<String> {
        let conn = self.lock().ok()?;
        latest_next_step(&conn, project_id)
    }

    /// Advances the active session, then takes every pending notice out of
    /// the outbox in the same locked step; the caller delivers them, so a
    /// restart between the two loses a notice rather than repeating it.
    fn tick(&self, now: DateTime<Utc>) -> Result<Tick, FocusError> {
        let mut changed = Vec::new();
        let mut notices = Vec::new();
        let mut next_due = None;
        {
            let conn = self.lock()?;
            if let Some(mut active) = load_active(&conn)? {
                if active.advance(now) {
                    save(&conn, &mut active)?;
                    changed.push(active);
                }
            }
            let mut statement = conn.prepare(&format!(
                "SELECT {COLUMNS} FROM focus_sessions WHERE outbox_json != '[]'"
            ))?;
            let pending = statement
                .query_map([], from_row)?
                .collect::<Result<Vec<_>, _>>()?;
            for mut session in pending {
                let brief = Brief::of(&session);
                for notice in std::mem::take(&mut session.outbox) {
                    notices.push((notice, brief.clone()));
                }
                save(&conn, &mut session)?;
            }
            if let Some(active) = load_active(&conn)? {
                next_due = active.next_due();
            }
        }
        for session in &changed {
            self.publish(session);
        }
        Ok((notices, next_due))
    }
}

fn latest_next_step(conn: &Connection, project_id: Option<&str>) -> Option<String> {
    conn.query_row(
        "SELECT next_step FROM focus_sessions WHERE next_step IS NOT NULL AND (?1 IS NULL OR project_id = ?1) ORDER BY COALESCE(ended_at, started_at) DESC LIMIT 1",
        params![project_id],
        |row| row.get(0),
    )
    .optional()
    .ok()
    .flatten()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct FocusPreferences {
    pub notify_start: bool,
    pub notify_breaks: bool,
}

impl Default for FocusPreferences {
    fn default() -> Self {
        FocusPreferences {
            notify_start: false,
            notify_breaks: true,
        }
    }
}

pub fn load_preferences(conn: &Connection) -> FocusPreferences {
    conn.query_row(
        "SELECT value_json FROM settings WHERE key = ?1",
        params![PREFERENCES_KEY],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .ok()
    .flatten()
    .and_then(|value| serde_json::from_str(&value).ok())
    .unwrap_or_default()
}

pub fn save_preferences(conn: &Connection, preferences: &FocusPreferences) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO settings (key, value_json, sensitivity, updated_at) VALUES (?1, ?2, 'normal', ?3)
         ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
        params![
            PREFERENCES_KEY,
            serde_json::to_string(preferences).unwrap_or_else(|_| "{}".into()),
            now()
        ],
    )?;
    Ok(())
}

type Tick = (Vec<(Notice, Brief)>, Option<DateTime<Utc>>);

#[derive(Clone)]
pub struct Brief {
    focus_minutes: i64,
    short_break_minutes: i64,
    long_break_minutes: i64,
    cycles_total: i64,
}

impl Brief {
    fn of(session: &FocusSession) -> Self {
        Brief {
            focus_minutes: session.focus_minutes,
            short_break_minutes: session.short_break_minutes,
            long_break_minutes: session.long_break_minutes,
            cycles_total: session.cycles_total,
        }
    }
}

/// The alert text never carries the goal or project: the same line goes to
/// Telegram, and the goal can name a client.
fn notice_message(notice: &Notice, brief: &Brief) -> String {
    match notice.kind {
        NoticeKind::Started => trf!(
            "Foco iniciado: {} min.",
            "Focus started: {} min.",
            brief.focus_minutes
        ),
        NoticeKind::FocusEnded => trf!(
            "Bloco {} de {} concluído. Pausa de {} min.",
            "Block {} of {} finished. {} min break.",
            notice.cycle,
            brief.cycles_total,
            brief.short_break_minutes
        ),
        NoticeKind::LongBreakStarted => trf!(
            "Último bloco concluído. Pausa longa de {} min; depois registre o resultado.",
            "Last block finished. {} min long break; then record the result.",
            brief.long_break_minutes
        ),
        NoticeKind::BreakEnded => trf!(
            "Pausa acabou. Bloco {} de {}.",
            "Break is over. Block {} of {}.",
            notice.cycle,
            brief.cycles_total
        ),
        NoticeKind::Completed => tr(
            "Sessão concluída. Registre o resultado e o próximo passo.",
            "Session finished. Record the result and the next step.",
        )
        .into(),
        NoticeKind::NoRoomForNextCycle => tr(
            "Não cabe outro bloco antes do limite; sessão encerrada. Registre o resultado.",
            "No other block fits before the limit; session ended. Record the result.",
        )
        .into(),
        NoticeKind::DeadlineWarning => tr(
            "Faltam 10 minutos para o horário-limite.",
            "10 minutes left until the time limit.",
        )
        .into(),
        NoticeKind::Expired => tr(
            "Horário-limite atingido; sessão encerrada. Registre o resultado e o próximo passo.",
            "Time limit reached; session ended. Record the result and the next step.",
        )
        .into(),
    }
}

fn wants_notice(kind: NoticeKind, preferences: &FocusPreferences) -> bool {
    match kind {
        NoticeKind::Started => preferences.notify_start,
        NoticeKind::FocusEnded | NoticeKind::LongBreakStarted | NoticeKind::BreakEnded => {
            preferences.notify_breaks
        }
        NoticeKind::Completed
        | NoticeKind::NoRoomForNextCycle
        | NoticeKind::DeadlineWarning
        | NoticeKind::Expired => true,
    }
}

pub async fn deliver(
    state: &SharedState,
    focus: &Focus,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let (notices, next_due) = focus.tick(now).ok()?;
    if notices.is_empty() {
        return next_due;
    }
    let preferences = {
        let conn = state.db.lock().ok()?;
        load_preferences(&conn)
    };
    for (notice, brief) in notices {
        if now - notice.at > STALE_NOTICE || !wants_notice(notice.kind, &preferences) {
            continue;
        }
        execute_audited_tool(
            state,
            "notify.alert_user",
            json!({ "title": tr("Foco", "Focus"), "message": notice_message(&notice, &brief), "delivery": "essential" }),
            None,
            None,
            false,
        )
        .await;
    }
    next_due
}

/// Sleeps until the next phase boundary or deadline instead of polling the
/// session each second; `SAFETY_TICK` bounds the sleep because tokio's
/// timer is monotonic and stops while the machine is suspended.
pub fn start(state: SharedState) {
    tokio::spawn(async move {
        let focus = Focus::new(state.db.clone(), state.bus.clone());
        loop {
            let now = Utc::now();
            let next_due = deliver(&state, &focus, now).await;
            let sleep = match next_due {
                Some(due) => (due - Utc::now())
                    .to_std()
                    .unwrap_or(Duration::ZERO)
                    .min(SAFETY_TICK),
                None => IDLE_TICK,
            };
            tokio::select! {
                _ = tokio::time::sleep(sleep) => {}
                _ = WAKE.notified() => {}
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn t(minutes: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 10, 15, 22, 0, 0).unwrap() + ChronoDuration::minutes(minutes)
    }

    fn input(preset: Preset, deadline: Option<DateTime<Utc>>) -> StartInput {
        StartInput {
            goal: "Implementar X".into(),
            project_id: None,
            preset,
            focus_minutes: None,
            short_break_minutes: None,
            long_break_minutes: None,
            cycles: None,
            deadline,
        }
    }

    fn deep(deadline: Option<DateTime<Utc>>) -> FocusSession {
        FocusSession::new(input(Preset::Deep, deadline), t(0)).expect("session")
    }

    fn kinds(session: &FocusSession) -> Vec<NoticeKind> {
        session.outbox.iter().map(|notice| notice.kind).collect()
    }

    #[test]
    fn presets_carry_the_agreed_durations() {
        assert_eq!(Preset::Deep.defaults(), (50, 10, 30, 3));
        assert_eq!(Preset::Admin.defaults(), (25, 5, 20, 4));
        assert_eq!(Preset::Study.defaults(), (40, 10, 20, 2));
    }

    #[test]
    fn walks_focus_short_break_focus_and_long_break() {
        let mut session = deep(None);
        assert_eq!(session.state, FocusState::Focusing);
        assert_eq!(session.phase_ends_at, Some(t(50)));

        session.advance(t(50));
        assert_eq!((session.state, session.cycle), (FocusState::ShortBreak, 1));
        assert_eq!(session.phase_ends_at, Some(t(60)));

        session.advance(t(60));
        assert_eq!((session.state, session.cycle), (FocusState::Focusing, 2));

        session.advance(t(110));
        session.advance(t(120));
        assert_eq!((session.state, session.cycle), (FocusState::Focusing, 3));

        session.advance(t(170));
        assert_eq!(session.state, FocusState::LongBreak);
        assert_eq!(session.phase_ends_at, Some(t(200)));

        session.advance(t(200));
        assert_eq!(session.state, FocusState::Ended);
        assert_eq!(session.ended_at, Some(t(200)));
        assert_eq!(session.outcome, None);
        assert_eq!(
            kinds(&session),
            vec![
                NoticeKind::Started,
                NoticeKind::FocusEnded,
                NoticeKind::BreakEnded,
                NoticeKind::FocusEnded,
                NoticeKind::BreakEnded,
                NoticeKind::LongBreakStarted,
                NoticeKind::Completed,
            ]
        );
    }

    #[test]
    fn a_long_gap_lands_where_continuous_running_would() {
        let mut stepwise = deep(None);
        for minute in (1..=125).step_by(1) {
            stepwise.advance(t(minute));
        }
        let mut jumped = deep(None);
        jumped.advance(t(125));
        assert_eq!(stepwise.state, jumped.state);
        assert_eq!(stepwise.cycle, jumped.cycle);
        assert_eq!(stepwise.phase_ends_at, jumped.phase_ends_at);
        assert_eq!(kinds(&stepwise), kinds(&jumped));
    }

    #[test]
    fn advancing_twice_applies_each_boundary_once() {
        let mut session = deep(None);
        assert!(session.advance(t(55)));
        let outbox = session.outbox.len();
        assert!(!session.advance(t(55)));
        assert_eq!(session.outbox.len(), outbox);
        assert_eq!(session.cycle, 1);
    }

    #[test]
    fn counts_the_cycles_that_fit_before_the_limit() {
        assert_eq!(cycles_that_fit(t(0), Some(t(170)), 50, 10, 3), 3);
        assert_eq!(cycles_that_fit(t(0), Some(t(169)), 50, 10, 3), 2);
        assert_eq!(cycles_that_fit(t(0), Some(t(49)), 50, 10, 3), 0);
        assert_eq!(cycles_that_fit(t(0), None, 50, 10, 3), 3);
    }

    #[test]
    fn refuses_to_start_cycles_that_do_not_fit_and_suggests_how_many() {
        let error = FocusSession::new(input(Preset::Deep, Some(t(125))), t(0)).unwrap_err();
        assert_eq!(
            error,
            FocusError::CyclesDontFit {
                requested: 3,
                fit: 2
            }
        );
        assert!(error.message().contains("cabem 2"));
        assert_eq!(
            FocusSession::new(input(Preset::Deep, Some(t(30))), t(0)).unwrap_err(),
            FocusError::NoRoom
        );
        assert!(matches!(
            FocusSession::new(input(Preset::Deep, Some(t(-1))), t(0)),
            Err(FocusError::Invalid(_))
        ));
    }

    #[test]
    fn never_starts_a_block_that_would_cross_the_limit() {
        let mut session = FocusSession::new(
            StartInput {
                cycles: Some(2),
                ..input(Preset::Deep, Some(t(120)))
            },
            t(0),
        )
        .expect("two cycles fit in 120 minutes");
        session.deadline_at = Some(t(105));
        session.advance(t(60));
        assert_eq!(session.state, FocusState::Ended);
        assert_eq!(session.ended_at, Some(t(60)));
        assert!(kinds(&session).contains(&NoticeKind::NoRoomForNextCycle));
    }

    #[test]
    fn expires_at_the_limit_even_if_nobody_looks_until_later() {
        let mut session = deep(Some(t(175)));
        session.advance(t(500));
        assert_eq!(session.state, FocusState::Expired);
        assert_eq!(session.ended_at, Some(t(175)));
        assert_eq!(session.phase_ends_at, None);
    }

    #[test]
    fn warns_once_before_the_limit() {
        let mut session = deep(Some(t(175)));
        session.outbox.clear();
        session.advance(t(166));
        assert_eq!(session.state, FocusState::Focusing);
        assert!(kinds(&session).contains(&NoticeKind::DeadlineWarning));
        session.advance(t(168));
        assert_eq!(
            kinds(&session)
                .iter()
                .filter(|kind| **kind == NoticeKind::DeadlineWarning)
                .count(),
            1
        );
    }

    #[test]
    fn pausing_freezes_the_remaining_time_and_resuming_restarts_it() {
        let mut session = deep(None);
        assert_eq!(session.pause(t(20)), Ok(true));
        assert_eq!(session.state, FocusState::Paused);
        assert_eq!(session.remaining_secs, Some(30 * 60));
        assert_eq!(session.remaining_in_phase(t(500)), Some(30 * 60));
        session.advance(t(500));
        assert_eq!(session.state, FocusState::Paused);

        assert_eq!(session.resume(t(40)), Ok(true));
        assert_eq!(session.state, FocusState::Focusing);
        assert_eq!(session.phase_ends_at, Some(t(70)));
        assert_eq!(session.remaining_secs, None);
    }

    #[test]
    fn pause_and_resume_are_idempotent() {
        let mut session = deep(None);
        assert_eq!(session.resume(t(5)), Ok(false));
        assert_eq!(session.pause(t(10)), Ok(true));
        assert_eq!(session.pause(t(11)), Ok(false));
        assert_eq!(session.remaining_secs, Some(40 * 60));
        assert_eq!(session.resume(t(12)), Ok(true));
        assert_eq!(session.resume(t(13)), Ok(false));
        assert_eq!(session.phase_ends_at, Some(t(52)));
    }

    #[test]
    fn a_paused_session_still_expires_at_the_limit() {
        let mut session = deep(Some(t(175)));
        session.pause(t(10)).unwrap();
        session.advance(t(180));
        assert_eq!(session.state, FocusState::Expired);
    }

    #[test]
    fn finishing_records_the_result_and_repeats_harmlessly() {
        let mut session = deep(None);
        let record = Record::new(
            Some("partial"),
            Some("parou no parser"),
            Some("testar o parser"),
        )
        .unwrap();
        assert_eq!(session.finish(t(30), record.clone()), Ok(true));
        assert_eq!(session.state, FocusState::Ended);
        assert_eq!(session.outcome, Some(FocusOutcome::Partial));
        assert_eq!(session.next_step.as_deref(), Some("testar o parser"));
        assert_eq!(session.finish(t(31), record), Ok(false));
        assert_eq!(session.ended_at, Some(t(30)));

        let later = Record::new(Some("blocked"), None, None).unwrap();
        assert_eq!(session.finish(t(40), later), Ok(true));
        assert_eq!(session.outcome, Some(FocusOutcome::Blocked));
        assert_eq!(session.next_step.as_deref(), Some("testar o parser"));
    }

    #[test]
    fn cancel_is_idempotent_and_final() {
        let mut session = deep(None);
        assert_eq!(session.cancel(t(5)), Ok(true));
        assert_eq!(session.cancel(t(6)), Ok(false));
        assert_eq!(session.state, FocusState::Cancelled);
        assert!(session.outbox.is_empty());
        assert!(matches!(
            session.pause(t(7)),
            Err(FocusError::InvalidTransition(_))
        ));
        assert!(matches!(
            session.resume(t(7)),
            Err(FocusError::InvalidTransition(_))
        ));
        assert!(matches!(
            session.finish(t(7), Record::default()),
            Err(FocusError::InvalidTransition(_))
        ));
    }

    #[test]
    fn an_ended_session_cannot_be_cancelled_paused_or_resumed() {
        let mut session = deep(None);
        session.finish(t(5), Record::default()).unwrap();
        assert!(matches!(
            session.cancel(t(6)),
            Err(FocusError::InvalidTransition(_))
        ));
        assert!(matches!(
            session.pause(t(6)),
            Err(FocusError::InvalidTransition(_))
        ));
        assert!(matches!(
            session.resume(t(6)),
            Err(FocusError::InvalidTransition(_))
        ));
    }

    #[test]
    fn validates_goal_durations_cycles_and_outcome() {
        let blank = StartInput {
            goal: "  ".into(),
            ..input(Preset::Deep, None)
        };
        assert!(matches!(
            FocusSession::new(blank, t(0)),
            Err(FocusError::Invalid(_))
        ));
        let long_focus = StartInput {
            focus_minutes: Some(241),
            ..input(Preset::Custom, None)
        };
        assert!(matches!(
            FocusSession::new(long_focus, t(0)),
            Err(FocusError::Invalid(_))
        ));
        let many = StartInput {
            cycles: Some(9),
            ..input(Preset::Deep, None)
        };
        assert!(matches!(
            FocusSession::new(many, t(0)),
            Err(FocusError::Invalid(_))
        ));
        assert!(matches!(
            Record::new(Some("feito"), None, None),
            Err(FocusError::Invalid(_))
        ));
    }

    #[test]
    fn reads_the_limit_as_iso_or_local_clock_time() {
        let iso = parse_deadline("2026-10-15T21:45:00-03:00", t(0)).unwrap();
        assert_eq!(iso, Utc.with_ymd_and_hms(2026, 10, 16, 0, 45, 0).unwrap());
        assert!(matches!(
            parse_deadline("quando der", t(0)),
            Err(FocusError::Invalid(_))
        ));
        let soon = Utc::now() + ChronoDuration::hours(1);
        let clock = soon.with_timezone(&Local).format("%H:%M").to_string();
        let parsed = parse_deadline(&clock, Utc::now());
        if soon.with_timezone(&Local).date_naive() == Local::now().date_naive() {
            let parsed = parsed.unwrap();
            assert!((parsed - soon).num_seconds().abs() < 60);
        }
    }

    fn service() -> Focus {
        let dir = tempfile::tempdir().expect("tempdir");
        let conn = db::open(&dir.path().join("lumard.db")).expect("open db");
        std::mem::forget(dir);
        Focus::new(Arc::new(Mutex::new(conn)), EventBus::new())
    }

    #[test]
    fn persists_a_session_and_finds_it_again() {
        let focus = service();
        let started = focus.start(input(Preset::Admin, None), t(0)).unwrap();
        let current = focus.current(t(10)).unwrap().expect("active session");
        assert_eq!(current.id, started.session.id);
        assert_eq!(current.state, FocusState::Focusing);
        assert_eq!(current.phase_ends_at, Some(t(25)));
        assert_eq!(current.goal, "Implementar X");
    }

    #[test]
    fn allows_one_active_session_at_a_time() {
        let focus = service();
        focus.start(input(Preset::Deep, None), t(0)).unwrap();
        assert_eq!(
            focus.start(input(Preset::Deep, None), t(5)).err(),
            Some(FocusError::ActiveExists)
        );
        focus.cancel(None, t(6)).unwrap();
        assert!(focus.start(input(Preset::Deep, None), t(7)).is_ok());
    }

    #[test]
    fn rejects_an_unknown_project() {
        let focus = service();
        let unknown = StartInput {
            project_id: Some("nope".into()),
            ..input(Preset::Deep, None)
        };
        assert!(matches!(
            focus.start(unknown, t(0)),
            Err(FocusError::Invalid(_))
        ));
    }

    #[test]
    fn recovers_after_a_restart_without_repeating_cycles() {
        let focus = service();
        focus.start(input(Preset::Deep, None), t(0)).unwrap();
        // A fresh handle over the same database, as after a restart.
        let restarted = Focus::new(focus.db.clone(), EventBus::new());
        let (notices, next_due) = restarted.tick(t(65)).unwrap();
        let kinds: Vec<_> = notices.iter().map(|(notice, _)| notice.kind).collect();
        assert_eq!(
            kinds,
            vec![
                NoticeKind::Started,
                NoticeKind::FocusEnded,
                NoticeKind::BreakEnded
            ]
        );
        assert_eq!(next_due, Some(t(110)));
        let session = restarted.current(t(65)).unwrap().unwrap();
        assert_eq!((session.state, session.cycle), (FocusState::Focusing, 2));

        let (again, _) = focus.tick(t(65)).unwrap();
        assert!(again.is_empty());
        assert_eq!(focus.current(t(65)).unwrap().unwrap().cycle, 2);
    }

    #[test]
    fn user_actions_and_the_scheduler_share_one_outbox() {
        let focus = service();
        focus.start(input(Preset::Deep, None), t(0)).unwrap();
        focus.pause(None, t(55)).unwrap();
        let (notices, _) = focus.tick(t(56)).unwrap();
        assert!(notices
            .iter()
            .any(|(notice, _)| notice.kind == NoticeKind::FocusEnded));
        assert!(focus.tick(t(57)).unwrap().0.is_empty());
    }

    #[test]
    fn remembers_the_next_step_for_the_next_session() {
        let focus = service();
        focus.start(input(Preset::Deep, None), t(0)).unwrap();
        let record = Record::new(Some("partial"), None, Some("ligar o webhook")).unwrap();
        focus.finish(None, record, t(20)).unwrap();
        assert_eq!(
            focus.latest_next_step(None).as_deref(),
            Some("ligar o webhook")
        );
        let next = focus.start(input(Preset::Deep, None), t(30)).unwrap();
        assert_eq!(next.previous_next_step.as_deref(), Some("ligar o webhook"));
    }

    #[test]
    fn notices_respect_preferences_and_hide_the_goal() {
        let defaults = FocusPreferences::default();
        assert!(!wants_notice(NoticeKind::Started, &defaults));
        assert!(wants_notice(NoticeKind::FocusEnded, &defaults));
        assert!(wants_notice(
            NoticeKind::Expired,
            &FocusPreferences {
                notify_start: false,
                notify_breaks: false
            }
        ));
        assert!(!wants_notice(
            NoticeKind::BreakEnded,
            &FocusPreferences {
                notify_start: true,
                notify_breaks: false
            }
        ));

        let session = deep(None);
        let notice = Notice {
            kind: NoticeKind::FocusEnded,
            at: t(50),
            cycle: 1,
        };
        let message = notice_message(&notice, &Brief::of(&session));
        assert_eq!(message, "Bloco 1 de 3 concluído. Pausa de 10 min.");
        assert!(!message.contains("Implementar"));
    }

    #[test]
    fn preferences_round_trip_through_settings() {
        let focus = service();
        let conn = focus.db.lock().unwrap();
        assert_eq!(load_preferences(&conn), FocusPreferences::default());
        let changed = FocusPreferences {
            notify_start: true,
            notify_breaks: false,
        };
        save_preferences(&conn, &changed).unwrap();
        assert_eq!(load_preferences(&conn), changed);
    }
}
