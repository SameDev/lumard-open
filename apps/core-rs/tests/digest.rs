use std::sync::Arc;

use chrono::{DateTime, Local, TimeZone};
use lumard_core::digest::{deliver_due, push};
use lumard_core::server::AppState;
use lumard_core::telegram::TelegramClient;
use lumard_core::tools::notify::AlertUserTool;
use serde_json::Value;

mod common;
use common::test_state_with;

fn state() -> Arc<AppState> {
    test_state_with("secret", |tools, db, bus, config| {
        tools.register(Arc::new(AlertUserTool::new(
            TelegramClient::from_config(config),
            db.clone(),
            bus.clone(),
        )));
    })
}

fn at(hour: u32, minute: u32) -> DateTime<Local> {
    Local
        .with_ymd_and_hms(2026, 10, 15, hour, minute, 0)
        .single()
        .expect("unambiguous local time")
}

fn delivered(state: &AppState) -> Vec<Value> {
    let conn = state.db.lock().unwrap();
    let mut stmt = conn
        .prepare("SELECT payload_json FROM events WHERE type='system.notification' ORDER BY rowid")
        .unwrap();
    let rows = stmt.query_map([], |row| row.get::<_, String>(0)).unwrap();
    rows.map(|raw| serde_json::from_str(&raw.unwrap()).unwrap())
        .collect()
}

#[tokio::test]
async fn queued_alerts_go_out_once_per_slot_and_duplicates_count_once() {
    let state = state();
    push(&state.db, "CI", "O CI de X falhou.").unwrap();
    push(&state.db, "CI", "O CI de X falhou.").unwrap();
    push(&state.db, "Pull request", "Novo PR 1.").unwrap();

    deliver_due(&state, at(8, 0)).await;
    assert!(delivered(&state).is_empty());

    deliver_due(&state, at(9, 30)).await;
    deliver_due(&state, at(9, 31)).await;
    let sent = delivered(&state);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["body"], "O CI de X falhou.\nNovo PR 1.");
    assert_eq!(sent[0]["items"].as_array().unwrap().len(), 2);

    push(&state.db, "CI", "O CI de Y falhou.").unwrap();
    deliver_due(&state, at(12, 0)).await;
    assert_eq!(delivered(&state).len(), 1);
    deliver_due(&state, at(18, 0)).await;
    assert_eq!(delivered(&state)[1]["body"], "O CI de Y falhou.");
}

#[tokio::test]
async fn an_empty_queue_stays_silent() {
    let state = state();
    deliver_due(&state, at(9, 30)).await;
    push(&state.db, "CI", "Depois do horário.").unwrap();
    deliver_due(&state, at(10, 0)).await;
    assert!(delivered(&state).is_empty());
}
