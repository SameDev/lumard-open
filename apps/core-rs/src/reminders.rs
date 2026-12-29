use lumard_language::{tr, trf};
use std::sync::OnceLock;
use std::time::Duration;

use chrono::{
    DateTime, Datelike, Duration as ChronoDuration, Local, NaiveTime, TimeZone, Timelike, Utc,
    Weekday,
};
use regex::Regex;
use rusqlite::params;
use serde_json::{json, Value};

use crate::server::routes_tools::execute_audited_tool;
use crate::server::SharedState;
use crate::tool_sdk::ToolOutcome;
use crate::util::{new_id, now};

const TICK: Duration = Duration::from_secs(20);
const OVERDUE_AFTER: ChronoDuration = ChronoDuration::minutes(5);
const GIVE_UP_AFTER: ChronoDuration = ChronoDuration::hours(24);

#[derive(Debug, PartialEq)]
pub struct ParsedReminder {
    pub text: String,
    pub due: DateTime<Local>,
    pub when: String,
}

fn fold(text: &str) -> String {
    text.chars()
        .map(
            |character| match character.to_lowercase().next().unwrap_or(character) {
                'á' | 'à' | 'â' | 'ã' => 'a',
                'é' | 'ê' => 'e',
                'í' => 'i',
                'ó' | 'ô' | 'õ' => 'o',
                'ú' => 'u',
                'ç' => 'c',
                other => other,
            },
        )
        .collect()
}

fn regex(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("reminder pattern compiles"))
}

fn number_word(word: &str) -> Option<i64> {
    Some(match word {
        "um" | "uma" => 1,
        "dois" | "duas" => 2,
        "tres" => 3,
        "quatro" => 4,
        "cinco" => 5,
        "dez" => 10,
        "quinze" => 15,
        "vinte" => 20,
        "trinta" => 30,
        digits => digits.parse().ok()?,
    })
}

fn weekday_of(word: &str) -> Option<Weekday> {
    Some(match word {
        "segunda" => Weekday::Mon,
        "terca" => Weekday::Tue,
        "quarta" => Weekday::Wed,
        "quinta" => Weekday::Thu,
        "sexta" => Weekday::Fri,
        "sabado" => Weekday::Sat,
        "domingo" => Weekday::Sun,
        _ => return None,
    })
}

fn weekday_name(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Mon => tr("segunda-feira", "Monday"),
        Weekday::Tue => tr("terça-feira", "Tuesday"),
        Weekday::Wed => tr("quarta-feira", "Wednesday"),
        Weekday::Thu => tr("quinta-feira", "Thursday"),
        Weekday::Fri => tr("sexta-feira", "Friday"),
        Weekday::Sat => tr("sábado", "Saturday"),
        Weekday::Sun => tr("domingo", "Sunday"),
    }
}

/// "15 horas", "15 e 30", "meio-dia" — how the TTS should read a clock time.
/// In English the 12-hour form already reads well: "3 pm", "3:30 pm".
pub fn spoken_time(hour: u32, minute: u32) -> String {
    match (hour, minute) {
        (12, 0) => tr("meio-dia", "noon").to_string(),
        (0, 0) => tr("meia-noite", "midnight").to_string(),
        _ if lumard_language::is_english() => {
            let half = if hour < 12 { "am" } else { "pm" };
            let hour = if hour.is_multiple_of(12) {
                12
            } else {
                hour % 12
            };
            if minute == 0 {
                format!("{hour} {half}")
            } else {
                format!("{hour}:{minute:02} {half}")
            }
        }
        (1, 0) => "1 hora".to_string(),
        (_, 0) => format!("{hour} horas"),
        _ => format!("{hour} e {minute}"),
    }
}

/// "daqui a 20 minutos", "in 2 hours".
fn relative_label(minutes: i64) -> String {
    match minutes {
        1 => tr("daqui a 1 minuto", "in 1 minute").to_string(),
        60 => tr("daqui a 1 hora", "in 1 hour").to_string(),
        _ if minutes % 60 == 0 => trf!("daqui a {} horas", "in {} hours", minutes / 60),
        _ => trf!("daqui a {minutes} minutos", "in {minutes} minutes"),
    }
}

