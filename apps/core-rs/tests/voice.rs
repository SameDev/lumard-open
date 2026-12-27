use axum::body::Body;
use axum::http::{Request, StatusCode};
use lumard_core::server::build_router;
use lumard_core::tools::project_resume::ProjectResumeTool;
use lumard_core::tools::ToolServices;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;

mod common;
use common::{test_state, test_state_with};

fn resume_state() -> Arc<lumard_core::server::AppState> {
    test_state_with("secret", |tools, db, _, _| {
        tools.register(Arc::new(ProjectResumeTool {
            services: Arc::new(ToolServices {
                db: db.clone(),
                data_dir: PathBuf::new(),
            }),
        }));
    })
}

fn request(uri: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(uri)
        .header("authorization", "Bearer secret")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

#[tokio::test]
async fn voice_state_broadcasts_known_states_only() {
    let state = test_state("secret");
    let mut events = state.bus.subscribe();
    let app = build_router(state);

    let accepted = app
        .clone()
        .oneshot(request("/v1/voice/state", json!({ "state": "listening" })))
        .await
        .unwrap();
    assert_eq!(accepted.status(), StatusCode::NO_CONTENT);
    let event = events.recv().await.unwrap();
    assert_eq!(event.kind, "voice.state");
    assert_eq!(event.payload["state"], "listening");
    assert!(event.payload["caption"].is_null());

    let captioned = app
        .clone()
        .oneshot(request(
            "/v1/voice/state",
            json!({ "state": "thinking", "caption": "Você: toca aí Back in Black" }),
        ))
        .await
        .unwrap();
    assert_eq!(captioned.status(), StatusCode::NO_CONTENT);
    let event = events.recv().await.unwrap();
    assert_eq!(event.payload["caption"], "Você: toca aí Back in Black");

    let rejected = app
        .oneshot(request("/v1/voice/state", json!({ "state": "dancing" })))
        .await
        .unwrap();
    assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn voice_turn_rejects_empty_text() {
    let state = test_state("secret");
    let app = build_router(state.clone());
    let response = app
        .oneshot(request("/v1/voice/turn", json!({ "text": "   " })))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let conn = state.db.lock().unwrap();
    let messages: i64 = conn
        .query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))
        .unwrap();
    let calls: i64 = conn
        .query_row("SELECT COUNT(*) FROM tool_calls", [], |r| r.get(0))
        .unwrap();
    assert_eq!((messages, calls), (0, 0));
}

