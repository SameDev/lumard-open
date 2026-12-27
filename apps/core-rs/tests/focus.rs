use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use lumard_core::focus::{deliver, Focus};
use lumard_core::server::build_router;
use lumard_core::telegram::TelegramClient;
use lumard_core::tools::focus::{FocusPauseTool, FocusResumeTool, FocusStartTool, FocusStatusTool};
use lumard_core::tools::notify::AlertUserTool;
use serde_json::{json, Value};
use tower::ServiceExt;

mod common;
use common::test_state_with;

async fn body_json(response: axum::response::Response) -> Value {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    }
}

fn req(method: &str, uri: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", "Bearer secret")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn state() -> std::sync::Arc<lumard_core::server::AppState> {
    test_state_with("secret", |tools, db, bus, config| {
        let focus = Focus::new(db.clone(), bus.clone());
        tools.register(std::sync::Arc::new(FocusStatusTool {
            focus: focus.clone(),
        }));
        tools.register(std::sync::Arc::new(FocusStartTool {
            focus: focus.clone(),
        }));
        tools.register(std::sync::Arc::new(FocusPauseTool {
            focus: focus.clone(),
        }));
        tools.register(std::sync::Arc::new(FocusResumeTool { focus }));
        tools.register(std::sync::Arc::new(AlertUserTool::new(
            TelegramClient::from_config(config),
            db.clone(),
            bus.clone(),
        )));
    })
}

