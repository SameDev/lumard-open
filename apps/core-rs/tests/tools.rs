use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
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
async fn list_tools_returns_registered_read_tools_sorted() {
    let state = test_state("secret");
    let app = build_router(state);

    let res = app.oneshot(get_req("/v1/tools", "secret")).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let list = body_json(res).await;
    let names: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        vec![
            "git.diff",
            "git.status",
            "project.get_context",
            "system.get_status",
            "test.fake_dangerous",
            "test.fake_write"
        ]
    );
    assert_eq!(list[3]["risk"], "read");
    assert_eq!(list[4]["risk"], "dangerous");
    assert_eq!(list[5]["risk"], "write");
}

#[tokio::test]
async fn execute_system_status_returns_ok_result() {
    let state = test_state("secret");
    let app = build_router(state);

    let res = app
        .oneshot(req(
            "POST",
            "/v1/tools/system.get_status/execute",
            "secret",
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_json(res).await;
    assert_eq!(body["ok"], true);
    assert!(body["data"]["platform"].is_string());
    assert!(body["data"]["memory"]["totalBytes"].as_u64().unwrap() > 0);
    assert!(body["toolCallId"].is_string());
}

#[tokio::test]
async fn execute_unknown_tool_is_404() {
    let state = test_state("secret");
    let app = build_router(state);
    let res = app
        .oneshot(req(
            "POST",
            "/v1/tools/nonexistent.tool/execute",
            "secret",
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn execute_write_tool_via_manual_route_is_403() {
    let state = test_state("secret");
    let app = build_router(state);
    let res = app
        .oneshot(req(
            "POST",
            "/v1/tools/test.fake_write/execute",
            "secret",
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let body = body_json(res).await;
    assert_eq!(body["code"], "TOOL_REQUIRES_CONFIRMATION");
}

#[tokio::test]
async fn execute_audits_tool_call_row() {
    let state = test_state("secret");
    let app = build_router(state.clone());

    let res = app
        .oneshot(req(
            "POST",
            "/v1/tools/system.get_status/execute",
            "secret",
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let conn = state.db.lock().unwrap();
    let (status, tool_name, risk): (String, String, String) = conn
        .query_row(
            "SELECT status, tool_name, risk FROM tool_calls ORDER BY started_at DESC LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(status, "completed");
    assert_eq!(tool_name, "system.get_status");
    assert_eq!(risk, "read");
}

#[tokio::test]
async fn project_get_context_reads_and_redacts_instructions() {
    let state = test_state("secret");
    let app = build_router(state);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("AGENTS.md"),
        "regras do projeto\nOPENAI_API_KEY=sk-should-not-leak-1234567890",
    )
    .unwrap();

    let project = body_json(app.clone().oneshot(req("POST", "/v1/projects", "secret", json!({ "slug": "ctx-tool", "name": "Ctx Tool", "path": dir.path().to_str().unwrap() }))).await.unwrap()).await;
    let project_id = project["id"].as_str().unwrap().to_string();

    let res = app
        .oneshot(req(
            "POST",
            "/v1/tools/project.get_context/execute",
            "secret",
            json!({ "input": { "projectId": project_id } }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_json(res).await;
    assert_eq!(body["ok"], true);
    let instructions = body["data"]["instructions"].as_array().unwrap();
    assert_eq!(instructions.len(), 1);
    assert_eq!(instructions[0]["file"], "AGENTS.md");
    let content = instructions[0]["content"].as_str().unwrap();
    assert!(content.contains("regras do projeto"));
    assert!(
        !content.contains("sk-should-not-leak-1234567890"),
        "raw secret leaked into tool output: {content}"
    );
    assert!(content.contains("[REDACTED_KEY]") || content.contains("[REDACTED]"));
}

#[tokio::test]
async fn project_get_context_rejects_unknown_project() {
    let state = test_state("secret");
    let app = build_router(state);
    let res = app
        .oneshot(req(
            "POST",
            "/v1/tools/project.get_context/execute",
            "secret",
            json!({ "input": { "projectId": "missing" } }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body = body_json(res).await;
    assert_eq!(body["code"], "PROJECT_NOT_FOUND");
}

#[tokio::test]
async fn git_status_on_non_repo_directory_fails_gracefully() {
    let state = test_state("secret");
    let app = build_router(state);
    let dir = tempfile::tempdir().unwrap();

    let project = body_json(app.clone().oneshot(req("POST", "/v1/projects", "secret", json!({ "slug": "not-a-repo", "name": "Not A Repo", "path": dir.path().to_str().unwrap() }))).await.unwrap()).await;
    let project_id = project["id"].as_str().unwrap().to_string();

    let res = app
        .oneshot(req(
            "POST",
            "/v1/tools/git.status/execute",
            "secret",
            json!({ "input": { "projectId": project_id } }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body = body_json(res).await;
    assert_eq!(body["ok"], false);
}

#[tokio::test]
async fn git_status_aggregates_registered_repos_and_filters_by_name() {
    let state = test_state("secret");
    let app = build_router(state);
    let root = tempfile::tempdir().unwrap();
    for name in ["api", "web"] {
        let repo = root.path().join(name);
        std::fs::create_dir_all(&repo).unwrap();
        let init = std::process::Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(["init", "-q"])
            .status()
            .unwrap();
        assert!(init.success());
    }
    std::fs::write(root.path().join("api").join("novo.txt"), "x").unwrap();

    let project = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                "/v1/projects",
                "secret",
                json!({ "slug": "multi", "name": "Multi", "path": root.path().to_str().unwrap() }),
            ))
            .await
            .unwrap(),
    )
    .await;
    let id = project["id"].as_str().unwrap().to_string();
    for name in ["api", "web"] {
        let path = root.path().join(name);
        let res = app
            .clone()
            .oneshot(req(
                "POST",
                &format!("/v1/projects/{id}/repos"),
                "secret",
                json!({ "name": name, "path": path.to_str().unwrap() }),
            ))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);
    }

    let all = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                "/v1/tools/git.status/execute",
                "secret",
                json!({ "input": { "projectId": id } }),
            ))
            .await
            .unwrap(),
    )
    .await;
    let repos = all["data"]["repos"].as_array().unwrap();
    assert_eq!(repos.len(), 2);
    assert_eq!(repos[0]["repo"], "Multi/api");
    assert_eq!(repos[0]["clean"], false);
    assert_eq!(repos[1]["clean"], true);

    let one = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                "/v1/tools/git.status/execute",
                "secret",
                json!({ "input": { "projectId": id, "repo": "WEB" } }),
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(one["data"]["repos"].as_array().unwrap().len(), 1);

    let missing = app
        .oneshot(req(
            "POST",
            "/v1/tools/git.status/execute",
            "secret",
            json!({ "input": { "projectId": id, "repo": "nope" } }),
        ))
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn project_get_context_includes_each_repos_instructions() {
    let state = test_state("secret");
    let app = build_router(state);
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("CLAUDE.md"), "regras da raiz").unwrap();
    let api = root.path().join("api");
    std::fs::create_dir_all(&api).unwrap();
    std::fs::write(
        api.join("AGENTS.md"),
        "regras da api\nOPENAI_API_KEY=sk-should-not-leak-1234567890",
    )
    .unwrap();

    let project = body_json(app.clone().oneshot(req("POST", "/v1/projects", "secret", json!({ "slug": "ctx-multi", "name": "Ctx Multi", "path": root.path().to_str().unwrap() }))).await.unwrap()).await;
    let id = project["id"].as_str().unwrap().to_string();
    let added = app
        .clone()
        .oneshot(req(
            "POST",
            &format!("/v1/projects/{id}/repos"),
            "secret",
            json!({ "name": "api", "path": api.to_str().unwrap() }),
        ))
        .await
        .unwrap();
    assert_eq!(added.status(), StatusCode::CREATED);

    let body = body_json(
        app.oneshot(req(
            "POST",
            "/v1/tools/project.get_context/execute",
            "secret",
            json!({ "input": { "projectId": id } }),
        ))
        .await
        .unwrap(),
    )
    .await;
    assert_eq!(body["data"]["instructions"][0]["file"], "CLAUDE.md");
    let repos = body["data"]["repos"].as_array().unwrap();
    assert_eq!(repos.len(), 1);
    assert_eq!(repos[0]["name"], "api");
    assert_eq!(repos[0]["instructions"][0]["file"], "api/AGENTS.md");
    let content = repos[0]["instructions"][0]["content"].as_str().unwrap();
    assert!(content.contains("regras da api"));
    assert!(!content.contains("sk-should-not-leak-1234567890"));
}
