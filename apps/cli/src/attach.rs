use lumard_language::{tr, trf};
use std::io::{IsTerminal, Read, Write};
use std::process::{Command, Stdio};

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

use crate::api::Api;
use crate::render;

/// What `lumard agentes` prints: one line per delegated run.
pub fn runs_listing(listing: &Value) -> String {
    let runs: Vec<&Value> = listing
        .get("runs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    if runs.is_empty() {
        return tr(
            "Nenhuma delegação registrada.\n",
            "No delegations recorded.\n",
        )
        .to_string();
    }
    let mut out = String::new();
    for run in runs {
        let text = |key: &str| run.get(key).and_then(Value::as_str).unwrap_or("?");
        let hint = match run.get("inputHint").and_then(Value::as_str) {
            Some("permission") => tr(" · pede permissão", " · asks for permission"),
            Some("turn_done") => tr(" · terminou o turno", " · finished its turn"),
            Some("stalled") => tr(" · parado?", " · stalled?"),
            _ => "",
        };
        let branch = run
            .get("branch")
            .and_then(Value::as_str)
            .map(|branch| format!(" · {branch}"))
            .unwrap_or_default();
        out.push_str(&format!(
            "{}  {:<17} {:<11} {}{}{}\n",
            render::bold(text("id")),
            text("state"),
            text("agent"),
            text("project"),
            render::dim(&format!("{hint}{branch}")),
            ""
        ));
        out.push_str(&format!("          {}\n", render::dim(text("task"))));
    }
    out
}

/// Picks the terminal to attach to: a delegated run first, then any agent
/// terminal opened by hand (never a plain shell).
pub fn resolve_terminal(
    listing: &Value,
    terminals: &Value,
    wanted: Option<&str>,
) -> Result<String, String> {
    match resolve_run(listing, wanted) {
        Ok(id) => Ok(id),
        Err(run_error) => {
            let agents: Vec<&Value> = terminals
                .as_array()
                .into_iter()
                .flatten()
                .filter(|item| item.get("kind").and_then(Value::as_str) != Some("shell"))
                .filter(|item| match wanted {
                    Some(prefix) => item
                        .get("id")
                        .and_then(Value::as_str)
                        .is_some_and(|id| id.starts_with(prefix)),
                    None => item.get("running").and_then(Value::as_bool) == Some(true),
                })
                .collect();
            match agents.as_slice() {
                [one] => Ok(one
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()),
                _ => Err(run_error),
            }
        }
    }
}

fn resolve_run(listing: &Value, wanted: Option<&str>) -> Result<String, String> {
    let runs: Vec<&Value> = listing
        .get("runs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    let field = |run: &Value, key: &str| {
        run.get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let active = |run: &&Value| {
        matches!(
            run.get("state").and_then(Value::as_str),
            Some("created" | "starting" | "running" | "waiting_for_input")
        )
    };
    let candidates: Vec<&Value> = match wanted {
        Some(prefix) => runs
            .iter()
            .copied()
            .filter(|run| {
                field(run, "fullId").starts_with(prefix)
                    || field(run, "terminalId").starts_with(prefix)
            })
            .collect(),
        None => runs.iter().copied().filter(active).collect(),
    };
    match candidates.as_slice() {
        [one] => Ok(field(one, "terminalId")),
        [] => Err(match wanted {
            Some(prefix) => trf!(
                "Nenhuma sessão começa com \"{prefix}\".",
                "No session starts with \"{prefix}\"."
            ),
            None => tr(
                "Nenhum agente rodando agora. Veja `lumard agentes`.",
                "No agent running now. See `lumard agents`.",
            )
            .to_string(),
        }),
        _ => Err(tr(
            "Mais de um agente; diga qual (veja `lumard agentes`).",
            "More than one agent; say which (see `lumard agents`).",
        )
        .to_string()),
    }
}

/// The run an `aprovar`/`negar` is about — the given prefix, or the only run
/// whose terminal is showing a permission prompt — with the text of the
/// request and whether it looks destructive.
pub fn prompting_run(
    listing: &Value,
    wanted: Option<&str>,
) -> Result<(String, String, bool), String> {
    let runs: Vec<&Value> = listing
        .get("runs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|run| match wanted {
            Some(prefix) => run
                .get("fullId")
                .and_then(Value::as_str)
                .is_some_and(|id| id.starts_with(prefix)),
            None => run.get("inputHint").and_then(Value::as_str) == Some("permission"),
        })
        .collect();
    match runs.as_slice() {
        [one] => {
            let text = |key: &str| one.get(key).and_then(Value::as_str).unwrap_or_default();
            let excerpt = text("promptExcerpt");
            if excerpt.is_empty() {
                return Err(tr(
                    "Esse agente não está mostrando um pedido agora.",
                    "That agent is not showing a request now.",
                )
                .to_string());
            }
            let destructive = one.get("destructivePrompt").and_then(Value::as_bool) == Some(true);
            Ok((text("fullId").to_string(), excerpt.to_string(), destructive))
        }
        [] => Err(match wanted {
            Some(prefix) => trf!(
                "Nenhuma sessão começa com \"{prefix}\".",
                "No session starts with \"{prefix}\"."
            ),
            None => tr(
                "Nenhum agente está pedindo permissão agora.",
                "No agent is asking for permission now.",
            )
            .to_string(),
        }),
        _ => Err(tr(
            "Mais de um agente; diga qual (veja `lumard agentes`).",
            "More than one agent; say which (see `lumard agents`).",
        )
        .to_string()),
    }
}