#[tokio::test]
async fn http_session_lifecycle_is_persistent_and_idempotent() {
    let app = build_router(state());
    let started = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                "/v1/focus",
                json!({ "goal": "Implementar X", "preset": "deep" }),
            ))
            .await
            .unwrap(),
    )
    .await;
    let id = started["session"]["id"].as_str().unwrap().to_string();
    assert_eq!(started["session"]["state"], "focusing");
    assert_eq!(started["session"]["cyclesTotal"], 3);

    let second = app
        .clone()
        .oneshot(req("POST", "/v1/focus", json!({ "goal": "outra" })))
        .await
        .unwrap();
    assert_eq!(second.status(), StatusCode::CONFLICT);

    for expected in [true, false] {
        let paused = body_json(
            app.clone()
                .oneshot(req("POST", &format!("/v1/focus/{id}/pause"), json!({})))
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(paused["changed"], expected);
        assert_eq!(paused["session"]["state"], "paused");
    }

    let current = body_json(
        app.clone()
            .oneshot(req("GET", "/v1/focus/current", json!({})))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(current["session"]["id"], id);

    let resumed = body_json(
        app.clone()
            .oneshot(req("POST", &format!("/v1/focus/{id}/resume"), json!({})))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(resumed["session"]["state"], "focusing");

    let finished = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                &format!("/v1/focus/{id}/finish"),
                json!({ "outcome": "partial", "nextStep": "ligar o webhook" }),
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(finished["session"]["state"], "ended");

    let cancel = app
        .clone()
        .oneshot(req("POST", &format!("/v1/focus/{id}/cancel"), json!({})))
        .await
        .unwrap();
    assert_eq!(cancel.status(), StatusCode::CONFLICT);

    let after = body_json(
        app.oneshot(req("GET", "/v1/focus/current", json!({})))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(after["nextStep"], "ligar o webhook");
}

#[tokio::test]
async fn http_rejects_cycles_that_do_not_fit_and_unknown_ids() {
    let app = build_router(state());
    let soon = (chrono::Utc::now() + chrono::Duration::minutes(130)).to_rfc3339();
    let response = app
        .clone()
        .oneshot(req(
            "POST",
            "/v1/focus",
            json!({ "goal": "x", "preset": "deep", "deadline": soon }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body = body_json(response).await;
    assert_eq!(body["code"], "FOCUS_CYCLES_DONT_FIT");

    let missing = app
        .oneshot(req("POST", "/v1/focus/nope/pause", json!({})))
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn chat_tools_go_through_the_confirmation_engine() {
    let app = build_router(state());
    let manual = app
        .clone()
        .oneshot(req(
            "POST",
            "/v1/tools/focus.start/execute",
            json!({ "goal": "x" }),
        ))
        .await
        .unwrap();
    assert_eq!(manual.status(), StatusCode::FORBIDDEN);

    let parked = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                "/v1/tools/focus.start/request-confirmation",
                json!({ "description": "iniciar foco", "input": { "goal": "Implementar X" } }),
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(parked["status"], "pending");
    let current = body_json(
        app.clone()
            .oneshot(req("GET", "/v1/focus/current", json!({})))
            .await
            .unwrap(),
    )
    .await;
    assert!(current["session"].is_null());

    let id = parked["id"].as_str().unwrap();
    let confirmed = app
        .clone()
        .oneshot(req(
            "POST",
            &format!("/v1/confirmations/{id}/confirm"),
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(confirmed.status(), StatusCode::OK);
    let current = body_json(
        app.oneshot(req("GET", "/v1/focus/current", json!({})))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(current["session"]["goal"], "Implementar X");
}

#[tokio::test]
async fn scheduler_notifies_once_per_boundary_without_leaking_the_goal() {
    let state = state();
    let app = build_router(state.clone());
    app.clone()
        .oneshot(req(
            "PUT",
            "/v1/focus/preferences",
            json!({ "notifyStart": true, "notifyBreaks": true }),
        ))
        .await
        .unwrap();
    app.oneshot(req(
        "POST",
        "/v1/focus",
        json!({ "goal": "Segredo do cliente", "preset": "admin" }),
    ))
    .await
    .unwrap();

    let focus = Focus::new(state.db.clone(), state.bus.clone());
    let mut receiver = state.bus.subscribe();
    let now = chrono::Utc::now();
    let next_due = deliver(&state, &focus, now).await;
    assert!(next_due.is_some());
    deliver(&state, &focus, now).await;

    let mut messages = Vec::new();
    while let Ok(event) = receiver.try_recv() {
        if event.kind == "system.notification" {
            messages.push(event.payload["body"].as_str().unwrap_or("").to_string());
        }
    }
    assert_eq!(messages, vec!["Foco iniciado: 25 min.".to_string()]);

    let later = now + chrono::Duration::minutes(26);
    deliver(&state, &focus, later).await;
    let mut messages = Vec::new();
    while let Ok(event) = receiver.try_recv() {
        if event.kind == "system.notification" {
            messages.push(event.payload["body"].as_str().unwrap_or("").to_string());
        }
    }
    assert_eq!(
        messages,
        vec!["Bloco 1 de 4 concluído. Pausa de 5 min.".to_string()]
    );
    assert!(messages.iter().all(|message| !message.contains("Segredo")));
}

#[tokio::test]
async fn start_notice_is_off_by_default() {
    let state = state();
    let app = build_router(state.clone());
    app.oneshot(req(
        "POST",
        "/v1/focus",
        json!({ "goal": "x", "preset": "admin" }),
    ))
    .await
    .unwrap();
    let focus = Focus::new(state.db.clone(), state.bus.clone());
    let mut receiver = state.bus.subscribe();
    deliver(&state, &focus, chrono::Utc::now()).await;
    while let Ok(event) = receiver.try_recv() {
        assert_ne!(event.kind, "system.notification");
    }
}

#[tokio::test]
async fn text_chat_pauses_and_answers_without_a_card_or_a_model() {
    let state = state();
    let app = build_router(state.clone());
    app.clone()
        .oneshot(req("POST", "/v1/focus", json!({ "goal": "Implementar X" })))
        .await
        .unwrap();
    let session = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                "/v1/sessions",
                json!({ "title": "Nova conversa", "channel": "desktop" }),
            ))
            .await
            .unwrap(),
    )
    .await;
    let session_id = session["id"].as_str().unwrap().to_string();

    for (text, expected_state) in [
        ("pausa o foco", "paused"),
        ("quanto falta?", "paused"),
        ("retoma o foco", "focusing"),
    ] {
        let sent = app
            .clone()
            .oneshot(req(
                "POST",
                &format!("/v1/conversations/{session_id}/messages"),
                json!({ "content": text }),
            ))
            .await
            .unwrap();
        assert_eq!(sent.status(), StatusCode::ACCEPTED);
        let mut reply = None;
        for _ in 0..50 {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            let current = body_json(
                app.clone()
                    .oneshot(req("GET", "/v1/focus/current", json!({})))
                    .await
                    .unwrap(),
            )
            .await;
            if current["session"]["state"] == expected_state {
                reply = Some(current);
                break;
            }
        }
        assert!(
            reply.is_some(),
            "{text} should leave the session {expected_state}"
        );
    }

    let confirmations = body_json(
        app.oneshot(req("GET", "/v1/confirmations", json!({})))
            .await
            .unwrap(),
    )
    .await;
    assert!(confirmations.as_array().unwrap().is_empty());
}
