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
        Weekday::Mon => "segunda-feira",
        Weekday::Tue => "terça-feira",
        Weekday::Wed => "quarta-feira",
        Weekday::Thu => "quinta-feira",
        Weekday::Fri => "sexta-feira",
        Weekday::Sat => "sábado",
        Weekday::Sun => "domingo",
    }
}

/// "15 horas", "15 e 30", "meio-dia" — how the TTS should read a clock time.
pub fn spoken_time(hour: u32, minute: u32) -> String {
    match (hour, minute) {
        (12, 0) => "meio-dia".to_string(),
        (0, 0) => "meia-noite".to_string(),
        (1, 0) => "1 hora".to_string(),
        (_, 0) => format!("{hour} horas"),
        _ => format!("{hour} e {minute}"),
    }
}

struct Taken {
    start: usize,
    end: usize,
}

/// Removes matched spans (char indices over the original text) and tidies
/// what is left into the reminder's own words.
fn leftover(original: &[char], taken: &[Taken]) -> String {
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
    let leading = ["de", "que", "para", "pra", "ao"];
    let trailing = [
        "de", "do", "da", "que", "para", "pra", "e", "em", "as", "ao", "no", "na",
    ];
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
        let when = if amount == 30 && unit_is_hours && &captures[1] == "meia" {
            "daqui a meia hora".to_string()
        } else if amount % 60 == 0 {
            let hours = amount / 60;
            format!("daqui a {hours} {}", if hours == 1 { "hora" } else { "horas" })
        } else if amount == 1 {
            "daqui a 1 minuto".to_string()
        } else {
            format!("daqui a {amount} minutos")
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
        let today = now.date_naive();
        let date = if let Some(ahead) = days_ahead {
            today + ChronoDuration::days(ahead)
        } else if let Some(target) = weekday {
            let from_today = (7 + target.num_days_from_monday() as i64 - today.weekday().num_days_from_monday() as i64) % 7;
            today + ChronoDuration::days(from_today)
        } else {
            today
        };
        let mut due = Local.from_local_datetime(&date.and_time(time)).single()?;
        if due <= now {
            if days_ahead.is_none() && weekday.is_none() {
                due += ChronoDuration::days(1);
            } else if weekday.is_some() {
                due += ChronoDuration::days(7);
            } else {
                return None;
            }
        }
        let day_label = if due.date_naive() == today {
            String::new()
        } else if due.date_naive() == today + ChronoDuration::days(1) {
            "amanhã ".to_string()
        } else if (due.date_naive() - today).num_days() < 7 {
            format!("{} ", weekday_name(due.weekday()))
        } else {
            format!("dia {} ", due.format("%d/%m"))
        };
        let at = if matches!((hour, minute), (12, 0) | (0, 0)) {
            spoken_time(hour, minute)
        } else {
            format!("às {}", spoken_time(hour, minute))
        };
        (due, format!("{day_label}{at}"))
    };

    let text = leftover(&original, &taken);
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
        format!(
            "{text} (era para as {})",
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