/// "amanhã às 9 horas", "Friday at 3 pm".
fn absolute_label(due: DateTime<Local>, now: DateTime<Local>) -> String {
    let days = (due.date_naive() - now.date_naive()).num_days();
    let day = match days {
        0 => String::new(),
        1 => tr("amanhã ", "tomorrow ").to_string(),
        2..=6 => format!("{} ", weekday_name(due.weekday())),
        _ => trf!("dia {} ", "on {} ", due.format(tr("%d/%m", "%B %-d"))),
    };
    let time = spoken_time(due.hour(), due.minute());
    let noon_or_midnight = due.hour().is_multiple_of(12) && due.minute() == 0;
    if noon_or_midnight && !lumard_language::is_english() {
        format!("{day}{time}")
    } else {
        trf!("{day}às {time}", "{day}at {time}")
    }
}

/// The date for a requested day or weekday, or the next time the clock shows
/// `time` when neither was given. `None` for a moment that already passed.
fn resolve_due(
    now: DateTime<Local>,
    time: NaiveTime,
    days_ahead: Option<i64>,
    weekday: Option<Weekday>,
) -> Option<DateTime<Local>> {
    let today = now.date_naive();
    let ahead = match (days_ahead, weekday) {
        (Some(ahead), _) => ahead,
        (None, Some(target)) => {
            (7 + target.num_days_from_monday() as i64
                - today.weekday().num_days_from_monday() as i64)
                % 7
        }
        (None, None) => 0,
    };
    let date = today + ChronoDuration::days(ahead);
    let due = Local.from_local_datetime(&date.and_time(time)).single()?;
    if due > now {
        return Some(due);
    }
    match (days_ahead, weekday) {
        (Some(_), _) => None,
        (None, Some(_)) => Some(due + ChronoDuration::days(7)),
        (None, None) => Some(due + ChronoDuration::days(1)),
    }
}

struct Taken {
    start: usize,
    end: usize,
}

/// Removes matched spans (char indices over the original text) and tidies
/// what is left into the reminder's own words, without the connecting words
/// in `leading` and `trailing`.
fn leftover(original: &[char], taken: &[Taken], leading: &[&str], trailing: &[&str]) -> String {
    let mut keep = vec![true; original.len()];
    for span in taken {
        for flag in keep.iter_mut().take(span.end).skip(span.start) {
            *flag = false;
        }
    }
    let joined: String = original
        .iter()
        .zip(keep)
        .map(|(character, kept)| if kept { *character } else { ' ' })
        .collect();
    let mut words: Vec<&str> = joined.split_whitespace().collect();
    let plain = |word: &str| {
        fold(word)
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_string()
    };
    while words
        .first()
        .is_some_and(|word| leading.contains(&plain(word).as_str()))
    {
        words.remove(0);
    }
    while words
        .last()
        .is_some_and(|word| trailing.contains(&plain(word).as_str()))
    {
        words.pop();
    }
    words
        .join(" ")
        .trim_matches(|c: char| matches!(c, ',' | '.' | ';' | ':' | '-' | ' '))
        .to_string()
}

fn span_of(folded: &str, start: usize, end: usize) -> Taken {
    Taken {
        start: folded[..start].chars().count(),
        end: folded[..end].chars().count(),
    }
}

