use std::time::Duration;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use lumard_core::server::build_router;
use serde_json::Value;
use tower::ServiceExt;

mod common;
use common::test_state;

fn authenticated(mut request: Request<Body>) -> Request<Body> {
    request
        .headers_mut()
        .insert("authorization", "Bearer secret".parse().unwrap());
    request
}

#[tokio::test]
async fn local_integrations_report_unconfigured_without_external_calls() {
    let response = build_router(test_state("secret"))
        .oneshot(authenticated(
            Request::builder()
                .uri("/v1/obsidian/status")
                .body(Body::empty())
                .unwrap(),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["configured"],
        false
    );

    let response = build_router(test_state("secret"))
        .oneshot(authenticated(
            Request::builder()
                .uri("/v1/telegram/status")
                .body(Body::empty())
                .unwrap(),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["configured"],
        false
    );
}

#[tokio::test]
async fn jobs_reject_writes_and_audit_read_execution_with_job_id() {
    let state = test_state("secret");
    let response = build_router(state.clone())
        .oneshot(authenticated(
            Request::builder()
                .method("POST")
                .uri("/v1/jobs")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"input":{"toolName":"test.fake_write","arguments":{}}}"#,
                ))
                .unwrap(),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = build_router(state.clone())
        .oneshot(authenticated(
            Request::builder()
                .method("POST")
                .uri("/v1/jobs")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"input":{"toolName":"system.get_status","arguments":{}}}"#,
                ))
                .unwrap(),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let job_id = serde_json::from_slice::<Value>(&body).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    for _ in 0..20 {
        let found: Option<String> = state
            .db
            .lock()
            .unwrap()
            .query_row(
                "SELECT job_id FROM tool_calls WHERE job_id=?1 LIMIT 1",
                [&job_id],
                |row| row.get(0),
            )
            .ok();
        if found.as_deref() == Some(job_id.as_str()) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("job did not create an audited tool call");
}

#[tokio::test]
async fn changing_agent_hooks_needs_local_control() {
    for method in ["POST", "DELETE"] {
        let response = lumard_core::server::build_router(common::test_state("secret"))
            .oneshot(
                axum::http::Request::builder()
                    .method(method)
                    .uri("/v1/agent-hooks/codex")
                    .header("authorization", "Bearer secret")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), axum::http::StatusCode::FORBIDDEN);
    }
}
