use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use chrono::{DateTime, Utc};
use lumard_core::server::build_router;
use serde_json::{json, Value};
use tower::ServiceExt;

mod common;
use common::test_state;

async fn body_json(response: axum::response::Response) -> Value {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    }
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

fn get_req(uri: &str, token: &str) -> Request<Body> {
    Request::builder()
        .method("GET")
        .uri(uri)
        .header("authorization", format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn request_confirmation_rejects_read_tool() {
    let state = test_state("secret");
    let app = build_router(state);
    let res = app
        .oneshot(req(
            "POST",
            "/v1/tools/system.get_status/request-confirmation",
            "secret",
            json!({ "description": "teste" }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    let body = body_json(res).await;
    assert_eq!(body["code"], "TOOL_DOES_NOT_REQUIRE_CONFIRMATION");
}

#[tokio::test]
async fn request_confirmation_rejects_unknown_tool() {
    let state = test_state("secret");
    let app = build_router(state);
    let res = app
        .oneshot(req(
            "POST",
            "/v1/tools/nonexistent/request-confirmation",
            "secret",
            json!({ "description": "teste" }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn confirm_flow_executes_tool_and_marks_confirmed() {
    let state = test_state("secret");
    let app = build_router(state.clone());

    let created = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                "/v1/tools/test.fake_write/request-confirmation",
                "secret",
                json!({ "description": "apagar algo perigoso" }),
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(created["status"], "pending");
    assert_eq!(created["toolName"], "test.fake_write");
    let id = created["id"].as_str().unwrap().to_string();

    let list = body_json(
        app.clone()
            .oneshot(get_req("/v1/confirmations", "secret"))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(list.as_array().unwrap().len(), 1);

    let confirm_res = app
        .clone()
        .oneshot(req(
            "POST",
            &format!("/v1/confirmations/{id}/confirm"),
            "secret",
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(confirm_res.status(), StatusCode::OK);
    let confirmed = body_json(confirm_res).await;
    assert_eq!(confirmed["ok"], true);
    assert_eq!(confirmed["confirmation"]["status"], "confirmed");
    assert_eq!(confirmed["confirmation"]["confirmedBy"], "user");

    // input is zeroed out after resolution
    {
        let conn = state.db.lock().unwrap();
        let input_json: String = conn
            .query_row(
                "SELECT input_json FROM confirmations WHERE id = ?1",
                [&id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(input_json, "{}");
    }

    // confirming again is rejected — no longer pending
    let second = app
        .oneshot(req(
            "POST",
            &format!("/v1/confirmations/{id}/confirm"),
            "secret",
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(second.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn reject_flow_marks_rejected_and_does_not_execute() {
    let state = test_state("secret");
    let app = build_router(state.clone());

    let created = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                "/v1/tools/test.fake_write/request-confirmation",
                "secret",
                json!({ "description": "apagar algo" }),
            ))
            .await
            .unwrap(),
    )
    .await;
    let id = created["id"].as_str().unwrap().to_string();

    let reject_res = app
        .clone()
        .oneshot(req(
            "POST",
            &format!("/v1/confirmations/{id}/reject"),
            "secret",
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(reject_res.status(), StatusCode::OK);
    let rejected = body_json(reject_res).await;
    assert_eq!(rejected["confirmation"]["status"], "rejected");

    // no tool_calls row was created — reject never executes the tool
    {
        let conn = state.db.lock().unwrap();
        let count: i64 = conn
            .query_row("SELECT count(*) FROM tool_calls", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }

    let second = app
        .oneshot(req(
            "POST",
            &format!("/v1/confirmations/{id}/reject"),
            "secret",
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(second.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn dangerous_confirmation_requires_matching_confirm_text() {
    let state = test_state("secret");
    let app = build_router(state);

    let created = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                "/v1/tools/test.fake_dangerous/request-confirmation",
                "secret",
                json!({ "description": "enviar mensagem no ticket" }),
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(created["risk"], "dangerous");
    let id = created["id"].as_str().unwrap().to_string();

    // no confirmText at all
    let missing_text = app
        .clone()
        .oneshot(req(
            "POST",
            &format!("/v1/confirmations/{id}/confirm"),
            "secret",
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(missing_text.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // wrong confirmText — still pending afterwards, not burned
    let wrong_text = app
        .clone()
        .oneshot(req(
            "POST",
            &format!("/v1/confirmations/{id}/confirm"),
            "secret",
            json!({ "confirmText": "not the tool name" }),
        ))
        .await
        .unwrap();
    assert_eq!(wrong_text.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let list = body_json(
        app.clone()
            .oneshot(get_req("/v1/confirmations", "secret"))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(list[0]["status"], "pending");

    // correct confirmText (case-insensitive) executes it
    let correct = app
        .oneshot(req(
            "POST",
            &format!("/v1/confirmations/{id}/confirm"),
            "secret",
            json!({ "confirmText": "TEST.FAKE_DANGEROUS" }),
        ))
        .await
        .unwrap();
    assert_eq!(correct.status(), StatusCode::OK);
}

#[tokio::test]
async fn dangerous_confirmation_gets_a_shorter_ttl_than_write() {
    let state = test_state("secret");
    let app = build_router(state);

    let write = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                "/v1/tools/test.fake_write/request-confirmation",
                "secret",
                json!({ "description": "x" }),
            ))
            .await
            .unwrap(),
    )
    .await;
    let dangerous = body_json(
        app.oneshot(req(
            "POST",
            "/v1/tools/test.fake_dangerous/request-confirmation",
            "secret",
            json!({ "description": "x" }),
        ))
        .await
        .unwrap(),
    )
    .await;

    let write_expires: DateTime<Utc> = write["expiresAt"].as_str().unwrap().parse().unwrap();
    let dangerous_expires: DateTime<Utc> =
        dangerous["expiresAt"].as_str().unwrap().parse().unwrap();
    assert!(dangerous_expires < write_expires);
}

#[tokio::test]
async fn confirm_unknown_id_is_404() {
    let state = test_state("secret");
    let app = build_router(state);
    let res = app
        .oneshot(req(
            "POST",
            "/v1/confirmations/missing/confirm",
            "secret",
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}