/// What the user asked to be reminded of, and when, from one spoken or typed
/// sentence ("me lembra às 15h de ligar pro cliente", "daqui a 20 minutos",
/// "amanhã às 9 de revisar o PR"). `None` when there is no time or no
/// subject, or the time already passed — the caller then treats it as an
/// ordinary note.
pub fn parse_reminder(input: &str, now: DateTime<Local>) -> Option<ParsedReminder> {
    static TRIGGER: OnceLock<Regex> = OnceLock::new();
    static RELATIVE: OnceLock<Regex> = OnceLock::new();
    static ABSOLUTE: OnceLock<Regex> = OnceLock::new();
    static NOON: OnceLock<Regex> = OnceLock::new();
    static DAY: OnceLock<Regex> = OnceLock::new();

    let original: Vec<char> = input.chars().collect();
    let folded = fold(input);

    let trigger = regex(
        &TRIGGER,
        r"^\s*(?:lumard[,:]?\s+)?me\s+(?:lembr[ae]|avis[ae])\b",
    )
    .find(&folded)?;
    let mut taken = vec![span_of(&folded, trigger.start(), trigger.end())];

    let (due, when) = if let Some(captures) = regex(
        &RELATIVE,
        r"\b(?:daqui\s+a|daqui|em)\s+(meia|uma|um|duas|dois|tres|quatro|cinco|dez|quinze|vinte|trinta|\d{1,3})\s*(hora|horas|h|minutos|minuto|min)\b",
    )
    .captures(&folded)
    {
        let whole = captures.get(0)?;
        taken.push(span_of(&folded, whole.start(), whole.end()));
        let unit_is_hours = matches!(&captures[2], "hora" | "horas" | "h");
        let amount = if &captures[1] == "meia" {
            if !unit_is_hours {
                return None;
            }
            30
        } else {
            let value = number_word(&captures[1])?;
            if unit_is_hours { value * 60 } else { value }
        };
        if !(1..=24 * 60).contains(&amount) {
            return None;
        }
        let when = if &captures[1] == "meia" {
            tr("daqui a meia hora", "in half an hour").to_string()
        } else {
            relative_label(amount)
        };
        (now + ChronoDuration::minutes(amount), when)
    } else {
        let mut clock: Option<(u32, u32)> = None;
        if let Some(found) = regex(&NOON, r"\b(meio[ -]dia|meia[ -]noite)\b").find(&folded) {
            clock = Some(if found.as_str().starts_with("meio") { (12, 0) } else { (0, 0) });
            taken.push(span_of(&folded, found.start(), found.end()));
        } else if let Some(captures) = regex(
            &ABSOLUTE,
            r"\b(as|a)\s+(\d{1,2})((?::\d{2}|\s*h(?:oras?)?(?:\s*\d{2}|\s+e\s+(?:\d{1,2}|meia))?|\s+e\s+(?:\d{2}|meia))?)(?:\s+(?:da|de)\s+(manha|tarde|noite|madrugada))?",
        )
        .captures(&folded)
        {
            let preposition = &captures[1];
            let tail = captures.get(3).map_or("", |tail| tail.as_str());
            if preposition == "as" || !tail.is_empty() {
                let mut hour: u32 = captures[2].parse().ok()?;
                let minute: u32 = if tail.contains("meia") {
                    30
                } else {
                    tail.split(|c: char| !c.is_ascii_digit())
                        .rfind(|part| !part.is_empty())
                        .and_then(|digits| digits.parse().ok())
                        .unwrap_or(0)
                };
                if let Some(period) = captures.get(4) {
                    if matches!(period.as_str(), "tarde" | "noite") && hour < 12 {
                        hour += 12;
                    }
                }
                if hour > 23 || minute > 59 {
                    return None;
                }
                clock = Some((hour, minute));
                let whole = captures.get(0)?;
                taken.push(span_of(&folded, whole.start(), whole.end()));
            }
        }

        let mut days_ahead: Option<i64> = None;
        let mut weekday: Option<Weekday> = None;
        let mut period_default: Option<u32> = None;
        if let Some(captures) = regex(
            &DAY,
            r"\b(depois\s+de\s+amanha|amanha|hoje|segunda|terca|quarta|quinta|sexta|sabado|domingo)(?:[ -]feira)?(?:\s+(?:de|da)\s+(manha|tarde|noite))?",
        )
        .captures(&folded)
        {
            match &captures[1] {
                word if word.starts_with("depois") => days_ahead = Some(2),
                "amanha" => days_ahead = Some(1),
                "hoje" => days_ahead = Some(0),
                word => weekday = weekday_of(word),
            }
            period_default = captures.get(2).map(|period| match period.as_str() {
                "manha" => 9,
                "tarde" => 15,
                _ => 20,
            });
            let whole = captures.get(0)?;
            taken.push(span_of(&folded, whole.start(), whole.end()));
        }

        if clock.is_none() && days_ahead.is_none() && weekday.is_none() {
            return None;
        }
        let (hour, minute) = clock.unwrap_or((period_default.unwrap_or(9), 0));
        let time = NaiveTime::from_hms_opt(hour, minute, 0)?;
        let due = resolve_due(now, time, days_ahead, weekday)?;
        (due, absolute_label(due, now))
    };

    let text = leftover(
        &original,
        &taken,
        &["de", "que", "para", "pra", "ao"],
        &[
            "de", "do", "da", "que", "para", "pra", "e", "em", "as", "ao", "no", "na",
        ],
    );
    (text.chars().count() >= 2).then_some(ParsedReminder { text, due, when })
}