#[tokio::test]
async fn voice_resume_without_records_does_not_invent_context() {
    let app = build_router(resume_state());
    let response = json_body(
        app.oneshot(request("/v1/voice/turn", json!({ "text": "Onde parei?" })))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(response["completed"], true);
    assert_eq!(response["reply"], "Nenhum projeto encontrado.");
}

#[tokio::test]
async fn voice_resume_does_not_reuse_a_step_from_an_older_focus_session() {
    let state = resume_state();
    {
        let conn = state.db.lock().unwrap();
        conn.execute("INSERT INTO projects (id, slug, name, path, created_at, updated_at) VALUES ('p', 'projeto', 'Projeto', '/tmp/projeto', '2026-10-20T08:00:00Z', '2026-10-20T10:00:00Z')", []).unwrap();
        conn.execute_batch("INSERT INTO focus_sessions (id, goal, project_id, preset, focus_minutes, short_break_minutes, long_break_minutes, cycles_total, cycle, state, started_at, ended_at, outcome, next_step, created_at, updated_at) VALUES ('old', 'Planejar', 'p', 'deep', 25, 5, 15, 1, 1, 'ended', '2026-10-20T08:00:00Z', '2026-10-20T09:00:00Z', 'partial', 'Revisar tela', '2026-10-20T08:00:00Z', '2026-10-20T09:00:00Z'), ('new', 'Retomar', 'p', 'deep', 25, 5, 15, 1, 1, 'ended', '2026-10-20T09:30:00Z', '2026-10-20T10:00:00Z', 'completed', NULL, '2026-10-20T09:30:00Z', '2026-10-20T10:00:00Z');").unwrap();
    }
    let app = build_router(state);
    let response = json_body(
        app.oneshot(request(
            "/v1/voice/turn",
            json!({ "text": "Onde parei no projeto Projeto?" }),
        ))
        .await
        .unwrap(),
    )
    .await;
    let reply = response["reply"].as_str().unwrap();
    assert!(
        reply.contains("ainda não há um próximo passo registrado"),
        "{reply}"
    );
    assert!(!reply.contains("Revisar tela"), "{reply}");
}

#[tokio::test]
async fn voice_resume_names_sources_dates_and_newer_git_activity() {
    let state = resume_state();
    {
        let conn = state.db.lock().unwrap();
        conn.execute_batch("INSERT INTO projects (id, slug, name, path, created_at, updated_at) VALUES ('p', 'projeto', 'Projeto', '/tmp/projeto', '2026-10-20T08:00:00Z', '2026-10-20T10:00:00Z');
            INSERT INTO sessions (id, title, channel, project_id, status, started_at, created_at, updated_at) VALUES ('s', 'Planejamento', 'desktop', 'p', 'active', '2026-10-20T08:00:00Z', '2026-10-20T08:00:00Z', '2026-10-20T09:00:00Z');
            INSERT INTO memories (id, category, title, content, source_session_id, created_at, updated_at) VALUES ('m', 'decision', 'Priorizar retomada', 'Começar pela retomada', 's', '2026-10-20T08:30:00Z', '2026-10-20T08:30:00Z');
            INSERT INTO focus_sessions (id, goal, project_id, preset, focus_minutes, short_break_minutes, long_break_minutes, cycles_total, cycle, state, started_at, ended_at, outcome, next_step, created_at, updated_at) VALUES ('f', 'Planejar', 'p', 'deep', 25, 5, 15, 1, 1, 'ended', '2026-10-20T08:00:00Z', '2026-10-20T09:00:00Z', 'partial', 'Revisar fluxo de voz', '2026-10-20T08:00:00Z', '2026-10-20T09:00:00Z');
            INSERT INTO events (id, type, severity, payload_json, created_at) VALUES ('e', 'project.commit_created', 'info', '{\"projectId\":\"p\"}', '2026-10-20T10:00:00Z');
            INSERT INTO events (id, type, severity, payload_json, created_at) VALUES ('e2', 'project.file_changed', 'info', '{\"projectId\":\"p\"}', '2026-10-20T11:00:00Z');").unwrap();
    }
    let app = build_router(state);
    let response = json_body(
        app.oneshot(request(
            "/v1/voice/turn",
            json!({ "text": "Onde parei no projeto Projeto?" }),
        ))
        .await
        .unwrap(),
    )
    .await;
    let reply = response["reply"].as_str().unwrap();
    assert!(reply.contains("Priorizar retomada"), "{reply}");
    assert!(reply.contains("Revisar fluxo de voz"), "{reply}");
    assert!(reply.contains("memória em 20/10/2026"), "{reply}");
    assert!(reply.contains("sessão de foco em 20/10/2026"), "{reply}");
    assert!(
        reply.contains("commit em 20/10/2026 após a última conversa"),
        "{reply}"
    );
    assert!(
        reply.contains("não confirma que a tarefa foi concluída"),
        "{reply}"
    );
}

#[tokio::test]
async fn voice_routes_require_the_token() {
    let app = build_router(test_state("secret"));
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/voice/state")
                .header("content-type", "application/json")
                .body(Body::from(json!({ "state": "idle" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

async fn json_body(response: axum::response::Response) -> Value {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn voice_confirms_the_latest_pending_write_action() {
    let app = build_router(test_state("secret"));
    let pending = app
        .clone()
        .oneshot(request(
            "/v1/tools/test.fake_write/request-confirmation",
            json!({ "input": {}, "description": "Ação de teste" }),
        ))
        .await
        .unwrap();
    assert!(pending.status().is_success());

    let reply = json_body(
        app.clone()
            .oneshot(request(
                "/v1/voice/turn",
                json!({ "text": "Lumard, confirma" }),
            ))
            .await
            .unwrap(),
    )
    .await;
    assert!(
        reply["reply"].as_str().unwrap().starts_with("Feito"),
        "{reply}"
    );

    let nothing_left = json_body(
        app.oneshot(request("/v1/voice/turn", json!({ "text": "confirma" })))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(
        nothing_left["reply"],
        "Não há nenhuma ação esperando confirmação agora."
    );
}

#[tokio::test]
async fn voice_commands_reach_the_ear_over_the_bus() {
    let state = test_state("secret");
    let mut events = state.bus.subscribe();
    let app = build_router(state);
    let accepted = app
        .clone()
        .oneshot(request("/v1/voice/command", json!({ "command": "mute" })))
        .await
        .unwrap();
    assert_eq!(accepted.status(), StatusCode::NO_CONTENT);
    let event = events.recv().await.unwrap();
    assert_eq!(event.kind, "voice.command");
    assert_eq!(event.payload["command"], "mute");
    let rejected = app
        .oneshot(request(
            "/v1/voice/command",
            json!({ "command": "explode" }),
        ))
        .await
        .unwrap();
    assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn today_panel_works_without_integrations() {
    let app = build_router(test_state("secret"));
    let today = json_body(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/today")
                    .header("authorization", "Bearer secret")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert!(today["confirmations"].is_array());
    let bad_media = app
        .oneshot(request("/v1/media/explode", json!({})))
        .await
        .unwrap();
    assert_eq!(bad_media.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_spoken_reminder_is_saved_listed_and_can_be_cancelled() {
    let app = build_router(test_state("secret"));
    let reply = json_body(
        app.clone()
            .oneshot(request(
                "/v1/voice/turn",
                json!({ "text": "Lumard, me lembra daqui a 20 minutos de tirar a comida do forno" }),
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(
        reply["reply"],
        "Combinado, te lembro daqui a 20 minutos: tirar a comida do forno."
    );

    let get_today = || {
        Request::builder()
            .uri("/v1/today")
            .header("authorization", "Bearer secret")
            .body(Body::empty())
            .unwrap()
    };
    let today = json_body(app.clone().oneshot(get_today()).await.unwrap()).await;
    let reminders = today["reminders"].as_array().unwrap();
    assert_eq!(reminders.len(), 1);
    assert_eq!(reminders[0]["text"], "tirar a comida do forno");
    let id = reminders[0]["id"].as_str().unwrap().to_string();

    let cancel = |id: &str| {
        Request::builder()
            .method("DELETE")
            .uri(format!("/v1/reminders/{id}"))
            .header("authorization", "Bearer secret")
            .body(Body::empty())
            .unwrap()
    };
    assert_eq!(
        app.clone().oneshot(cancel(&id)).await.unwrap().status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        app.clone().oneshot(cancel(&id)).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    let after = json_body(app.oneshot(get_today()).await.unwrap()).await;
    assert_eq!(after["reminders"], json!([]));
}

#[tokio::test]
async fn a_pasted_list_becomes_one_memory() {
    let app = build_router(test_state("secret"));
    let reply = json_body(
        app.oneshot(request(
            "/v1/voice/turn",
            json!({ "text": "anota pra mim:\nA\nPuxada 3x12\nSupino 3x12\nessas são minhas listas de treino" }),
        ))
        .await
        .unwrap(),
    )
    .await;
    assert!(
        reply["reply"].as_str().unwrap().starts_with("Anotado, "),
        "{reply}"
    );
}

#[tokio::test]
async fn voice_resume_asks_about_conflicting_records_without_changing_them() {
    for (outcome, step, task_status) in [
        ("partial", "Revisar tela", "completed"),
        ("completed", "", "open"),
    ] {
        let state = resume_state();
        {
            let conn = state.db.lock().unwrap();
            conn.execute("INSERT INTO projects (id,slug,name,path,created_at,updated_at) VALUES ('p','projeto','Projeto','/tmp/projeto','2026-10-20','2026-10-20')", []).unwrap();
            conn.execute("INSERT INTO focus_sessions (id,goal,project_id,preset,focus_minutes,short_break_minutes,long_break_minutes,cycles_total,cycle,state,started_at,ended_at,outcome,next_step,created_at,updated_at) VALUES ('f','Revisar tela','p','deep',25,5,15,1,1,'ended','2026-10-20T08:00:00Z','2026-10-20T09:00:00Z',?1,?2,'2026-10-20T08:00:00Z','2026-10-20T09:00:00Z')", rusqlite::params![outcome, step]).unwrap();
            conn.execute("INSERT INTO tasks (id,title,status,priority,project_id,created_at,updated_at) VALUES ('t','Revisar tela',?1,'normal','p','2026-10-21T09:00:00Z','2026-10-21T09:00:00Z')", [task_status]).unwrap();
        }
        let response = json_body(
            build_router(state.clone())
                .oneshot(request(
                    "/v1/voice/turn",
                    json!({"text":"Onde parei no projeto Projeto?"}),
                ))
                .await
                .unwrap(),
        )
        .await;
        let reply = response["reply"].as_str().unwrap();
        assert!(
            reply.contains("20/10/2026") && reply.contains("21/10/2026"),
            "{reply}"
        );
        assert!(
            reply.ends_with('?') && !reply.contains("o próximo passo é"),
            "{reply}"
        );
        let conn = state.db.lock().unwrap();
        let status: String = conn
            .query_row("SELECT status FROM tasks WHERE id='t'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(status, task_status);
        conn.execute("UPDATE tasks SET title='Revisar outra tela'", [])
            .unwrap();
        let snapshot = lumard_core::project_resume::snapshot(&conn, Some("p"))
            .unwrap()
            .unwrap();
        assert_eq!(snapshot["conflicts"], json!([]));
    }
}
