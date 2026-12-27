use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use lumard_core::server::build_router;
use serde_json::{json, Value};
use tower::ServiceExt;

mod common;
use common::test_state;

async fn body_json(response: axum::response::Response) -> Value {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn request(method: &str, uri: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", "Bearer secret")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

#[tokio::test]
async fn session_and_messages_roundtrip() {
    let app = build_router(test_state("secret"));
    let created = body_json(
        app.clone()
            .oneshot(request(
                "POST",
                "/v1/sessions",
                json!({ "title": "Nova conversa", "channel": "desktop" }),
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(created["title"], "Nova conversa");
    let id = created["id"].as_str().unwrap();

    let messages = body_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/v1/sessions/{id}/messages"))
                    .header("authorization", "Bearer secret")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(messages, json!([]));

    let sent = app
        .oneshot(request(
            "POST",
            &format!("/v1/conversations/{id}/messages"),
            json!({ "content": "Olá", "mode": "private" }),
        ))
        .await
        .unwrap();
    assert_eq!(sent.status(), StatusCode::ACCEPTED);
}

#[tokio::test]
async fn deletes_a_single_message() {
    let state = test_state("secret");
    let app = build_router(state.clone());
    let created = body_json(
        app.clone()
            .oneshot(request(
                "POST",
                "/v1/sessions",
                json!({ "title": "t", "channel": "voice" }),
            ))
            .await
            .unwrap(),
    )
    .await;
    let id = created["id"].as_str().unwrap().to_string();
    state
        .db
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO messages (id, session_id, role, content, created_at) VALUES ('m1', ?1, 'user', 'oi', '2026-10-16T00:00:00Z')",
            rusqlite::params![id],
        )
        .unwrap();

    let removed = app
        .clone()
        .oneshot(request("DELETE", "/v1/messages/m1", json!({})))
        .await
        .unwrap();
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    let again = app
        .oneshot(request("DELETE", "/v1/messages/m1", json!({})))
        .await
        .unwrap();
    assert_eq!(again.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn media_request_runs_without_go_and_keeps_its_source_message() {
    use axum::{
        routing::{get, post},
        Json, Router,
    };
    use base64::Engine;
    use lumard_core::llm::LlmRouter;
    use lumard_core::media_generation::MediaGenerationClient;
    use lumard_core::tools::media_generation::GenerateMediaTool;
    use std::sync::Arc;

    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    let provider = Router::new().route("/models", get(|| async { Json(json!({"data":[{"id":"gpt-image-1"}]})) })).route("/images/generations", post(move |Json(body): Json<Value>| {
        let sender = sender.clone();
        async move {
            sender.send(body).unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(80)).await;
            Json(json!({"data":[{"b64_json":base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nmock") }]}))
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let provider_task = tokio::spawn(async move {
        axum::serve(listener, provider).await.unwrap();
    });
    let mut state = test_state("secret");
    {
        let state = Arc::get_mut(&mut state).unwrap();
        state.config.openai_api_key = "fake".into();
        state.config.openai_base_url = format!("http://{address}");
        state.config.openai_model = "gpt-image-1".into();
        state.config.ollama_base_url = format!("http://{address}");
        state.llm = Arc::new(LlmRouter::new(state.config.clone()));
        state.llm.refresh().await;
        state.tools.register(Arc::new(GenerateMediaTool {
            client: MediaGenerationClient::new(&state.config),
            llm: state.llm.clone(),
        }));
    }
    let app = build_router(state.clone());
    let created = body_json(
        app.clone()
            .oneshot(request(
                "POST",
                "/v1/sessions",
                json!({"title":"Nova conversa","channel":"desktop"}),
            ))
            .await
            .unwrap(),
    )
    .await;
    let session = created["id"].as_str().unwrap();
    let uri = format!("/v1/conversations/{session}/messages");
    let rejected = app.clone().oneshot(request("POST", &uri, json!({"content":"Uma árvore", "providerId":"openai","model":"gpt-image-1","mode":"private"}))).await.unwrap();
    assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
    assert!(receiver.try_recv().is_err());
    let mut ids = Vec::new();
    for prompt in ["Uma árvore", "Uma bola azul"] {
        let response = app
            .clone()
            .oneshot(request(
                "POST",
                &uri,
                json!({"content":prompt,"providerId":"openai","model":"gpt-image-1"}),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        ids.push(
            body_json(response).await["messageId"]
                .as_str()
                .unwrap()
                .to_string(),
        );
        let call = tokio::time::timeout(std::time::Duration::from_secs(2), receiver.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(call["prompt"], prompt);
        assert_eq!(call["model"], "gpt-image-1");
    }
    drop(app);
    let client = MediaGenerationClient::new(&state.config);
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            let items = client.list(Some(session)).await;
            if items.len() == 2 && items.iter().all(|item| item["status"] == "completed") {
                for id in &ids {
                    assert!(items.iter().any(|item| item["sourceMessageId"] == *id));
                }
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let conn = state.db.lock().unwrap();
    assert_eq!(
        conn.query_row("SELECT COUNT(*) FROM confirmations", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(conn.query_row("SELECT COUNT(*) FROM tool_calls WHERE tool_name='media.generate' AND status='completed' AND session_id=?1", [session], |r| r.get::<_, i64>(0)).unwrap(), 2);
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM messages WHERE session_id=?1",
            [session],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        2
    );
    provider_task.abort();
}