fn english_number(word: &str) -> Option<i64> {
    Some(match word {
        "a" | "an" | "one" => 1,
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        "seven" => 7,
        "eight" => 8,
        "nine" => 9,
        "ten" => 10,
        "eleven" => 11,
        "twelve" => 12,
        "fifteen" => 15,
        "twenty" => 20,
        "thirty" => 30,
        digits => digits.parse().ok()?,
    })
}

fn english_weekday(word: &str) -> Option<Weekday> {
    Some(match word {
        "monday" => Weekday::Mon,
        "tuesday" => Weekday::Tue,
        "wednesday" => Weekday::Wed,
        "thursday" => Weekday::Thu,
        "friday" => Weekday::Fri,
        "saturday" => Weekday::Sat,
        "sunday" => Weekday::Sun,
        _ => return None,
    })
}

/// `parse_reminder` for English: "remind me at 3 pm to call the client",
/// "remind me to stretch in 20 minutes", "remind me tomorrow at 9 to review
/// the PR". An hour without am/pm means the working day: 1 to 6 is the
/// afternoon, 7 to 11 is whichever comes next.
pub fn parse_english(input: &str, now: DateTime<Local>) -> Option<ParsedReminder> {
    static TRIGGER: OnceLock<Regex> = OnceLock::new();
    static RELATIVE: OnceLock<Regex> = OnceLock::new();
    static NOON: OnceLock<Regex> = OnceLock::new();
    static CLOCK: OnceLock<Regex> = OnceLock::new();
    static DAY: OnceLock<Regex> = OnceLock::new();

    let original: Vec<char> = input.chars().collect();
    let folded = fold(input);
    let trigger = regex(
        &TRIGGER,
        r"^\s*(?:hey\s+)?(?:lumard[,:]?\s+)?(?:please\s+)?(?:(?:can|could)\s+you\s+)?remind\s+me\b",
    )
    .find(&folded)?;
    let mut taken = vec![span_of(&folded, trigger.start(), trigger.end())];

    let (due, when) = if let Some(captures) = regex(
        &RELATIVE,
        r"\bin\s+(half\s+an|an|a|one|two|three|four|five|six|seven|eight|nine|ten|fifteen|twenty|thirty|\d{1,3})\s*(hours?|hrs?|h|minutes?|mins?)\b(\s+and\s+a\s+half\b)?",
    )
    .captures(&folded)
    {
        let whole = captures.get(0)?;
        taken.push(span_of(&folded, whole.start(), whole.end()));
        let hours = captures[2].starts_with('h');
        let half = captures[1].starts_with("half");
        if !hours && (half || captures.get(3).is_some()) {
            return None;
        }
        let amount = if half {
            30
        } else {
            let value = english_number(&captures[1])?;
            let extra = if captures.get(3).is_some() { 30 } else { 0 };
            if hours { value * 60 + extra } else { value }
        };
        if !(1..=24 * 60).contains(&amount) {
            return None;
        }
        let when = if half {
            tr("daqui a meia hora", "in half an hour").to_string()
        } else {
            relative_label(amount)
        };
        (now + ChronoDuration::minutes(amount), when)
    } else {
        let mut days_ahead: Option<i64> = None;
        let mut weekday: Option<Weekday> = None;
        let mut period: Option<String> = None;
        if let Some(captures) = regex(
            &DAY,
            r"\b(?:(?:on|this|next)\s+)?(the\s+day\s+after\s+tomorrow|day\s+after\s+tomorrow|tomorrow|today|tonight|monday|tuesday|wednesday|thursday|friday|saturday|sunday)(?:\s+(morning|afternoon|evening|night))?\b",
        )
        .captures(&folded)
        {
            match &captures[1] {
                "tomorrow" => days_ahead = Some(1),
                "today" => days_ahead = Some(0),
                "tonight" => {
                    days_ahead = Some(0);
                    period = Some("night".to_string());
                }
                word if word.contains("after") => days_ahead = Some(2),
                word => weekday = english_weekday(word),
            }
            if let Some(found) = captures.get(2) {
                period = Some(found.as_str().to_string());
            }
            let whole = captures.get(0)?;
            taken.push(span_of(&folded, whole.start(), whole.end()));
        }

        let mut clock: Option<(u32, u32)> = None;
        if let Some(found) = regex(&NOON, r"\b(?:at\s+)?(noon|midday|midnight)\b").find(&folded) {
            clock = Some(if found.as_str().ends_with("midnight") { (0, 0) } else { (12, 0) });
            taken.push(span_of(&folded, found.start(), found.end()));
        } else if let Some(captures) = regex(
            &CLOCK,
            r"\b(?:(at|by)\s+)?(\d{1,2}|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve)(?::(\d{2}))?(?:\s*(a\.m\.|p\.m\.|am\b|pm\b)|\s+(o'?clock)\b)?(?:\s+(?:in\s+the\s+(morning|afternoon|evening)|at\s+(night))\b)?",
        )
        .captures_iter(&folded)
        .find(|captures| {
            captures.get(1).is_some() || captures.get(4).is_some() || captures.get(5).is_some()
        }) {
            let mut hour = u32::try_from(english_number(&captures[2])?).ok()?;
            let minute: u32 = match captures.get(3) {
                Some(minute) => minute.as_str().parse().ok()?,
                None => 0,
            };
            if hour > 23 || minute > 59 {
                return None;
            }
            if let Some(found) = captures.get(6).or(captures.get(7)) {
                period = Some(found.as_str().to_string());
            }
            let half = captures
                .get(4)
                .map(|half| half.as_str().starts_with('p'))
                .or(period.as_deref().map(|period| period != "morning"));
            if hour <= 12 {
                let afternoon = half.unwrap_or_else(|| {
                    let morning_passed = NaiveTime::from_hms_opt(hour % 12, minute, 0)
                        .is_some_and(|time| time <= now.time());
                    match hour {
                        1..=6 | 12 => true,
                        7..=11 => {
                            days_ahead.unwrap_or(0) == 0
                                && weekday.is_none()
                                && morning_passed
                                && now.hour() < hour + 12
                        }
                        _ => false,
                    }
                });
                if hour > 0 {
                    hour = hour % 12 + if afternoon { 12 } else { 0 };
                }
            }
            clock = Some((hour, minute));
            let whole = captures.get(0)?;
            taken.push(span_of(&folded, whole.start(), whole.end()));
        }

        if clock.is_none() && days_ahead.is_none() && weekday.is_none() {
            return None;
        }
        let (hour, minute) = clock.unwrap_or_else(|| {
            let hour = match period.as_deref() {
                Some("afternoon") => 15,
                Some("evening" | "night") => 20,
                _ => 9,
            };
            (hour, 0)
        });
        let due = resolve_due(now, NaiveTime::from_hms_opt(hour, minute, 0)?, days_ahead, weekday)?;
        (due, absolute_label(due, now))
    };

    let text = leftover(
        &original,
        &taken,
        &["to", "that", "about", "for"],
        &["to", "that", "at", "on", "by", "in", "and"],
    );
    (text.chars().count() >= 2).then_some(ParsedReminder { text, due, when })
}

