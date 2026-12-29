//! The language is one per process, so everything that switches it lives in
//! this binary and in a single test.

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use lumard_core::server::build_router;
use lumard_core::server::routes_settings::apply_saved_language;
use lumard_core::voice_intents::{parse, VoiceIntent};
use serde_json::{json, Value};
use tower::ServiceExt;

mod common;
use common::test_state;

async fn call(app: &axum::Router, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .header("authorization", "Bearer secret")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn set_language(app: &axum::Router, language: &str) {
    let (status, saved) = call(
        app,
        "PATCH",
        "/v1/settings",
        json!({ "defaultMode": "auto", "voiceReplies": false, "language": language }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved["preferences"]["language"], language);
}

async fn empty_task_error(app: &axum::Router) -> String {
    let (status, error) = call(app, "POST", "/v1/tasks", json!({ "title": "" })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    error["message"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn the_saved_language_decides_what_the_core_says() {
    let state = test_state("secret");
    let app = build_router(state.clone());
    let mut events = state.bus.subscribe();

    let (_, fresh) = call(&app, "GET", "/v1/settings", Value::Null).await;
    assert_eq!(fresh["preferences"]["language"], "en");
    apply_saved_language(&state.db.lock().unwrap()).unwrap();
    assert!(lumard_language::is_english());

    state
        .db
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO settings (key, value_json, sensitivity, updated_at) VALUES ('ui.preferences', '{\"defaultMode\":\"auto\",\"voiceReplies\":true}', 'normal', '2026-10-01T00:00:00Z')",
            [],
        )
        .unwrap();
    apply_saved_language(&state.db.lock().unwrap()).unwrap();
    assert!(!lumard_language::is_english());
    let (_, older) = call(&app, "GET", "/v1/settings", Value::Null).await;
    assert_eq!(older["preferences"]["language"], "pt-BR");

    set_language(&app, "pt-BR").await;
    assert_eq!(
        empty_task_error(&app).await,
        "title deve ter entre 1 e 180 caracteres"
    );

    set_language(&app, "en").await;
    assert_eq!(
        empty_task_error(&app).await,
        "title must have between 1 and 180 characters"
    );
    let (status, kept) = call(
        &app,
        "PATCH",
        "/v1/settings",
        json!({ "defaultMode": "auto", "voiceReplies": false }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(kept["preferences"]["language"], "en");
    let mut announced = Vec::new();
    while let Ok(event) = events.try_recv() {
        if event.kind == "settings.updated" {
            announced.push(event.payload["language"].clone());
        }
    }
    assert_eq!(announced, [json!("pt-BR"), json!("en"), json!("en")]);

    assert_eq!(
        lumard_core::speech_text::for_speech("Standup at 15:30, lunch at 1:10 pm & 50% done"),
        "Standup at 3:30 pm, lunch at 1:10 pm and 50 percent done"
    );
    let Some(VoiceIntent::Reminder { text, when, .. }) = parse("remind me to stretch in 2 hours")
    else {
        panic!("expected a reminder");
    };
    assert_eq!((text.as_str(), when.as_str()), ("stretch", "in 2 hours"));
    // Portuguese keeps working while the app is in English.
    assert_eq!(parse("pausa a música"), Some(VoiceIntent::Media("pause")));
}
