use lumard_language::{tr, trf};
use std::collections::HashSet;
use std::time::{Duration, SystemTime};

use crate::agent_sessions::{self, WaitingSession};
use crate::proactive::alert;
use crate::server::SharedState;

const TICK: Duration = Duration::from_secs(20);

/// One wait of one session: the same question never alerts twice.
type Wait = (u32, SystemTime);

fn overdue(waiting: &[WaitingSession], after: Duration, now: SystemTime) -> Vec<&WaitingSession> {
    waiting
        .iter()
        .filter(|session| {
            now.duration_since(session.since)
                .is_ok_and(|waited| waited >= after)
        })
        .collect()
}

pub(crate) fn agent_label(agent: &str) -> &str {
    match agent {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "opencode" => "OpenCode",
        "agy" => "Antigravity",
        other => other,
    }
}

fn minutes(since: SystemTime, now: SystemTime) -> String {
    match now.duration_since(since).unwrap_or_default().as_secs() / 60 {
        0 | 1 => tr("1 minuto", "1 minute").to_string(),
        count => trf!("{count} minutos", "{count} minutes"),
    }
}

/// Goes to Telegram too, so it never carries what the agent asked.
fn compose(sessions: &[&WaitingSession], now: SystemTime) -> Option<(String, String)> {
    match sessions {
        [] => None,
        [one] => Some((
            trf!("{} precisa de você", "{} needs you", one.project),
            trf!(
                "{} espera sua resposta há {}.",
                "{} has been waiting for your answer for {}.",
                agent_label(one.agent),
                minutes(one.since, now)
            ),
        )),
        many => Some((
            trf!(
                "{} agentes precisam de você",
                "{} agents need you",
                many.len()
            ),
            many.iter()
                .map(|session| {
                    trf!(
                        "{} em {}, há {}.",
                        "{} in {}, for {}.",
                        agent_label(session.agent),
                        session.project,
                        minutes(session.since, now)
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
        )),
    }
}

/// Alerts once when an agent in the user's own terminals has been waiting for
/// `agent_wait_minutes`. The ones Lumard started alert through `agent_watch`.
pub fn start(state: SharedState) {
    let after = Duration::from_secs(state.config.agent_wait_minutes * 60);
    if !state.config.proactive_enabled || after.is_zero() {
        return;
    }
    tokio::spawn(async move {
        let mut announced: HashSet<Wait> = agent_sessions::waiting(&state.db)
            .await
            .iter()
            .filter(|session| session.since + after <= SystemTime::now())
            .map(|session| (session.pid, session.since))
            .collect();
        loop {
            tokio::time::sleep(TICK).await;
            let waiting = agent_sessions::waiting(&state.db).await;
            announced.retain(|wait| {
                waiting
                    .iter()
                    .any(|session| (session.pid, session.since) == *wait)
            });
            let now = SystemTime::now();
            let mut due = overdue(&waiting, after, now);
            due.retain(|session| {
                !session.running && !announced.contains(&(session.pid, session.since))
            });
            let Some((title, message)) = compose(&due, now) else {
                continue;
            };
            if alert(&state, &title, &message, "essential").await {
                announced.extend(due.iter().map(|session| (session.pid, session.since)));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(pid: u32, agent: &'static str, project: &str, since: SystemTime) -> WaitingSession {
        WaitingSession {
            pid,
            agent,
            project: project.to_string(),
            since,
            running: false,
        }
    }

    #[test]
    fn only_a_long_wait_is_overdue() {
        let now = SystemTime::now();
        let ago = |seconds| now - Duration::from_secs(seconds);
        let waiting = [
            session(1, "claude", "Horta", ago(179)),
            session(2, "codex", "Trilhas", ago(180)),
        ];
        let due = overdue(&waiting, Duration::from_secs(180), now);
        assert_eq!(due.iter().map(|item| item.pid).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn several_agents_share_one_alert() {
        let now = SystemTime::now();
        let horta = session(1, "claude", "Horta", now - Duration::from_secs(200));
        let trilhas = session(2, "agy", "Trilhas", now - Duration::from_secs(400));
        assert_eq!(compose(&[], now), None);
        assert_eq!(
            compose(&[&horta], now).unwrap(),
            (
                "Horta precisa de você".to_string(),
                "Claude Code espera sua resposta há 3 minutos.".to_string()
            )
        );
        let (title, message) = compose(&[&horta, &trilhas], now).unwrap();
        assert_eq!(title, "2 agentes precisam de você");
        assert_eq!(
            message,
            "Claude Code em Horta, há 3 minutos.\nAntigravity em Trilhas, há 6 minutos."
        );
    }
}