pub struct Reminder {
    pub id: String,
    pub text: String,
    pub due_at: String,
}

pub fn create(
    state: &SharedState,
    text: &str,
    due: DateTime<Utc>,
    session_id: Option<&str>,
) -> rusqlite::Result<Reminder> {
    let reminder = Reminder {
        id: new_id(),
        text: text.to_string(),
        due_at: due.to_rfc3339(),
    };
    let conn = state.db.lock().expect("db mutex poisoned");
    conn.execute(
        "INSERT INTO reminders (id, text, due_at, created_at, source_session_id) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![reminder.id, reminder.text, reminder.due_at, now(), session_id],
    )?;
    Ok(reminder)
}

pub fn cancel(state: &SharedState, id: &str) -> rusqlite::Result<bool> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let changed = conn.execute(
        "UPDATE reminders SET cancelled_at = ?1 WHERE id = ?2 AND delivered_at IS NULL AND cancelled_at IS NULL",
        params![now(), id],
    )?;
    Ok(changed > 0)
}

pub fn upcoming(state: &SharedState, limit: i64) -> Vec<Value> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, text, due_at FROM reminders WHERE delivered_at IS NULL AND cancelled_at IS NULL ORDER BY due_at ASC LIMIT ?1",
    ) else {
        return Vec::new();
    };
    stmt.query_map(params![limit], |row| {
        Ok(json!({
            "id": row.get::<_, String>(0)?,
            "text": row.get::<_, String>(1)?,
            "dueAt": row.get::<_, String>(2)?,
        }))
    })
    .map(|rows| rows.filter_map(Result::ok).collect())
    .unwrap_or_default()
}

