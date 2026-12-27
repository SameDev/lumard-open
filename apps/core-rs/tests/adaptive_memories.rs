use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use lumard_core::adaptive_memory;
use lumard_core::server::build_router;
use serde_json::Value;
use tower::ServiceExt;

mod common;
use common::test_state;

fn get(uri: &str) -> Request<Body> {
    Request::builder()
        .uri(uri)
        .header("authorization", "Bearer secret")
        .body(Body::empty())
        .unwrap()
}

async fn json(response: axum::response::Response) -> Value {
    serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap()
}

fn learn(state: &lumard_core::server::SharedState, session: &str) {
    let conn = state.db.lock().unwrap();
    conn.execute(
        "INSERT INTO sessions (id, title, channel, status, started_at, created_at, updated_at) VALUES (?1,'t','desktop','active','2026-01-01','2026-01-01','2026-01-01')",
        [session],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO messages (id, session_id, role, content, created_at) VALUES (?1,?2,'user','Prefiro respostas curtas e diretas','2026-01-01')",
        [format!("m-{session}"), session.to_string()],
    )
    .unwrap();
    adaptive_memory::observe(&conn, session, false).unwrap();
}

#[tokio::test]
async fn learned_memories_are_listed_exported_and_dismissable() {
    let state = test_state("secret");
    learn(&state, "s1");
    learn(&state, "s2");
    let app = build_router(state.clone());

    let listed = json(
        app.clone()
            .oneshot(get("/v1/adaptive-memories"))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(listed[0]["scope"], "global");
    assert_eq!(listed[0]["status"], "active");
    assert_eq!(listed[0]["sessionCount"], 2);
    assert_eq!(listed[0]["sources"].as_array().unwrap().len(), 2);

    let exported = json(
        app.clone()
            .oneshot(get("/v1/adaptive-memories/export"))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(exported["version"], 1);
    assert_eq!(exported["memories"].as_array().unwrap().len(), 1);

    let id = listed[0]["id"].as_str().unwrap();
    let dismiss = |id: String| {
        Request::builder()
            .method("DELETE")
            .uri(format!("/v1/adaptive-memories/{id}"))
            .header("authorization", "Bearer secret")
            .body(Body::empty())
            .unwrap()
    };
    assert_eq!(
        app.clone()
            .oneshot(dismiss(id.to_string()))
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        app.clone()
            .oneshot(dismiss("nope".into()))
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    let after = json(app.oneshot(get("/v1/adaptive-memories")).await.unwrap()).await;
    assert_eq!(after[0]["status"], "dismissed");
}
