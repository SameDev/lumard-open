use chrono::{DateTime, Duration as ChronoDuration, Utc};
use lumard_language::{tr, trf};

use super::{InputHint, RunRecord, RunState, TerminalView};
use crate::local::terminal::AgentSignal;

const STARTING_SECONDS: i64 = 8;
const QUIET_SECONDS: i64 = 45;
const PROMPT_QUIET_SECONDS: i64 = 4;
/// A hook report counts while the output has not moved on past it by more
/// than this (the dialog is drawn right around the report).
const SIGNAL_SLACK_SECONDS: i64 = 3;
const STALLED_SECONDS: i64 = 300;
const STARTING_MAX_BYTES: u64 = 400;

#[derive(Debug, Clone, PartialEq)]
pub struct StateReading {
    pub state: RunState,
    pub reason: String,
    pub hint: Option<InputHint>,
    /// What the agent is asking, when `hint` is `Permission`; filled in by
    /// whoever holds the screen.
    pub excerpt: Option<String>,
}

fn parse_time(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|time| time.with_timezone(&Utc))
}

/// Derives the state from what can be observed — never from what the
/// agent's text says. Updates the run's output tracker as a side effect.
/// "Completed" needs the process to have exited with code 0; an agent that is
/// merely quiet is `waiting_for_input`, which is a hint, not a finish line.
pub fn observe(
    run: &mut RunRecord,
    terminal: Option<TerminalView>,
    at: DateTime<Utc>,
) -> StateReading {
    let reading = |state: RunState, reason: &str| StateReading {
        state,
        reason: reason.to_string(),
        hint: None,
        excerpt: None,
    };
    if run.stopped_by_user {
        return reading(
            RunState::Interrupted,
            tr(
                "você encerrou o terminal desta sessão",
                "you closed the terminal of this session",
            ),
        );
    }
    let Some(terminal) = terminal else {
        return reading(
            RunState::Unknown,
            tr("o terminal não existe mais (o Lumard reiniciou ou ele foi fechado); não há evidência de como terminou", "the terminal no longer exists (Lumard restarted or it was closed); there is no evidence of how it ended"),
        );
    };
    if !terminal.running {
        return match terminal.exit_code {
            Some(0) => reading(
                RunState::Completed,
                tr(
                    "o processo do agente encerrou com código 0",
                    "the agent process exited with code 0",
                ),
            ),
            Some(code) => StateReading {
                state: RunState::Failed,
                reason: trf!(
                    "o processo do agente encerrou com código {code}",
                    "the agent process exited with code {code}"
                ),
                hint: None,
                excerpt: None,
            },
            None => reading(
                RunState::Unknown,
                tr(
                    "o processo encerrou sem informar o código de saída",
                    "the process ended without reporting an exit code",
                ),
            ),
        };
    }
    if terminal.total_bytes != run.last_bytes {
        run.last_bytes = terminal.total_bytes;
        run.last_change_at = at.to_rfc3339();
    }
    let started = parse_time(&run.started_at).unwrap_or(at);
    let changed = parse_time(&run.last_change_at).unwrap_or(started);
    if at - started < ChronoDuration::seconds(STARTING_SECONDS)
        && terminal.total_bytes < STARTING_MAX_BYTES
    {
        return reading(
            RunState::Starting,
            tr("o agente acabou de abrir", "the agent just opened"),
        );
    }
    if let Some((signal, reported)) = terminal.signal {
        if changed <= reported + ChronoDuration::seconds(SIGNAL_SLACK_SECONDS) {
            return match signal {
                AgentSignal::Permission => StateReading {
                    state: RunState::WaitingForInput,
                    reason: tr("o próprio agente avisou que precisa da sua permissão", "the agent itself said it needs your permission").to_string(),
                    hint: Some(InputHint::Permission),
                    excerpt: None,
                },
                AgentSignal::TurnDone => StateReading {
                    state: RunState::WaitingForInput,
                    reason: tr("o agente terminou o turno e espera a sua próxima instrução; isso não prova que a tarefa está certa", "the agent finished its turn and is waiting for your next instruction; that does not prove the task is right").to_string(),
                    hint: Some(InputHint::TurnDone),
                    excerpt: None,
                },
            };
        }
    }
    let quiet = (at - changed).num_seconds();
    if terminal.prompt && quiet >= PROMPT_QUIET_SECONDS {
        return StateReading {
            state: RunState::WaitingForInput,
            reason: tr(
                "a tela do agente mostra um pedido de permissão ou uma escolha esperando você",
                "the agent's screen shows a permission request or a choice waiting for you",
            )
            .to_string(),
            hint: Some(InputHint::Permission),
            excerpt: None,
        };
    }
    if quiet >= STALLED_SECONDS {
        return StateReading {
            state: RunState::WaitingForInput,
            reason: trf!("sem saída nova há {} min e sem pedido visível na tela; pode ter travado ou terminado, mas isso não prova conclusão", "no new output for {} min and no visible request on the screen; it may have hung or finished, but that does not prove completion",
                quiet / 60
            ),
            hint: Some(InputHint::Stalled),
            excerpt: None,
        };
    }
    if quiet >= QUIET_SECONDS {
        return StateReading {
            state: RunState::WaitingForInput,
            reason: trf!("sem saída nova há {quiet} s; pode estar esperando você ou ter terminado, mas isso não prova conclusão", "no new output for {quiet} s; it may be waiting for you or have finished, but that does not prove completion"
            ),
            hint: None,
            excerpt: None,
        };
    }
    reading(
        RunState::Running,
        tr(
            "o agente está produzindo saída",
            "the agent is producing output",
        ),
    )
}
