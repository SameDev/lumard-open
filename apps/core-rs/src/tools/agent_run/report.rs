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
        let conn = db.lock().map_err(|_| "Banco indisponível.".to_string())?;
        agent_runs::find(&conn, id)
            .ok_or_else(|| format!("Não achei a sessão de agente \"{id}\"."))?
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
        "O Lumard não executa verificações: o que está em agentClaims foi relatado pelo agente e não foi confirmado.".to_string(),
    ];
    if !evidence.diff.is_git {
        notes.push("O projeto não é um repositório Git (ou o Git falhou): não há como comparar as alterações com o estado inicial.".to_string());
    }
    if !evidence.commits.is_empty() {
        notes.push(format!(
            "ATENÇÃO: o agente criou {} commit(s), apesar de a instrução proibir.",
            evidence.commits.len()
        ));
    }
    if evidence.diff.branch_changed {
        notes.push(format!(
            "A branch mudou de \"{}\" para \"{}\".",
            evidence.baseline_branch, evidence.branch
        ));
    }
    if !reading.state.is_active() && reading.state != agent_runs::RunState::Completed {
        notes.push(format!(
            "Estado \"{}\": não afirme que a tarefa foi concluída.",
            serde_json::to_value(reading.state)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default()
        ));
    }
    let mut mismatch = Value::Null;
    match &claims {
        None => notes.push("O agente não imprimiu o bloco de relatório pedido; não há verificações nem decisões relatadas.".to_string()),
        Some(claims) => {
            let claimed: std::collections::BTreeSet<String> = claims.files.iter().cloned().collect();
            let only_claimed: Vec<&String> = claimed.difference(&changed).collect();
            let only_git: Vec<&String> = changed.difference(&claimed).collect();
            if !only_claimed.is_empty() || !only_git.is_empty() {
                notes.push("A lista de arquivos do agente não bate com o Git; confie no Git.".to_string());
                mismatch = json!({ "claimedButNotInGit": only_claimed, "inGitButNotClaimed": only_git });
            }
            if claims.checks.is_empty() {
                notes.push("O agente não relatou nenhuma verificação executada.".to_string());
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
