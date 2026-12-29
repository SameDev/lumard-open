use lumard_language::{tr, trf};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::events::bus::LumardEvent;
use crate::server::{publish_event, SharedState};

const POLL: Duration = Duration::from_secs(2);
const IDLE_AFTER: Duration = Duration::from_secs(25);
const MAX_WATCH: Duration = Duration::from_secs(2 * 60 * 60);
/// A freshly opened TUI prints a few KB (banner, prompt box) and then goes
/// quiet; real work keeps redrawing, so only notify after substantial output.
const MIN_NEW_BYTES: u64 = 8_000;
/// A screen that stopped moving this long with an approval prompt on it.
const PROMPT_AFTER: Duration = Duration::from_secs(4);
const MAX_AUTO_PROMPTS: u32 = 20;
fn continue_message() -> &'static str {
    tr("Pode seguir com os próximos passos que você propôs, exceto commit, push, merge e deploy. Ao terminar, imprima o bloco <<LUMARD-RELATORIO>> atualizado.", "Go ahead with the next steps you proposed, except commit, push, merge and deploy. When you finish, print the updated <<LUMARD-RELATORIO>> block.")
}

/// Tells the session that opened an agent terminal when that agent goes
/// quiet or exits. It only publishes an event: reading the terminal and
/// summarizing it stays a request the user makes.
pub fn watch(state: SharedState, session_id: Option<String>, terminal_id: String, title: String) {
    tokio::spawn(async move {
        let started = Instant::now();
        let mut notified_total = state
            .terminals
            .activity(&terminal_id)
            .map(|(_, total)| total)
            .unwrap_or(0);
        let mut last_total = notified_total;
        let mut last_change = Instant::now();
        let mut prompted_at_total: Option<u64> = None;
        let mut auto_prompts = 0u32;
        let mut limit_notified = false;
        while started.elapsed() < MAX_WATCH {
            tokio::time::sleep(POLL).await;
            let Some((running, total)) = state.terminals.activity(&terminal_id) else {
                if let Some(run) = state
                    .db
                    .lock()
                    .ok()
                    .and_then(|conn| crate::agent_runs::find_by_terminal(&conn, &terminal_id))
                {
                    crate::local::terminal::clear_agent_commit_approval(&run.id);
                }
                return;
            };
            if total != last_total {
                last_total = total;
                last_change = Instant::now();
            }
            if running && !limit_notified {
                let screen = state
                    .terminals
                    .screen_text(&terminal_id)
                    .unwrap_or_default();
                let run = state
                    .db
                    .lock()
                    .ok()
                    .and_then(|conn| crate::agent_runs::find_by_terminal(&conn, &terminal_id));
                if let Some(mut run) =
                    run.filter(|run| crate::agent_runs::screen_has_usage_limit(&screen, &run.agent))
                {
                    limit_notified = true;
                    if !run.limit_reached {
                        run.limit_reached = true;
                        if let Ok(conn) = state.db.lock() {
                            let _ = crate::agent_runs::upsert(&conn, &run);
                        }
                        publish_event(
                            &state,
                            LumardEvent::new(
                                "terminal.agent_limit_reached",
                                session_id.clone(),
                                json!({
                                    "terminalId": terminal_id,
                                    "runId": run.id,
                                    "agent": run.agent,
                                    "title": title,
                                }),
                            ),
                        );
                        alert_user(
                            &state,
                            &trf!("{title} atingiu o limite de uso", "{title} hit its usage limit"),
                            tr("A tarefa e o worktree foram preservados. Continue manualmente com outra CLI em Terminal > Revisão, ou use `lumard handoff <run-id> <claude|codex|opencode|agy>`.", "The task and the worktree were preserved. Continue manually with another CLI in Terminal > Review, or use `lumard handoff <run-id> <claude|codex|opencode|agy>`."),
                            "essential",
                        )
                        .await;
                    }
                }
            }
            if running
                && prompted_at_total != Some(total)
                && ((last_change.elapsed() >= PROMPT_AFTER
                    && state
                        .terminals
                        .screen_text(&terminal_id)
                        .is_some_and(|screen| crate::agent_runs::screen_has_prompt(&screen)))
                    || state
                        .terminals
                        .agent_signal(&terminal_id)
                        .is_some_and(|(signal, at)| {
                            signal == crate::local::terminal::AgentSignal::Permission
                                && at.elapsed().is_ok_and(|age| age < Duration::from_secs(6))
                        }))
            {
                prompted_at_total = Some(total);
                let excerpt = state
                    .terminals
                    .screen_text(&terminal_id)
                    .map(|screen| crate::agent_runs::prompt_excerpt(&screen))
                    .unwrap_or_default();
                if auto_approve_prompt(&state, &terminal_id, &excerpt, &mut auto_prompts) {
                    publish_event(
                        &state,
                        LumardEvent::new(
                            "terminal.agent_auto_answered",
                            session_id.clone(),
                            json!({ "terminalId": terminal_id, "title": title }),
                        ),
                    );
                    continue;
                }
                let lines: Vec<&str> = excerpt.lines().collect();
                let last_lines = lines[lines.len().saturating_sub(4)..].join("\n");
                alert_user(
                    &state,
                    &trf!("{title} pede resposta", "{title} asks for an answer"),
                    &trf!(
                        "{last_lines}\n\nResponda no desktop ou com `lumard aprovar`.",
                        "{last_lines}\n\nAnswer on the desktop or with `lumard approve`."
                    ),
                    "essential",
                )
                .await;
                publish_event(
                    &state,
                    LumardEvent::new(
                        "terminal.agent_needs_input",
                        session_id.clone(),
                        json!({ "terminalId": terminal_id, "title": title }),
                    ),
                );
            }
            let reason = if !running {
                "exited"
            } else if last_change.elapsed() >= IDLE_AFTER
                && total.saturating_sub(notified_total) >= MIN_NEW_BYTES
            {
                "idle"
            } else {
                continue;
            };
            if reason == "idle" && auto_continue_idle(&state, &terminal_id, &title).await {
                notified_total = total;
                continue;
            }
            publish_event(
                &state,
                LumardEvent::new(
                    "terminal.agent_finished",
                    session_id.clone(),
                    json!({
                        "terminalId": terminal_id,
                        "title": title,
                        "reason": reason,
                        "exitCode": state.terminals.descriptor(&terminal_id).and_then(|v| v.exit_code),
                    }),
                ),
            );
            if !running {
                if let Some(run) = state
                    .db
                    .lock()
                    .ok()
                    .and_then(|conn| crate::agent_runs::find_by_terminal(&conn, &terminal_id))
                {
                    crate::local::terminal::clear_agent_commit_approval(&run.id);
                }
                let code = state
                    .terminals
                    .descriptor(&terminal_id)
                    .and_then(|v| v.exit_code);
                let outcome = match code {
                    Some(0) => "terminou",
                    Some(_) => tr("terminou com erro", "ended with an error"),
                    None => "encerrou",
                };
                alert_user(
                    &state,
                    &format!("{title} {outcome}"),
                    tr(
                        "Confira a revisão na página Terminal.",
                        "Check the review on the Terminal page.",
                    ),
                    "now",
                )
                .await;
                if code == Some(0) {
                    run_auto_checks(&state, &terminal_id).await;
                }
                return;
            }
            notified_total = total;
        }
    });
}

