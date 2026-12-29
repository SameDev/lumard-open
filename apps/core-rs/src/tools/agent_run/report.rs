use lumard_language::{tr, trf};
use serde_json::{json, Value};

use super::view::{clip_tail, refresh, run_json};
use super::Db;
use crate::agent_runs;
use crate::local::terminal::{strip_ansi, TerminalManager};

/// The evidence behind a run, side by side: the observed state, what Git
/// shows against the starting point, and what the agent claimed — kept in
/// separate fields so a claim is never mistaken for a fact.
pub async fn build_report(db: &Db, terminals: &TerminalManager, id: &str) -> Result<Value, String> {
    let mut run = {
        let conn = db
            .lock()
            .map_err(|_| tr("Banco indisponível.", "Database unavailable.").to_string())?;
        agent_runs::find(&conn, id).ok_or_else(|| {
            trf!(
                "Não achei a sessão de agente \"{id}\".",
                "I did not find the agent session \"{id}\"."
            )
        })?
    };
    let reading = refresh(db, terminals, &mut run);
    let evidence = agent_runs::collect_evidence(&run).await;
    let terminal_text = terminals
        .replay(&run.terminal_id)
        .map(|text| strip_ansi(&text));
    let claims = terminal_text
        .as_deref()
        .and_then(agent_runs::extract_claims);

    let changed = agent_runs::changed_paths(&evidence);
    let mut notes: Vec<String> = vec![
        tr("O Lumard não executa verificações: o que está em agentClaims foi relatado pelo agente e não foi confirmado.", "Lumard does not run checks: what is in agentClaims was reported by the agent and was not confirmed.").to_string(),
    ];
    if !evidence.diff.is_git {
        notes.push(tr("O projeto não é um repositório Git (ou o Git falhou): não há como comparar as alterações com o estado inicial.", "The project is not a Git repository (or Git failed): there is no way to compare the changes with the initial state.").to_string());
    }
    if !evidence.commits.is_empty() {
        notes.push(trf!(
            "ATENÇÃO: o agente criou {} commit(s), apesar de a instrução proibir.",
            "ATTENTION: the agent created {} commit(s), although the instruction forbids it.",
            evidence.commits.len()
        ));
    }
    if evidence.diff.branch_changed {
        notes.push(trf!(
            "A branch mudou de \"{}\" para \"{}\".",
            "The branch changed from \"{}\" to \"{}\".",
            evidence.baseline_branch,
            evidence.branch
        ));
    }
    if !reading.state.is_active() && reading.state != agent_runs::RunState::Completed {
        notes.push(trf!(
            "Estado \"{}\": não afirme que a tarefa foi concluída.",
            "State \"{}\": do not claim the task was finished.",
            serde_json::to_value(reading.state)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default()
        ));
    }
    let mut mismatch = Value::Null;
    match &claims {
        None => notes.push(tr("O agente não imprimiu o bloco de relatório pedido; não há verificações nem decisões relatadas.", "The agent did not print the requested report block; there are no reported checks or decisions.").to_string()),
        Some(claims) => {
            let claimed: std::collections::BTreeSet<String> = claims.files.iter().cloned().collect();
            let only_claimed: Vec<&String> = claimed.difference(&changed).collect();
            let only_git: Vec<&String> = changed.difference(&claimed).collect();
            if !only_claimed.is_empty() || !only_git.is_empty() {
                notes.push(tr("A lista de arquivos do agente não bate com o Git; confie no Git.", "The agent's file list does not match Git; trust Git.").to_string());
                mismatch = json!({ "claimedButNotInGit": only_claimed, "inGitButNotClaimed": only_git });
            }
            if claims.checks.is_empty() {
                notes.push(tr("O agente não relatou nenhuma verificação executada.", "The agent did not report any check being run.").to_string());
            }
        }
    }
    Ok(json!({
        "run": run_json(&run, &reading),
        "git": {
            "isGit": evidence.diff.is_git,
            "branch": evidence.branch,
            "baselineBranch": evidence.baseline_branch,
            "headMoved": evidence.diff.head_moved,
            "commitsCreated": evidence.commits,
            "changedBySession": evidence.diff.changed,
            "touchedPreexisting": evidence.diff.touched_preexisting,
            "committedFiles": evidence.committed_files,
            "noLongerDirty": evidence.diff.no_longer_dirty,
            "preexistingUntouchedCount": evidence.diff.untouched_preexisting.len(),
            "lineStats": evidence.stats,
        },
        "agentClaims": claims,
        "claimMismatch": mismatch,
        "notes": notes,
        "terminalTail": terminal_text.as_deref().map(clip_tail).unwrap_or_default(),
    }))
}
