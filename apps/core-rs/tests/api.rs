use axum::body::Body;
use axum::http::{Request, StatusCode};
use lumard_core::server::build_router;
use tower::ServiceExt;

mod common;
use common::test_state;

#[tokio::test]
async fn health_requires_no_auth() {
    let app = build_router(test_state("secret"));

    let response = app
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn protected_route_rejects_missing_token() {
    let app = build_router(test_state("secret"));

    let response = app
        .oneshot(
            Request::builder()
                .uri("/v1/events")
                .header("connection", "upgrade")
                .header("upgrade", "websocket")
                .header("sec-websocket-version", "13")
                .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn protected_route_rejects_a_wrong_bearer_token() {
    let app = build_router(test_state("secret"));

    let response = app
        .oneshot(
            Request::builder()
                .uri("/v1/tools")
                .header("authorization", "Bearer not-the-right-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn protected_route_accepts_the_right_bearer_token() {
    let app = build_router(test_state("secret"));

    let response = app
        .oneshot(
            Request::builder()
                .uri("/v1/tools")
                .header("authorization", "Bearer secret")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
}

// A real WS upgrade needs hyper's OnUpgrade extension, which only exists on a
// request that arrived over a real connection — Router::oneshot can't provide
// that, so this test spins up a real listener (like main.rs does) instead of
// going through oneshot.
#[tokio::test]
async fn protected_route_accepts_ws_subprotocol_token() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    let app = build_router(test_state("secret"));
    let listener = match tokio::net::TcpListener::bind("127.0.0.1:0").await {
        Ok(listener) => listener,
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => return,
        Err(error) => panic!("failed to bind test listener: {error}"),
    };
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let mut stream = TcpStream::connect(addr).await.unwrap();
    let request = format!(
        "GET /v1/events HTTP/1.1\r\n\
         Host: {addr}\r\n\
         Connection: Upgrade\r\n\
         Upgrade: websocket\r\n\
         Sec-WebSocket-Version: 13\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
         Sec-WebSocket-Protocol: lumard-token.secret\r\n\
         \r\n"
    );
    stream.write_all(request.as_bytes()).await.unwrap();

    let mut buf = [0u8; 512];
    let n = stream.read(&mut buf).await.unwrap();
    let response = String::from_utf8_lossy(&buf[..n]);

    assert!(
        response.starts_with("HTTP/1.1 101"),
        "expected 101 Switching Protocols, got: {response}"
    );
}

#[tokio::test]
async fn migrations_create_all_tables() {
    let state = test_state("secret");
    let count: i64 = state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' AND name != '_lumard_migrations'",
            [],
            |row| row.get(0),
        )
        .unwrap();

    // 25 domain tables + memories_fts (migration 0007_memories_fts.sql, external-content,
    // 4 shadow tables) + knowledge_chunks_fts (migration 0024_knowledge_index.sql, regular
    // FTS5, 5 shadow tables: _data/_idx/_content/_docsize/_config).
    assert_eq!(
        count, 36,
        "expected all 25 domain tables plus both FTS tables and their 9 shadow tables"
    );
}

#[tokio::test]
async fn sitrep_endpoint_returns_executive_summary() {
    let app = build_router(test_state("secret"));

    let response = app
        .oneshot(
            Request::builder()
                .uri("/v1/system/sitrep")
                .header("authorization", "Bearer secret")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();

    assert!(payload["spoken"].is_string());
    let spoken = payload["spoken"].as_str().unwrap();
    assert!(["Bom dia", "Boa tarde", "Boa noite"]
        .iter()
        .any(|greeting| spoken.starts_with(greeting)));
    assert!(payload["system"].is_object());
    assert!(payload["system"]["uptimeSeconds"].is_number());
    assert!(payload["openTasksCount"].is_number());
    assert!(payload["dirtyProjects"].is_array());
    assert!(payload["dockerContainers"].is_array());
}

#[tokio::test]
async fn skills_listing_requires_token_and_answers_with_empty_index() {
    let app = build_router(test_state("secret"));

    let denied = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/skills")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);

    let allowed = app
        .oneshot(
            Request::builder()
                .uri("/v1/skills?q=tdd")
                .header("authorization", "Bearer secret")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(allowed.status(), StatusCode::OK);
    let body = axum::body::to_bytes(allowed.into_body(), 1_000_000)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["skills"], serde_json::json!([]));
}

#[tokio::test]
async fn the_desktop_may_use_every_method_the_api_exposes() {
    let app = build_router(test_state("secret"));

    let response = app
        .oneshot(
            Request::builder()
                .method("OPTIONS")
                .uri("/v1/focus/preferences")
                .header("origin", "http://127.0.0.1:5173")
                .header("access-control-request-method", "PUT")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    let allowed = response.headers()["access-control-allow-methods"]
        .to_str()
        .unwrap();
    for method in ["GET", "POST", "PUT", "PATCH", "DELETE"] {
        assert!(allowed.contains(method), "{method} missing from {allowed}");
    }
}
