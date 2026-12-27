use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use chrono::{Datelike, Local, Timelike};
use lumard_core::routine_alerts::deliver_due;
use lumard_core::server::build_router;
use lumard_core::telegram::TelegramClient;
use lumard_core::tools::notify::AlertUserTool;
use lumard_core::tools::routine_alert::RoutineAlertSaveTool;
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
        tools.register(std::sync::Arc::new(AlertUserTool::new(
            TelegramClient::from_config(config),
            db.clone(),
            bus.clone(),
        )));
        tools.register(std::sync::Arc::new(RoutineAlertSaveTool { db: db.clone() }));
    })
}

fn today_name() -> &'static str {
    ["seg", "ter", "qua", "qui", "sex", "sab", "dom"]
        [Local::now().weekday().num_days_from_monday() as usize]
}

#[tokio::test]
async fn http_crud_skip_and_validation() {
    let app = build_router(state());
    let created = app
        .clone()
        .oneshot(req(
            "POST",
            "/v1/routine-alerts",
            json!({ "title": "Dormir", "message": "Cama às 22h30", "timeOfDay": "22:00", "weekdays": ["seg", "ter"] }),
        ))
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let alert = body_json(created).await;
    let id = alert["id"].as_str().unwrap().to_string();
    assert_eq!(alert["weekdays"], json!(["seg", "ter"]));

    let bad = app
        .clone()
        .oneshot(req(
            "POST",
            "/v1/routine-alerts",
            json!({ "title": "x", "message": "y", "timeOfDay": "99:00", "weekdays": ["seg"] }),
        ))
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);

    let skipped = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                &format!("/v1/routine-alerts/{id}/skip"),
                json!({ "skip": true }),
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(skipped["skipDate"], Local::now().date_naive().to_string());

    let removed = app
        .clone()
        .oneshot(req(
            "DELETE",
            &format!("/v1/routine-alerts/{id}"),
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    let missing = app
        .oneshot(req(
            "DELETE",
            &format!("/v1/routine-alerts/{id}"),
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn saving_by_tool_waits_for_confirmation() {
    let app = build_router(state());
    let manual = app
        .clone()
        .oneshot(req(
            "POST",
            "/v1/tools/routine_alert.save/execute",
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(manual.status(), StatusCode::FORBIDDEN);
    let parked = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                "/v1/tools/routine_alert.save/request-confirmation",
                json!({
                    "description": "criar aviso",
                    "input": { "title": "Dormir", "message": "Cama", "timeOfDay": "22:30", "weekdays": ["qui"] }
                }),
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(parked["status"], "pending");
    let list = body_json(
        app.clone()
            .oneshot(req("GET", "/v1/routine-alerts", json!({})))
            .await
            .unwrap(),
    )
    .await;
    assert!(list.as_array().unwrap().is_empty());
    let id = parked["id"].as_str().unwrap();
    app.clone()
        .oneshot(req(
            "POST",
            &format!("/v1/confirmations/{id}/confirm"),
            json!({}),
        ))
        .await
        .unwrap();
    let list = body_json(
        app.oneshot(req("GET", "/v1/routine-alerts", json!({})))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(list.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn scheduler_sends_a_due_alert_once_and_not_a_skipped_one() {
    let state = state();
    let app = build_router(state.clone());
    let now = Local::now();
    let time = format!("{:02}:{:02}", now.hour(), now.minute());
    for title in ["Vai", "Pulado"] {
        let alert = body_json(
            app.clone()
                .oneshot(req(
                    "POST",
                    "/v1/routine-alerts",
                    json!({ "title": title, "message": format!("msg {title}"), "timeOfDay": time, "weekdays": [today_name()] }),
                ))
                .await
                .unwrap(),
        )
        .await;
        if title == "Pulado" {
            let id = alert["id"].as_str().unwrap();
            app.clone()
                .oneshot(req(
                    "POST",
                    &format!("/v1/routine-alerts/{id}/skip"),
                    json!({ "skip": true }),
                ))
                .await
                .unwrap();
        }
    }
    let mut receiver = state.bus.subscribe();
    let at = now.with_second(30).unwrap();
    deliver_due(&state, at).await;
    deliver_due(&state, at).await;
    let mut bodies = Vec::new();
    while let Ok(event) = receiver.try_recv() {
        if event.kind == "system.notification" {
            bodies.push(event.payload["body"].as_str().unwrap_or("").to_string());
        }
    }
    assert_eq!(bodies, vec!["msg Vai".to_string()]);
}
