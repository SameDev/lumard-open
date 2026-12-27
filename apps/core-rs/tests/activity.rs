use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use chrono::{Duration, Utc};
use lumard_core::server::build_router;
use rusqlite::params;
use serde_json::{json, Value};
use tower::ServiceExt;

mod common;
use common::test_state;

async fn body_json(response: axum::response::Response) -> Value {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn get_req(uri: &str, token: &str) -> Request<Body> {
    Request::builder()
        .method("GET")
        .uri(uri)
        .header("authorization", format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap()
}

fn req(method: &str, uri: &str, token: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn insert_tool_call(
    conn: &rusqlite::Connection,
    id: &str,
    tool_name: &str,
    risk: &str,
    status: &str,
    started_at: &str,
) {
    conn.execute(
        "INSERT INTO tool_calls (id, job_id, session_id, tool_name, risk, channel, input_redacted_json, output_summary, status, confirmation_id, started_at, finished_at) VALUES (?1, NULL, NULL, ?2, ?3, 'desktop', '{}', 'resumo', ?4, NULL, ?5, ?5)",
        params![id, tool_name, risk, status, started_at],
    )
    .expect("insert tool_calls fixture row");
}

#[tokio::test]
async fn activity_stats_reports_an_empty_state_with_no_tool_calls() {
    let state = test_state("secret");
    let app = build_router(state);

    let res = app
        .oneshot(get_req("/v1/activity/stats", "secret"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let stats = body_json(res).await;

    assert_eq!(stats["totalCalls"], 0);
    assert_eq!(stats["completed"], 0);
    assert_eq!(stats["failed"], 0);
    assert_eq!(stats["byRisk"].as_array().unwrap().len(), 0);
    assert_eq!(stats["byTool"].as_array().unwrap().len(), 0);
    assert_eq!(stats["recentFailures"].as_array().unwrap().len(), 0);
    assert_eq!(stats["pendingConfirmations"], 0);
}

#[tokio::test]
async fn notification_feedback_requires_a_real_alert_and_updates_the_day_log() {
    let state = test_state("secret");
    {
        let conn = state.db.lock().unwrap();
        conn.execute(
            "INSERT INTO events (id, type, severity, payload_json, created_at) VALUES ('alert-1', 'system.notification', 'info', ?1, ?2)",
            params![json!({ "alert": true, "title": "Bom dia", "body": "Resumo" }).to_string(), Utc::now().to_rfc3339()],
        ).unwrap();
        conn.execute(
            "INSERT INTO events (id, type, severity, payload_json, created_at) VALUES ('other-1', 'project.changed', 'info', '{}', ?1)",
            params![Utc::now().to_rfc3339()],
        ).unwrap();
    }
    let app = build_router(state.clone());
    let bad = app
        .clone()
        .oneshot(req(
            "PUT",
            "/v1/notifications/alert-1/feedback",
            "secret",
            json!({ "verdict": "anything" }),
        ))
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    let other = app
        .clone()
        .oneshot(req(
            "PUT",
            "/v1/notifications/other-1/feedback",
            "secret",
            json!({ "verdict": "useful" }),
        ))
        .await
        .unwrap();
    assert_eq!(other.status(), StatusCode::NOT_FOUND);
    let saved = app
        .clone()
        .oneshot(req(
            "PUT",
            "/v1/notifications/alert-1/feedback",
            "secret",
            json!({ "verdict": "irrelevant" }),
        ))
        .await
        .unwrap();
    assert_eq!(saved.status(), StatusCode::OK);
    let before_revision = body_json(
        app.clone()
            .oneshot(get_req("/v1/today", "secret"))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(before_revision["alerts"][0]["id"], "alert-1");
    assert_eq!(before_revision["alerts"][0]["feedback"], "irrelevant");
    let revised = app
        .clone()
        .oneshot(req(
            "PUT",
            "/v1/notifications/alert-1/feedback",
            "secret",
            json!({ "verdict": "useful" }),
        ))
        .await
        .unwrap();
    assert_eq!(revised.status(), StatusCode::OK);
    let today = app.oneshot(get_req("/v1/today", "secret")).await.unwrap();
    assert_eq!(today.status(), StatusCode::OK);
    let body = body_json(today).await;
    assert_eq!(body["alerts"][0]["id"], "alert-1");
    assert_eq!(body["alerts"][0]["feedback"], "useful");
}

#[tokio::test]
async fn message_feedback_is_revisable_and_counted_for_the_correct_model() {
    let state = test_state("secret");
    let now = Utc::now().to_rfc3339();
    {
        let conn = state.db.lock().unwrap();
        conn.execute(
            "INSERT INTO sessions (id, title, channel, status, started_at, created_at, updated_at) VALUES ('s1', 'Teste', 'desktop', 'active', ?1, ?1, ?1)",
            params![now],
        ).unwrap();
        conn.execute(
            "INSERT INTO messages (id, session_id, role, content, created_at) VALUES ('u1', 's1', 'user', 'oi', ?1)",
            params![now],
        ).unwrap();
        conn.execute(
            "INSERT INTO messages (id, session_id, role, content, provider, model, token_usage_json, created_at) VALUES ('a1', 's1', 'assistant', 'olá', 'OpenAI', 'gpt-x', '{\"llmCalls\":1,\"durationMs\":100}', ?1)",
            params![now],
        ).unwrap();
    }
    let app = build_router(state.clone());
    let path = "/v1/messages/a1/feedback";
    assert_eq!(
        app.clone()
            .oneshot(req("PUT", path, "secret", json!({ "verdict": "bad" })))
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        app.clone()
            .oneshot(req(
                "PUT",
                "/v1/messages/u1/feedback",
                "secret",
                json!({ "verdict": "useful" })
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.clone()
            .oneshot(req(
                "PUT",
                path,
                "secret",
                json!({ "verdict": "incorrect" })
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        app.clone()
            .oneshot(req("PUT", path, "secret", json!({ "verdict": "useful" })))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    let messages = body_json(
        app.clone()
            .oneshot(get_req("/v1/sessions/s1/messages", "secret"))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(messages[1]["feedback"], "useful");
    let stats = body_json(
        app.clone()
            .oneshot(get_req("/v1/activity/stats", "secret"))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(stats["byModel"][0]["useful"], 1);
    assert_eq!(stats["byModel"][0]["incorrect"], 0);

    assert_eq!(
        app.oneshot(req("DELETE", "/v1/messages/a1", "secret", json!({})))
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    let remaining: i64 = state
        .db
        .lock()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM message_feedback", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(remaining, 0);
}

#[tokio::test]
async fn activity_stats_counts_calls_within_the_range_and_excludes_older_ones() {
    let state = test_state("secret");
    let now = Utc::now();
    {
        let conn = state.db.lock().unwrap();
        insert_tool_call(
            &conn,
            "t1",
            "system.get_status",
            "read",
            "completed",
            &now.to_rfc3339(),
        );
        insert_tool_call(
            &conn,
            "t2",
            "test.fake_write",
            "write",
            "failed",
            &now.to_rfc3339(),
        );
        // Outside the 7-day range — must not be counted.
        insert_tool_call(
            &conn,
            "t3",
            "system.get_status",
            "read",
            "completed",
            &(now - Duration::days(10)).to_rfc3339(),
        );
    }
    let app = build_router(state);

    let stats = body_json(
        app.oneshot(get_req("/v1/activity/stats", "secret"))
            .await
            .unwrap(),
    )
    .await;

    assert_eq!(stats["totalCalls"], 2);
    assert_eq!(stats["completed"], 1);
    assert_eq!(stats["failed"], 1);
    assert_eq!(stats["recentFailures"].as_array().unwrap().len(), 1);
    assert_eq!(stats["recentFailures"][0]["toolName"], "test.fake_write");
    let by_tool_names: Vec<&str> = stats["byTool"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["toolName"].as_str().unwrap())
        .collect();
    assert!(by_tool_names.contains(&"system.get_status"));
    assert!(by_tool_names.contains(&"test.fake_write"));
}

#[tokio::test]
async fn activity_stats_counts_pending_confirmations() {
    let state = test_state("secret");
    let app = build_router(state);

    app.clone()
        .oneshot(req(
            "POST",
            "/v1/tools/test.fake_write/request-confirmation",
            "secret",
            json!({ "description": "apagar algo" }),
        ))
        .await
        .unwrap();

    let stats = body_json(
        app.oneshot(get_req("/v1/activity/stats", "secret"))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(stats["pendingConfirmations"], 1);
}

#[tokio::test]
async fn activity_stats_sums_tokens_per_model() {
    let state = test_state("secret");
    let now = Utc::now().to_rfc3339();
    {
        let conn = state.db.lock().unwrap();
        conn.execute(
            "INSERT INTO sessions (id, title, channel, status, started_at, created_at, updated_at) VALUES ('s1', 'Teste', 'desktop', 'active', ?1, ?1, ?1)",
            params![now],
        )
        .unwrap();
        for (id, usage) in [
            (
                "m1",
                json!({ "llmCalls": 2, "durationMs": 1500, "tokens": { "prompt": 100, "completion": 20 } }),
            ),
            (
                "m2",
                json!({ "llmCalls": 1, "durationMs": 500, "tokens": { "prompt": 50, "completion": 10 } }),
            ),
        ] {
            conn.execute(
                "INSERT INTO messages (id, session_id, role, content, provider, model, token_usage_json, created_at) VALUES (?1, 's1', 'assistant', 'oi', 'OpenAI', 'gpt-x', ?2, ?3)",
                params![id, usage.to_string(), now],
            )
            .unwrap();
        }
    }
    let app = build_router(state);

    let stats = body_json(
        app.oneshot(get_req("/v1/activity/stats", "secret"))
            .await
            .unwrap(),
    )
    .await;

    let by_model = stats["byModel"].as_array().unwrap();
    assert_eq!(by_model.len(), 1);
    assert_eq!(by_model[0]["model"], "gpt-x");
    assert_eq!(by_model[0]["replies"], 2);
    assert_eq!(by_model[0]["llmCalls"], 3);
    assert_eq!(by_model[0]["promptTokens"], 150);
    assert_eq!(by_model[0]["completionTokens"], 30);
    assert_eq!(by_model[0]["durationMs"], 2000);
}

#[tokio::test]
async fn model_comparison_separates_channels_modes_and_unrated_replies() {
    let state = test_state("secret");
    let now = Utc::now().to_rfc3339();
    {
        let conn = state.db.lock().unwrap();
        conn.execute("INSERT INTO sessions (id,title,channel,status,started_at,created_at,updated_at) VALUES ('s','Teste','desktop','active',?1,?1,?1)", [&now]).unwrap();
        for (id, channel, mode, mixed, millis) in [
            ("a", "desktop", "auto", false, Some(2000)),
            ("b", "desktop", "auto", false, None),
            ("c", "voice", "auto", false, Some(4000)),
            ("d", "desktop", "private", false, Some(6000)),
            ("e", "desktop", "auto", true, Some(90000)),
        ] {
            let usage = json!({"requestType":"short_chat", "channel":channel, "requestedMode":mode, "resolvedMode":mode, "mixedModels":mixed, "turnDurationMs":millis});
            conn.execute("INSERT INTO messages (id,session_id,role,content,provider,model,token_usage_json,created_at) VALUES (?1,'s','assistant','teste','fake','model',?2,?3)", params![id, usage.to_string(), now]).unwrap();
        }
        conn.execute("INSERT INTO message_feedback (message_id,verdict,updated_at) VALUES ('a','incorrect',?1)", [&now]).unwrap();
    }
    let stats = body_json(
        build_router(state)
            .oneshot(get_req("/v1/activity/stats", "secret"))
            .await
            .unwrap(),
    )
    .await;
    let rows = stats["byRequestType"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let desktop = rows
        .iter()
        .find(|row| row["channel"] == "desktop" && row["requestedMode"] == "auto")
        .unwrap();
    assert_eq!(desktop["replies"], 2);
    assert_eq!(desktop["timedReplies"], 1);
    assert_eq!(desktop["avgTurnMs"], 2000.0);
    assert_eq!(desktop["useful"], 0);
    assert_eq!(desktop["incorrect"], 1);
}