fn stty(args: &[&str]) -> Option<String> {
    let output = Command::new("stty")
        .args(args)
        .stdin(Stdio::inherit())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn size() -> (u16, u16) {
    stty(&["size"])
        .and_then(|text| {
            let mut parts = text.split_whitespace();
            let rows = parts.next()?.parse().ok()?;
            let cols = parts.next()?.parse().ok()?;
            Some((cols, rows))
        })
        .unwrap_or((120, 36))
}

/// Puts the terminal back as it was, however attach ends.
struct RawMode(String);

impl RawMode {
    fn enter() -> Result<Self, String> {
        let saved = stty(&["-g"]).ok_or(tr(
            "não consegui ler o estado do terminal",
            "could not read the terminal state",
        ))?;
        stty(&["raw", "-echo"]).ok_or(tr(
            "não consegui colocar o terminal em modo bruto",
            "could not put the terminal in raw mode",
        ))?;
        Ok(RawMode(saved))
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        stty(&[&self.0]);
    }
}

/// Mirrors a Lumard terminal on this one. Ctrl-] detaches and leaves the
/// agent running.
pub async fn attach(api: &Api, terminal_id: &str) -> Result<(), String> {
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return Err(tr(
            "attach precisa de um terminal interativo.",
            "attach needs an interactive terminal.",
        )
        .to_string());
    }
    let socket_url = format!(
        "{}/v1/terminals/{terminal_id}/stream",
        api.settings.url.replacen("http", "ws", 1)
    );
    let mut request = socket_url
        .into_client_request()
        .map_err(|error| error.to_string())?;
    request.headers_mut().insert(
        "authorization",
        format!("Bearer {}", api.settings.token)
            .parse()
            .map_err(|_| tr("token inválido", "invalid token").to_string())?,
    );
    let (socket, _) = tokio_tungstenite::connect_async(request)
        .await
        .map_err(|error| {
            trf!(
                "não consegui abrir o terminal: {error}",
                "could not open the terminal: {error}"
            )
        })?;
    let (mut sink, mut stream) = socket.split();

    eprintln!(
        "{}",
        render::dim(tr(
            "Anexado. Ctrl-] sai e deixa o agente rodando.",
            "Attached. Ctrl-] exits and leaves the agent running."
        ))
    );
    let _raw = RawMode::enter()?;
    let (cols, rows) = size();
    let resize = |cols: u16, rows: u16| {
        Message::Text(
            json!({ "type": "resize", "cols": cols, "rows": rows })
                .to_string()
                .into(),
        )
    };
    sink.send(resize(cols, rows))
        .await
        .map_err(|error| error.to_string())?;

    let (keys_tx, mut keys_rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin().lock();
        let mut buffer = [0u8; 1024];
        while let Ok(count) = stdin.read(&mut buffer) {
            if count == 0 || keys_tx.send(buffer[..count].to_vec()).is_err() {
                break;
            }
        }
    });

    let mut last_size = (cols, rows);
    let mut ticker = tokio::time::interval(std::time::Duration::from_secs(1));
    let mut stdout = std::io::stdout();
    loop {
        tokio::select! {
            incoming = stream.next() => {
                let Some(Ok(message)) = incoming else { break };
                let Message::Text(raw) = message else { continue };
                let Ok(value) = serde_json::from_str::<Value>(&raw) else { continue };
                if value.get("type").and_then(Value::as_str) == Some("output") {
                    if let Some(data) = value.get("data").and_then(Value::as_str) {
                        let _ = stdout.write_all(data.as_bytes());
                        let _ = stdout.flush();
                    }
                }
            }
            keys = keys_rx.recv() => {
                let Some(bytes) = keys else { break };
                if bytes.contains(&0x1d) {
                    break;
                }
                let data = String::from_utf8_lossy(&bytes).into_owned();
                if sink.send(Message::Text(json!({ "type": "input", "data": data }).to_string().into())).await.is_err() {
                    break;
                }
            }
            _ = ticker.tick() => {
                let now = size();
                if now != last_size {
                    last_size = now;
                    if sink.send(resize(now.0, now.1)).await.is_err() {
                        break;
                    }
                }
            }
        }
    }
    let _ = sink.close().await;
    drop(_raw);
    eprintln!("\r\n{}", render::dim(tr("Desanexado.", "Detached.")));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing() -> Value {
        json!({ "runs": [
            { "id": "aaaa1111", "fullId": "aaaa1111-full", "terminalId": "tttt1111", "state": "running", "agent": "claude", "project": "Lumard", "task": "faz x" },
            { "id": "bbbb2222", "fullId": "bbbb2222-full", "terminalId": "tttt2222", "state": "completed", "agent": "codex", "project": "Lumard", "task": "faz y" }
        ]})
    }

    #[test]
    fn without_an_argument_it_attaches_to_the_only_active_run() {
        assert_eq!(
            resolve_terminal(&listing(), &json!([]), None).as_deref(),
            Ok("tttt1111")
        );
    }

    #[test]
    fn a_run_or_terminal_prefix_picks_one_session() {
        assert_eq!(
            resolve_terminal(&listing(), &json!([]), Some("bbbb")).as_deref(),
            Ok("tttt2222")
        );
        assert_eq!(
            resolve_terminal(&listing(), &json!([]), Some("tttt1")).as_deref(),
            Ok("tttt1111")
        );
        assert!(resolve_terminal(&listing(), &json!([]), Some("zz")).is_err());
        assert!(resolve_terminal(&listing(), &json!([]), Some("tttt"))
            .expect_err("ambiguous")
            .contains("Mais de um"));
    }

    #[test]
    fn two_active_runs_need_an_explicit_choice() {
        let mut two = listing();
        two["runs"][1]["state"] = json!("waiting_for_input");
        assert!(resolve_terminal(&two, &json!([]), None).is_err());
    }

    #[test]
    fn falls_back_to_a_hand_opened_agent_terminal_but_never_a_shell() {
        let none = json!({ "runs": [] });
        let terminals = json!([
            { "id": "sh111111", "kind": "shell", "running": true },
            { "id": "ag222222", "kind": "claude", "running": true }
        ]);
        assert_eq!(
            resolve_terminal(&none, &terminals, None).as_deref(),
            Ok("ag222222")
        );
        assert_eq!(
            resolve_terminal(&none, &terminals, Some("ag2")).as_deref(),
            Ok("ag222222")
        );
        assert!(resolve_terminal(&none, &terminals, Some("sh1")).is_err());
    }

    #[test]
    fn approval_targets_the_run_that_is_asking_and_carries_what_it_asks() {
        let mut asking = listing();
        asking["runs"][1]["inputHint"] = json!("permission");
        asking["runs"][1]["promptExcerpt"] = json!("Do you want to proceed?\n  rm -rf build");
        asking["runs"][1]["destructivePrompt"] = json!(true);
        let (run, excerpt, destructive) = prompting_run(&asking, None).unwrap();
        assert_eq!(run, "bbbb2222-full");
        assert!(excerpt.contains("rm -rf build") && destructive);
        assert!(prompting_run(&asking, Some("aaaa"))
            .unwrap_err()
            .contains("não está mostrando"));
        assert!(prompting_run(&listing(), None).is_err());
    }

    #[test]
    fn lists_hints_and_branches() {
        let mut one = listing();
        one["runs"][0]["inputHint"] = json!("permission");
        one["runs"][0]["branch"] = json!("lumard/run-aaaa1111");
        let text = runs_listing(&one);
        assert!(text.contains("pede permissão") && text.contains("lumard/run-aaaa1111"));
        assert!(runs_listing(&json!({ "runs": [] })).contains("Nenhuma"));
    }
}