fn auto_run(state: &SharedState, terminal_id: &str) -> Option<crate::agent_runs::RunRecord> {
    state
        .db
        .lock()
        .ok()
        .and_then(|conn| crate::agent_runs::find_by_terminal(&conn, terminal_id))
        .filter(|run| {
            run.autonomy.as_deref() == Some("auto")
                || run.auto_continue > 0
                || run.commit_approval_session
        })
}

/// Answers a permission prompt for a run that opted into auto-continue, unless
/// the request is destructive or touches commit/push/merge/deploy.
fn auto_approve_prompt(
    state: &SharedState,
    terminal_id: &str,
    excerpt: &str,
    answered: &mut u32,
) -> bool {
    if *answered >= MAX_AUTO_PROMPTS {
        return false;
    }
    let Some(run) = auto_run(state, terminal_id) else {
        return false;
    };
    let scoped_commit =
        run.commit_approval_session && crate::agent_runs::is_commit_request(excerpt);
    if !scoped_commit && crate::agent_runs::blocks_auto_approval(excerpt) {
        return false;
    }
    let Some(screen) = state.terminals.screen_text(terminal_id) else {
        return false;
    };
    let approved = state
        .terminals
        .press(terminal_id, &crate::agent_runs::answer_keys(&screen, true));
    if approved {
        *answered += 1;
    }
    approved
}

