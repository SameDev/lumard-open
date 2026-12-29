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
async fn task_create_list_update_delete_roundtrip() {
    let state = test_state("secret");
    let app = build_router(state);

    let create_res = app
        .clone()
        .oneshot(req(
            "POST",
            "/v1/tasks",
            "secret",
            json!({ "title": "Revisar proposta" }),
        ))
        .await
        .unwrap();
    assert_eq!(create_res.status(), StatusCode::CREATED);
    let created = body_json(create_res).await;
    assert_eq!(created["title"], "Revisar proposta");
    assert_eq!(created["status"], "open");
    assert_eq!(created["priority"], "normal");
    let id = created["id"].as_str().unwrap().to_string();

    let list_res = app
        .clone()
        .oneshot(get_req("/v1/tasks", "secret"))
        .await
        .unwrap();
    assert_eq!(list_res.status(), StatusCode::OK);
    let list = body_json(list_res).await;
    assert_eq!(list.as_array().unwrap().len(), 1);

    let update_res = app
        .clone()
        .oneshot(req(
            "PATCH",
            &format!("/v1/tasks/{id}"),
            "secret",
            json!({ "status": "completed" }),
        ))
        .await
        .unwrap();
    assert_eq!(update_res.status(), StatusCode::OK);
    let updated = body_json(update_res).await;
    assert_eq!(updated["status"], "completed");

    let delete_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/v1/tasks/{id}"))
                .header("authorization", "Bearer secret")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(delete_res.status(), StatusCode::NO_CONTENT);

    let missing_update = app
        .oneshot(req(
            "PATCH",
            &format!("/v1/tasks/{id}"),
            "secret",
            json!({ "status": "open" }),
        ))
        .await
        .unwrap();
    assert_eq!(missing_update.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn task_rejects_blank_title() {
    let state = test_state("secret");
    let app = build_router(state);
    let res = app
        .oneshot(req(
            "POST",
            "/v1/tasks",
            "secret",
            json!({ "title": "   " }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn task_external_id_conflict_is_409() {
    let state = test_state("secret");
    let app = build_router(state);

    let first = app
        .clone()
        .oneshot(req(
            "POST",
            "/v1/tasks",
            "secret",
            json!({ "title": "A", "source": "clickup", "externalId": "CU-1" }),
        ))
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::CREATED);

    let second = app
        .oneshot(req(
            "POST",
            "/v1/tasks",
            "secret",
            json!({ "title": "B", "source": "clickup", "externalId": "CU-1" }),
        ))
        .await
        .unwrap();
    assert_eq!(second.status(), StatusCode::CONFLICT);
    let body = body_json(second).await;
    assert_eq!(body["code"], "TASK_EXTERNAL_ID_ALREADY_REGISTERED");
}

#[tokio::test]
async fn task_update_details_to_null_clears_it() {
    let state = test_state("secret");
    let app = build_router(state);

    let created = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                "/v1/tasks",
                "secret",
                json!({ "title": "A", "details": "nota" }),
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(created["details"], "nota");
    let id = created["id"].as_str().unwrap().to_string();

    let updated = body_json(
        app.oneshot(req(
            "PATCH",
            &format!("/v1/tasks/{id}"),
            "secret",
            json!({ "details": null }),
        ))
        .await
        .unwrap(),
    )
    .await;
    assert_eq!(updated["details"], Value::Null);
}

#[tokio::test]
async fn memory_create_list_delete_roundtrip() {
    let state = test_state("secret");
    let app = build_router(state);

    let create_res = app
        .clone()
        .oneshot(req(
            "POST",
            "/v1/memories",
            "secret",
            json!({ "category": "identity", "title": "Nome", "content": "O usuário" }),
        ))
        .await
        .unwrap();
    assert_eq!(create_res.status(), StatusCode::CREATED);
    let created = body_json(create_res).await;
    let id = created["id"].as_str().unwrap().to_string();

    let update_res = app
        .clone()
        .oneshot(req(
            "PATCH",
            &format!("/v1/memories/{id}"),
            "secret",
            json!({ "title": "Nome atualizado", "content": "Ana Souza" }),
        ))
        .await
        .unwrap();
    assert_eq!(update_res.status(), StatusCode::OK);
    let updated = body_json(update_res).await;
    assert_eq!(updated["title"], "Nome atualizado");
    assert_eq!(updated["content"], "Ana Souza");

    let delete_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/v1/memories/{id}"))
                .header("authorization", "Bearer secret")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(delete_res.status(), StatusCode::NO_CONTENT);

    let list = body_json(
        app.oneshot(get_req("/v1/memories", "secret"))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(list.as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn memory_create_joins_the_source_session_title() {
    let state = test_state("secret");
    let app = build_router(state);

    let session = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                "/v1/sessions",
                "secret",
                json!({ "title": "Papo sobre o Lumard", "channel": "desktop" }),
            ))
            .await
            .unwrap(),
    )
    .await;
    let session_id = session["id"].as_str().unwrap().to_string();

    let created = body_json(
        app.oneshot(req(
            "POST",
            "/v1/memories",
            "secret",
            json!({ "category": "decision", "title": "x", "content": "y", "sourceSessionId": session_id }),
        ))
        .await
        .unwrap(),
    )
    .await;
    assert_eq!(created["sourceSessionId"], session_id);
    assert_eq!(created["sourceSessionTitle"], "Papo sobre o Lumard");
}

#[tokio::test]
async fn memory_create_rejects_an_unknown_source_session() {
    let state = test_state("secret");
    let app = build_router(state);

    let res = app
        .oneshot(req(
            "POST",
            "/v1/memories",
            "secret",
            json!({ "category": "decision", "title": "x", "content": "y", "sourceSessionId": "does-not-exist" }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn memory_rejects_invalid_category() {
    let state = test_state("secret");
    let app = build_router(state);
    let res = app
        .oneshot(req(
            "POST",
            "/v1/memories",
            "secret",
            json!({ "category": "nonsense", "title": "x", "content": "y" }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn routine_create_and_delete() {
    let state = test_state("secret");
    let app = build_router(state);

    let created = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                "/v1/routines",
                "secret",
                json!({ "name": "Standup", "prompt": "Resuma o dia" }),
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(created["enabled"], true);
    assert!(created["dailyAt"].is_null());
    let id = created["id"].as_str().unwrap().to_string();

    let delete_res = app
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/v1/routines/{id}"))
                .header("authorization", "Bearer secret")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(delete_res.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn routine_create_rejects_an_invalid_daily_at() {
    let state = test_state("secret");
    let app = build_router(state);

    let res = app
        .oneshot(req(
            "POST",
            "/v1/routines",
            "secret",
            json!({ "name": "Briefing", "prompt": "Veja minhas tarefas", "dailyAt": "25:00" }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn routine_update_schedules_and_toggles_it() {
    let state = test_state("secret");
    let app = build_router(state);

    let created = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                "/v1/routines",
                "secret",
                json!({ "name": "Briefing matinã", "prompt": "Veja minhas tarefas e lembretes" }),
            ))
            .await
            .unwrap(),
    )
    .await;
    let id = created["id"].as_str().unwrap().to_string();

    let updated = body_json(
        app.clone()
            .oneshot(req(
                "PATCH",
                &format!("/v1/routines/{id}"),
                "secret",
                json!({ "dailyAt": "08:00" }),
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(updated["dailyAt"], "08:00");
    assert_eq!(updated["enabled"], true);

    let disabled = body_json(
        app.oneshot(req(
            "PATCH",
            &format!("/v1/routines/{id}"),
            "secret",
            json!({ "enabled": false }),
        ))
        .await
        .unwrap(),
    )
    .await;
    assert_eq!(disabled["enabled"], false);
    // enabled=false alone must not have touched the previously-set schedule.
    assert_eq!(disabled["dailyAt"], "08:00");
}

#[tokio::test]
async fn routine_create_rejects_an_event_trigger_outside_the_allowlist() {
    let state = test_state("secret");
    let app = build_router(state);

    let res = app
        .oneshot(req(
            "POST",
            "/v1/routines",
            "secret",
            json!({ "name": "Vigia", "prompt": "Avise se algo falhar", "eventTrigger": "assistant.token" }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn routine_update_sets_and_clears_the_event_trigger() {
    let state = test_state("secret");
    let app = build_router(state);

    let created = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                "/v1/routines",
                "secret",
                json!({ "name": "Vigia", "prompt": "Avise se algo falhar" }),
            ))
            .await
            .unwrap(),
    )
    .await;
    let id = created["id"].as_str().unwrap().to_string();
    assert!(created["eventTrigger"].is_null());

    let updated = body_json(
        app.clone()
            .oneshot(req(
                "PATCH",
                &format!("/v1/routines/{id}"),
                "secret",
                json!({ "eventTrigger": "tool.failed" }),
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(updated["eventTrigger"], "tool.failed");

    let cleared = body_json(
        app.oneshot(req(
            "PATCH",
            &format!("/v1/routines/{id}"),
            "secret",
            json!({ "eventTrigger": null }),
        ))
        .await
        .unwrap(),
    )
    .await;
    assert!(cleared["eventTrigger"].is_null());
}

#[tokio::test]
async fn routine_update_rejects_an_empty_body() {
    let state = test_state("secret");
    let app = build_router(state);

    let created = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                "/v1/routines",
                "secret",
                json!({ "name": "Briefing", "prompt": "Veja minhas tarefas" }),
            ))
            .await
            .unwrap(),
    )
    .await;
    let id = created["id"].as_str().unwrap().to_string();

    let res = app
        .oneshot(req(
            "PATCH",
            &format!("/v1/routines/{id}"),
            "secret",
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn project_register_rejects_untrusted_path() {
    let state = test_state("secret");
    let app = build_router(state);

    let res = app
        .oneshot(req("POST", "/v1/projects", "secret", json!({ "slug": "meu-projeto", "name": "Meu Projeto", "path": "/nonexistent/definitely/not/here" })))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn project_register_accepts_real_owned_directory() {
    let state = test_state("secret");
    let app = build_router(state);
    let dir = tempfile::tempdir().unwrap();

    let res = app
        .clone()
        .oneshot(req("POST", "/v1/projects", "secret", json!({ "slug": "meu-projeto", "name": "Meu Projeto", "path": dir.path().to_str().unwrap() })))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let created = body_json(res).await;
    let id = created["id"].as_str().unwrap().to_string();

    let get_res = app
        .oneshot(get_req(&format!("/v1/projects/{id}"), "secret"))
        .await
        .unwrap();
    assert_eq!(get_res.status(), StatusCode::OK);
}

#[tokio::test]
async fn project_register_accepts_a_valid_github_repository_url() {
    let state = test_state("secret");
    let app = build_router(state);
    let dir = tempfile::tempdir().unwrap();

    let res = app
        .oneshot(req(
            "POST",
            "/v1/projects",
            "secret",
            json!({ "slug": "lumard", "name": "Lumard", "path": dir.path().to_str().unwrap(), "repositoryUrl": "https://github.com/example/lumard" }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let created = body_json(res).await;
    assert_eq!(
        created["repositoryUrl"],
        "https://github.com/example/lumard"
    );
}

#[tokio::test]
async fn project_register_rejects_a_non_github_repository_url() {
    let state = test_state("secret");
    let app = build_router(state);
    let dir = tempfile::tempdir().unwrap();

    let res = app
        .oneshot(req(
            "POST",
            "/v1/projects",
            "secret",
            json!({ "slug": "lumard", "name": "Lumard", "path": dir.path().to_str().unwrap(), "repositoryUrl": "https://gitlab.com/example/lumard" }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn project_register_rejects_duplicate_slug() {
    let state = test_state("secret");
    let app = build_router(state);
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();

    let first = app
        .clone()
        .oneshot(req(
            "POST",
            "/v1/projects",
            "secret",
            json!({ "slug": "dup", "name": "A", "path": dir_a.path().to_str().unwrap() }),
        ))
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::CREATED);

    let second = app
        .oneshot(req(
            "POST",
            "/v1/projects",
            "secret",
            json!({ "slug": "dup", "name": "B", "path": dir_b.path().to_str().unwrap() }),
        ))
        .await
        .unwrap();
    assert_eq!(second.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn context_file_upload_roundtrip() {
    let state = test_state("secret");
    let app = build_router(state);
    let dir = tempfile::tempdir().unwrap();

    let project = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                "/v1/projects",
                "secret",
                json!({ "slug": "ctx-proj", "name": "Ctx", "path": dir.path().to_str().unwrap() }),
            ))
            .await
            .unwrap(),
    )
    .await;
    let project_id = project["id"].as_str().unwrap().to_string();

    let upload_res = app
        .clone()
        .oneshot(req(
            "POST",
            &format!("/v1/projects/{project_id}/context-files"),
            "secret",
            json!({ "fileName": "AGENTS.md", "content": "# contexto" }),
        ))
        .await
        .unwrap();
    assert_eq!(upload_res.status(), StatusCode::CREATED);
    let file = body_json(upload_res).await;
    assert_eq!(file["fileName"], "AGENTS.md");

    let list = body_json(
        app.oneshot(get_req(
            &format!("/v1/projects/{project_id}/context-files"),
            "secret",
        ))
        .await
        .unwrap(),
    )
    .await;
    assert_eq!(list.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn settings_roundtrip() {
    let state = test_state("secret");
    let app = build_router(state);

    let initial = body_json(
        app.clone()
            .oneshot(get_req("/v1/settings", "secret"))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(initial["preferences"]["defaultMode"], "auto");

    let updated = body_json(
        app.clone().oneshot(req("PATCH", "/v1/settings", "secret", json!({ "defaultMode": "fast", "voiceReplies": true, "localControl": false, "systemNotifications": true })))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(updated["preferences"]["defaultMode"], "fast");
    assert_eq!(updated["preferences"]["voiceReplies"], true);
    assert_eq!(updated["preferences"]["theme"], "system");
    assert_eq!(updated["preferences"]["language"], "pt-BR");

    let themed = body_json(
        app.clone()
            .oneshot(req(
                "PATCH",
                "/v1/settings",
                "secret",
                json!({ "defaultMode": "fast", "voiceReplies": true, "theme": "dark", "language": "pt-BR" }),
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(themed["preferences"]["theme"], "dark");

    let stored = body_json(
        app.clone()
            .oneshot(get_req("/v1/settings", "secret"))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(stored["preferences"]["theme"], "dark");
}

#[tokio::test]
async fn project_repos_discover_register_and_reject_outside_paths() {
    let state = test_state("secret");
    let app = build_router(state);
    let root = tempfile::tempdir().unwrap();
    let api = root.path().join("api");
    let web = root.path().join("web");
    std::fs::create_dir_all(api.join(".git")).unwrap();
    std::fs::create_dir_all(web.join(".git")).unwrap();
    std::fs::create_dir_all(root.path().join("docs")).unwrap();
    let outside = tempfile::tempdir().unwrap();

    let created = body_json(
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
    let id = created["id"].as_str().unwrap().to_string();

    let discovered = body_json(
        app.clone()
            .oneshot(get_req(
                &format!("/v1/projects/{id}/repos/discover"),
                "secret",
            ))
            .await
            .unwrap(),
    )
    .await;
    let names: Vec<&str> = discovered
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["api", "web"]);

    let res = app
        .clone()
        .oneshot(req(
            "POST",
            &format!("/v1/projects/{id}/repos"),
            "secret",
            json!({ "name": "api", "path": api.to_str().unwrap() }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let repo = body_json(res).await;

    let dup = app
        .clone()
        .oneshot(req(
            "POST",
            &format!("/v1/projects/{id}/repos"),
            "secret",
            json!({ "name": "api2", "path": api.to_str().unwrap() }),
        ))
        .await
        .unwrap();
    assert_eq!(dup.status(), StatusCode::CONFLICT);

    let escaped = app
        .clone()
        .oneshot(req(
            "POST",
            &format!("/v1/projects/{id}/repos"),
            "secret",
            json!({ "name": "x", "path": outside.path().to_str().unwrap() }),
        ))
        .await
        .unwrap();
    assert_eq!(escaped.status(), StatusCode::BAD_REQUEST);

    let after = body_json(
        app.clone()
            .oneshot(get_req(
                &format!("/v1/projects/{id}/repos/discover"),
                "secret",
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(after[0]["alreadyRegistered"], true);
    assert_eq!(after[1]["alreadyRegistered"], false);

    let repo_id = repo["id"].as_str().unwrap();
    let removed = app
        .oneshot(req(
            "DELETE",
            &format!("/v1/projects/{id}/repos/{repo_id}"),
            "secret",
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn git_workspace_needs_local_control_and_commits_in_a_registered_repo() {
    let state = test_state("secret");
    let app = build_router(state);
    let root = tempfile::tempdir().unwrap();
    let repo = root.path().join("api");
    std::fs::create_dir_all(&repo).unwrap();
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec!["config", "user.email", "t@t.dev"],
        vec!["config", "user.name", "t"],
        vec!["config", "commit.gpgsign", "false"],
    ] {
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(&args)
            .status()
            .unwrap();
        assert!(status.success());
    }
    std::fs::write(repo.join("a.txt"), "one\n").unwrap();

    let created = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                "/v1/projects",
                "secret",
                json!({ "slug": "gitp", "name": "Git", "path": root.path().to_str().unwrap() }),
            ))
            .await
            .unwrap(),
    )
    .await;
    let id = created["id"].as_str().unwrap().to_string();
    let res = app
        .clone()
        .oneshot(req(
            "POST",
            &format!("/v1/projects/{id}/repos"),
            "secret",
            json!({ "name": "api", "path": repo.to_str().unwrap() }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);

    let blocked = app
        .clone()
        .oneshot(get_req(
            &format!("/v1/projects/{id}/git/status?repo=api"),
            "secret",
        ))
        .await
        .unwrap();
    assert_eq!(blocked.status(), StatusCode::FORBIDDEN);

    let enabled = app
        .clone()
        .oneshot(req("PATCH", "/v1/settings", "secret", json!({ "defaultMode": "auto", "voiceReplies": false, "localControl": true, "systemNotifications": false })))
        .await
        .unwrap();
    assert_eq!(enabled.status(), StatusCode::OK);

    let status = body_json(
        app.clone()
            .oneshot(get_req(
                &format!("/v1/projects/{id}/git/status?repo=api"),
                "secret",
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status["files"][0]["path"], "a.txt");
    assert_eq!(status["files"][0]["untracked"], true);

    let staged = app
        .clone()
        .oneshot(req(
            "POST",
            &format!("/v1/projects/{id}/git/stage"),
            "secret",
            json!({ "repo": "api", "paths": ["a.txt"] }),
        ))
        .await
        .unwrap();
    assert_eq!(staged.status(), StatusCode::OK);

    let escape = app
        .clone()
        .oneshot(req(
            "POST",
            &format!("/v1/projects/{id}/git/stage"),
            "secret",
            json!({ "repo": "api", "paths": ["../x"] }),
        ))
        .await
        .unwrap();
    assert_eq!(escape.status(), StatusCode::BAD_REQUEST);

    let committed = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                &format!("/v1/projects/{id}/git/commit"),
                "secret",
                json!({ "repo": "api", "message": "feat: add a" }),
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(committed["summary"], "feat: add a");

    let unknown = app
        .oneshot(get_req(
            &format!("/v1/projects/{id}/git/status?repo=nope"),
            "secret",
        ))
        .await
        .unwrap();
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn git_sync_routes_demand_confirmation_and_never_force() {
    let state = test_state("secret");
    let app = build_router(state);
    let root = tempfile::tempdir().unwrap();
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec!["config", "user.email", "t@t.dev"],
        vec!["config", "user.name", "t"],
        vec!["config", "commit.gpgsign", "false"],
        vec!["commit", "-q", "--allow-empty", "-m", "feat: seed"],
    ] {
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(root.path())
            .args(&args)
            .status()
            .unwrap();
        assert!(status.success());
    }
    let created = body_json(
        app.clone()
            .oneshot(req(
                "POST",
                "/v1/projects",
                "secret",
                json!({ "slug": "gits", "name": "GitS", "path": root.path().to_str().unwrap() }),
            ))
            .await
            .unwrap(),
    )
    .await;
    let id = created["id"].as_str().unwrap().to_string();
    let enabled = app
        .clone()
        .oneshot(req("PATCH", "/v1/settings", "secret", json!({ "defaultMode": "auto", "voiceReplies": false, "localControl": true, "systemNotifications": false })))
        .await
        .unwrap();
    assert_eq!(enabled.status(), StatusCode::OK);

    for action in ["push", "pull"] {
        let missing = body_json(
            app.clone()
                .oneshot(req(
                    "POST",
                    &format!("/v1/projects/{id}/git/{action}"),
                    "secret",
                    json!({}),
                ))
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(missing["code"], "CONFIRMATION_REQUIRED");
    }
    let no_remote = app
        .clone()
        .oneshot(req(
            "POST",
            &format!("/v1/projects/{id}/git/push"),
            "secret",
            json!({ "confirm": true }),
        ))
        .await
        .unwrap();
    assert_eq!(no_remote.status(), StatusCode::BAD_REQUEST);

    let log = body_json(
        app.clone()
            .oneshot(get_req(
                &format!("/v1/projects/{id}/git/log?limit=5"),
                "secret",
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(log["entries"][0]["subject"], "feat: seed");

    let made = app
        .clone()
        .oneshot(req(
            "POST",
            &format!("/v1/projects/{id}/git/branch"),
            "secret",
            json!({ "name": "feat/x" }),
        ))
        .await
        .unwrap();
    assert_eq!(made.status(), StatusCode::OK);
    let bad = app
        .clone()
        .oneshot(req(
            "POST",
            &format!("/v1/projects/{id}/git/switch"),
            "secret",
            json!({ "name": "--detach" }),
        ))
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    let branches = body_json(
        app.oneshot(get_req(
            &format!("/v1/projects/{id}/git/branches"),
            "secret",
        ))
        .await
        .unwrap(),
    )
    .await;
    assert!(branches["branches"]
        .as_array()
        .unwrap()
        .iter()
        .any(|b| b["name"] == "feat/x" && b["current"] == true));
}