fn due_now(state: &SharedState) -> Vec<(String, String, DateTime<Utc>)> {
    let conn = state.db.lock().expect("db mutex poisoned");
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, text, due_at FROM reminders WHERE delivered_at IS NULL AND cancelled_at IS NULL AND due_at <= ?1 ORDER BY due_at ASC LIMIT 5",
    ) else {
        return Vec::new();
    };
    stmt.query_map(params![Utc::now().to_rfc3339()], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })
    .map(|rows| {
        rows.filter_map(Result::ok)
            .filter_map(|(id, text, due)| {
                DateTime::parse_from_rfc3339(&due)
                    .ok()
                    .map(|parsed| (id, text, parsed.with_timezone(&Utc)))
            })
            .collect()
    })
    .unwrap_or_default()
}

fn mark_delivered(state: &SharedState, id: &str) {
    if let Ok(conn) = state.db.lock() {
        let _ = conn.execute(
            "UPDATE reminders SET delivered_at = ?1 WHERE id = ?2",
            params![now(), id],
        );
    }
}

/// What the alert says, including how late it is when the Core was off at
/// the due time.
pub fn delivery_message(text: &str, due: DateTime<Utc>, now: DateTime<Utc>) -> String {
    if now - due >= OVERDUE_AFTER {
        let local = due.with_timezone(&Local);
        trf!(
            "{text} (era para as {})",
            "{text} (it was due at {})",
            spoken_time(local.hour(), local.minute())
        )
    } else {
        text.to_string()
    }
}

async fn deliver_due(state: &SharedState) {
    for (id, text, due) in due_now(state) {
        let now_utc = Utc::now();
        if now_utc - due > GIVE_UP_AFTER {
            mark_delivered(state, &id);
            continue;
        }
        let message = delivery_message(&text, due, now_utc);
        let outcome = execute_audited_tool(
            state,
            "notify.alert_user",
            json!({ "title": "Lembrete", "message": message, "delivery": "essential" }),
            None,
            None,
            false,
        )
        .await;
        // Rate-limited alerts stay pending and go out on a later tick.
        if matches!(outcome, Some((_, ToolOutcome::Ok { .. }))) {
            mark_delivered(state, &id);
        }
    }
}