/// When an opted-in agent stops proposing next steps, answers "go on" up to
/// the rounds the user granted, then tells him where it stopped.
async fn auto_continue_idle(state: &SharedState, terminal_id: &str, title: &str) -> bool {
    let Some(mut run) = auto_run(state, terminal_id) else {
        return false;
    };
    if run.auto_continue == 0 {
        return false;
    }
    let Some(screen) = state.terminals.screen_text(terminal_id) else {
        return false;
    };
    if !crate::agent_runs::proposes_next_steps(&screen) {
        return false;
    }
    if run.continues_used >= run.auto_continue {
        alert_user(
            state,
            &trf!("{title} propõe mais passos", "{title} proposes more steps"),
            &trf!(
                "Usei as {} rodadas automáticas. Responda no desktop se quiser continuar.",
                "I used the {} automatic rounds. Answer on the desktop if you want to continue.",
                run.auto_continue
            ),
            "essential",
        )
        .await;
        return false;
    }
    if crate::agent_runs::blocks_auto_approval(&crate::agent_runs::prompt_excerpt(&screen)) {
        alert_user(
            state,
            &trf!(
                "{title} propõe algo que não aprovo sozinho",
                "{title} proposes something I do not approve on my own"
            ),
            tr(
                "Menciona commit, push, merge, deploy ou algo destrutivo. Responda você.",
                "It mentions commit, push, merge, deploy or something destructive. You answer.",
            ),
            "essential",
        )
        .await;
        return false;
    }
    if !state.terminals.paste(terminal_id, continue_message()) {
        return false;
    }
    tokio::time::sleep(Duration::from_millis(150)).await;
    state.terminals.press(terminal_id, &["Enter"]);
    run.continues_used += 1;
    if let Ok(conn) = state.db.lock() {
        let _ = crate::agent_runs::upsert(&conn, &run);
    }
    alert_user(
        state,
        &trf!(
            "{title} · continuei sozinho",
            "{title} · I continued on my own"
        ),
        &trf!(
            "Rodada {}/{}: respondi \"pode seguir\", sem commit, push, merge nem deploy.",
            "Round {}/{}: I answered \"go ahead\", with no commit, push, merge or deploy.",
            run.continues_used,
            run.auto_continue
        ),
        "now",
    )
    .await;
    true
}

/// Pings the user through the audited `notify.alert_user`: the desktop toast,
/// the ear when he is at the machine, Telegram when he is not. Its hourly caps
/// apply, so a chatty agent cannot flood him.
async fn alert_user(state: &SharedState, title: &str, message: &str, delivery: &str) {
    let _ = crate::server::routes_tools::execute_audited_tool(
        state,
        "notify.alert_user",
        json!({ "title": title, "message": message, "delivery": delivery }),
        None,
        None,
        false,
    )
    .await;
}

/// Runs the project's declared checks for a run that asked for it and exited
/// cleanly, stores the outcome on the run and tells the user.
async fn run_auto_checks(state: &SharedState, terminal_id: &str) {
    const MAX_CHECKS: usize = 6;
    let Some(mut run) = state
        .db
        .lock()
        .ok()
        .and_then(|conn| crate::agent_runs::find_by_terminal(&conn, terminal_id))
    else {
        return;
    };
    if !run.auto_checks || !run.checks.is_empty() {
        return;
    }
    let checks = crate::agent_checks::detect(std::path::Path::new(&run.project_path));
    for check in checks.iter().take(MAX_CHECKS) {
        let result = crate::agent_checks::run(check).await;
        run.checks.push(crate::agent_runs::CheckSummary {
            label: check.label.clone(),
            exit_code: result.exit_code,
            timed_out: result.timed_out,
        });
    }
    if let Ok(conn) = state.db.lock() {
        let _ = crate::agent_runs::upsert(&conn, &run);
    }
    let passed = run.checks.iter().filter(|check| check.passed()).count();
    let total = run.checks.len();
    publish_event(
        state,
        LumardEvent::new(
            "agent_run.checks_finished",
            None,
            json!({ "runId": run.id, "passed": passed, "total": total }),
        ),
    );
    let failed: Vec<&str> = run
        .checks
        .iter()
        .filter(|check| !check.passed())
        .map(|check| check.label.as_str())
        .collect();
    let message = if total == 0 {
        tr(
            "O projeto não declara verificações para rodar.",
            "The project does not declare any checks to run.",
        )
        .to_string()
    } else if failed.is_empty() {
        trf!(
            "{passed}/{total} verificações passaram.",
            "{passed}/{total} checks passed."
        )
    } else {
        format!(
            "{passed}/{total} passaram. Falharam: {}.",
            failed.join(", ")
        )
    };
    alert_user(
        state,
        &trf!("{} · verificações", "{} · checks", run.project_name),
        &message,
        "now",
    )
    .await;
}
