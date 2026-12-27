use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use lumard_core::server::build_router;
use lumard_core::undo::UndoStore;
use serde_json::Value;
use tower::ServiceExt;

mod common;
use common::test_state_with;

fn req(method: &str, uri: &str, token: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn lists_and_undoes_a_change_once() {
    let mut data_dir = None;
    let state = test_state_with("secret", |_, _, _, config| {
        data_dir = Some(config.data_dir.clone());
    });
    let undo = UndoStore::new(&data_dir.unwrap());
    let files = tempfile::tempdir().unwrap();
    let file = files.path().join("a.txt");
    std::fs::write(&file, "antes").unwrap();
    undo.write("filesystem.write_file", &file, "depois")
        .await
        .unwrap();
    let app = build_router(state);

    let denied = app
        .clone()
        .oneshot(req("GET", "/v1/undo", "wrong"))
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);

    let listed = app
        .clone()
        .oneshot(req("GET", "/v1/undo", "secret"))
        .await
        .unwrap();
    let body = to_bytes(listed.into_body(), usize::MAX).await.unwrap();
    let changes: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(changes.as_array().unwrap().len(), 1);
    assert_eq!(changes[0]["tool"], "filesystem.write_file");
    assert!(changes[0].get("afterHash").is_none());
    let uri = format!("/v1/undo/{}", changes[0]["id"].as_str().unwrap());

    let undone = app
        .clone()
        .oneshot(req("POST", &uri, "secret"))
        .await
        .unwrap();
    assert_eq!(undone.status(), StatusCode::OK);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "antes");

    let again = app.oneshot(req("POST", &uri, "secret")).await.unwrap();
    assert_eq!(again.status(), StatusCode::NOT_FOUND);
}