/// Delivers reminders when they fall due, and any that came due while the
/// Core was off (up to a day late) as soon as it is back.
pub fn start(state: SharedState) {
    tokio::spawn(async move {
        loop {
            deliver_due(&state).await;
            tokio::time::sleep(TICK).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: u32, hour: u32, minute: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(2026, 10, day, hour, minute, 0)
            .single()
            .expect("unambiguous local time")
    }

    // 2026-10-07 is a Wednesday.
    fn parse(input: &str) -> Option<ParsedReminder> {
        parse_reminder(input, at(7, 10, 0))
    }

    #[test]
    fn reads_english_times() {
        let due = |input: &str| {
            let parsed = parse_english(input, at(7, 10, 0)).unwrap_or_else(|| panic!("{input}"));
            (parsed.text, parsed.due)
        };
        let expect = |text: &str, due: DateTime<Local>| (text.to_string(), due);
        assert_eq!(
            due("Lumard, remind me at 3 pm to call the client"),
            expect("call the client", at(7, 15, 0))
        );
        assert_eq!(
            due("remind me to stretch in 20 minutes"),
            expect("stretch", at(7, 10, 20))
        );
        assert_eq!(
            due("remind me in an hour and a half to eat"),
            expect("eat", at(7, 11, 30))
        );
        assert_eq!(
            due("remind me in half an hour to eat"),
            expect("eat", at(7, 10, 30))
        );
        assert_eq!(
            due("can you remind me tomorrow at 9 to review the PR?"),
            expect("review the PR?", at(8, 9, 0))
        );
        assert_eq!(
            due("remind me at 5:15 to leave"),
            expect("leave", at(7, 17, 15))
        );
        assert_eq!(
            due("remind me tonight to pack"),
            expect("pack", at(7, 20, 0))
        );
        assert_eq!(
            due("remind me on Friday at noon about the invoice"),
            expect("the invoice", at(9, 12, 0))
        );
        assert_eq!(
            due("remind me at 8 a.m. to take the medicine"),
            expect("take the medicine", at(8, 8, 0))
        );
        assert_eq!(
            due("remind me to email the 3 clients at 16:00"),
            expect("email the 3 clients", at(7, 16, 0))
        );
        assert!(parse_english("remind me to call Ana", at(7, 10, 0)).is_none());
        assert!(parse_english("remind me today at 8 am to run", at(7, 10, 0)).is_none());
    }

    #[test]
    fn reads_a_clock_time_later_today() {
        let parsed = parse("me lembra às 15h de ligar pro cliente").expect("parsed");
        assert_eq!(parsed.text, "ligar pro cliente");
        assert_eq!(parsed.due, at(7, 15, 0));
        assert_eq!(parsed.when, "às 15 horas");
    }

    #[test]
    fn rolls_a_passed_clock_time_to_tomorrow() {
        let parsed = parse("me lembra às 8 e 30 de tomar o remédio").expect("parsed");
        assert_eq!(parsed.due, at(8, 8, 30));
        assert_eq!(parsed.when, "amanhã às 8 e 30");
    }

    #[test]
    fn reads_relative_times() {
        let parsed =
            parse("me lembra daqui a 20 minutos de tirar a comida do forno").expect("parsed");
        assert_eq!(parsed.text, "tirar a comida do forno");
        assert_eq!(parsed.due, at(7, 10, 20));
        assert_eq!(parsed.when, "daqui a 20 minutos");
        assert_eq!(
            parse("me lembra em meia hora de ligar")
                .expect("parsed")
                .due,
            at(7, 10, 30)
        );
        assert_eq!(
            parse("me lembra em 2 horas que tem reunião")
                .expect("parsed")
                .when,
            "daqui a 2 horas"
        );
        assert_eq!(
            parse("me lembra daqui a 1 minuto de ligar")
                .expect("parsed")
                .when,
            "daqui a 1 minuto"
        );
    }

    #[test]
    fn reads_days_periods_and_weekdays() {
        let tomorrow = parse("me lembra amanhã às 9 de revisar o PR").expect("parsed");
        assert_eq!(tomorrow.due, at(8, 9, 0));
        assert_eq!(tomorrow.text, "revisar o PR");
        assert_eq!(
            parse("me lembra às 3 da tarde de buscar o pacote")
                .expect("parsed")
                .due,
            at(7, 15, 0)
        );
        assert_eq!(
            parse("me lembra sexta de pagar o boleto")
                .expect("parsed")
                .due,
            at(9, 9, 0)
        );
        assert_eq!(
            parse("me lembra amanhã de manhã de ligar pro Marcos")
                .expect("parsed")
                .due,
            at(8, 9, 0)
        );
        assert_eq!(
            parse("me lembra ao meio-dia de almoçar")
                .expect("parsed")
                .when,
            "meio-dia"
        );
    }

    #[test]
    fn accepts_the_time_before_or_after_the_subject() {
        assert_eq!(
            parse("me lembra de ligar pro cliente às 15h")
                .expect("parsed")
                .text,
            "ligar pro cliente"
        );
        assert_eq!(
            parse("Lumard, me avisa às 17h que a daily começa")
                .expect("parsed")
                .text,
            "a daily começa"
        );
    }

    #[test]
    fn leaves_plain_notes_and_facts_alone() {
        assert_eq!(parse("me lembra de revisar o PR"), None);
        assert_eq!(parse("lembra que a reunião é às 15h"), None);
        assert_eq!(parse("me lembra às 15h"), None);
        assert_eq!(parse("me lembra de ligar para 2 clientes"), None);
    }

    #[test]
    fn rejects_times_that_already_passed_today() {
        assert_eq!(parse("me lembra hoje às 8 de ligar"), None);
    }

    #[test]
    fn says_how_late_an_overdue_reminder_is() {
        let due = Utc::now() - ChronoDuration::minutes(30);
        assert!(delivery_message("ligar", due, Utc::now()).contains("era para as"));
        assert_eq!(
            delivery_message("ligar", Utc::now() - ChronoDuration::minutes(1), Utc::now()),
            "ligar"
        );
    }
}
