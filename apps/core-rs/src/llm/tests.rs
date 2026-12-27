use super::images::*;
use super::messages::*;
use super::policy::*;
use super::streaming::*;
use super::*;
use base64::Engine as _;
use serde_json::json;

#[test]
fn select_ignores_a_stale_configured_default_not_in_the_live_catalog() {
    let router = LlmRouter::new(Config {
        anthropic_api_key: "key".to_string(),
        anthropic_model: "claude-2-does-not-exist-anymore".to_string(),
        ..Config::test_default()
    });
    router.store_models(
        "anthropic",
        vec![
            "claude-3-5-sonnet-latest".to_string(),
            "claude-3-opus-latest".to_string(),
        ],
    );

    let selection = router
        .select(LlmMode::Auto, Some("anthropic"), None)
        .expect("expected a selection");

    assert_eq!(selection.model, "claude-3-5-sonnet-latest");
}

#[test]
fn select_honors_the_configured_default_when_the_live_catalog_has_it() {
    let router = LlmRouter::new(Config {
        anthropic_api_key: "key".to_string(),
        anthropic_model: "claude-3-opus-latest".to_string(),
        ..Config::test_default()
    });
    router.store_models(
        "anthropic",
        vec![
            "claude-3-5-sonnet-latest".to_string(),
            "claude-3-opus-latest".to_string(),
        ],
    );

    let selection = router
        .select(LlmMode::Auto, Some("anthropic"), None)
        .expect("expected a selection");

    assert_eq!(selection.model, "claude-3-opus-latest");
}

#[test]
fn select_falls_back_when_the_live_catalog_is_confirmed_empty() {
    let router = LlmRouter::new(Config {
        anthropic_api_key: "key".to_string(),
        anthropic_model: "claude-3-opus-latest".to_string(),
        ollama_model: "qwen3:8b".to_string(),
        ..Config::test_default()
    });
    // A successful refresh that found nothing is a confirmed empty
    // catalog, distinct from "never refreshed" (no cache entry at all).
    router.store_models("anthropic", vec![]);

    let selection = router
        .select(LlmMode::Auto, Some("anthropic"), None)
        .expect("expected the ollama fallback");

    assert_eq!(selection.id, "ollama");
}

#[test]
fn list_reports_configured_with_no_models_when_discovery_found_nothing_yet() {
    let router = LlmRouter::new(Config {
        openai_api_key: "key".to_string(),
        openai_model: "gpt-4.1-mini".to_string(),
        ..Config::test_default()
    });

    let openai = router
        .list()
        .into_iter()
        .find(|provider| provider.id == "openai")
        .expect("openai provider entry");

    assert!(openai.configured);
    assert!(openai.models.is_empty());
}

#[test]
fn list_reflects_the_live_catalog_once_discovered() {
    let router = LlmRouter::new(Config {
        openai_api_key: "key".to_string(),
        openai_model: "gpt-4.1-mini".to_string(),
        ..Config::test_default()
    });
    router.store_models(
        "openai",
        vec!["gpt-4.1".to_string(), "gpt-4.1-mini".to_string()],
    );

    let openai = router
        .list()
        .into_iter()
        .find(|provider| provider.id == "openai")
        .expect("openai provider entry");

    assert_eq!(
        openai.models,
        vec!["gpt-4.1".to_string(), "gpt-4.1-mini".to_string()]
    );
}

#[test]
fn is_retryable_flags_rate_limits_and_server_errors() {
    assert!(is_retryable(&LlmError::Http(
        "OpenAI".into(),
        reqwest::StatusCode::TOO_MANY_REQUESTS
    )));
    assert!(is_retryable(&LlmError::Http(
        "OpenAI".into(),
        reqwest::StatusCode::SERVICE_UNAVAILABLE
    )));
}

#[test]
fn is_retryable_rejects_client_errors_and_unparseable_responses() {
    assert!(!is_retryable(&LlmError::Http(
        "OpenAI".into(),
        reqwest::StatusCode::UNAUTHORIZED
    )));
    assert!(!is_retryable(&LlmError::Http(
        "OpenAI".into(),
        reqwest::StatusCode::BAD_REQUEST
    )));
    assert!(!is_retryable(&LlmError::InvalidResponse("OpenAI".into())));
    assert!(is_retryable(&LlmError::InvalidResponse(
        "Gemini (finishReason MALFORMED_FUNCTION_CALL)".into()
    )));
    assert!(!is_retryable(&LlmError::Message("desconhecido".into())));
}

#[test]
fn fallback_order_never_leaves_private_mode() {
    assert!(fallback_order(LlmMode::Private).is_empty());
}

#[test]
fn fallback_order_prefers_openai_for_fast_and_think() {
    assert_eq!(fallback_order(LlmMode::Fast).first(), Some(&"openai"));
    assert_eq!(fallback_order(LlmMode::Think).first(), Some(&"openai"));
}

#[test]
fn fast_mode_prefers_hosted_models_over_local_ollama() {
    let order = fallback_order(LlmMode::Fast);
    let position = |id: &str| order.iter().position(|item| *item == id);
    assert!(position("gemini") < position("ollama"));
}

#[test]
fn pauses_providers_that_are_out_of_credit_or_unauthorized() {
    let out_of_credit = LlmError::Http(
        "OpenAI (You have no credits remaining.)".into(),
        reqwest::StatusCode::TOO_MANY_REQUESTS,
    );
    assert_eq!(cooldown_for(&out_of_credit), Some(Duration::from_secs(120)));
    let unauthorized = LlmError::Http("Gemini".into(), reqwest::StatusCode::UNAUTHORIZED);
    assert_eq!(cooldown_for(&unauthorized), Some(Duration::from_secs(900)));
    let bad_request = LlmError::Http("Gemini".into(), reqwest::StatusCode::BAD_REQUEST);
    assert_eq!(cooldown_for(&bad_request), None);
}

#[test]
fn disables_gemini_flash_thinking_only_in_fast_mode() {
    assert!(skips_gemini_thinking(LlmMode::Fast, "gemini-2.5-flash"));
    assert!(!skips_gemini_thinking(LlmMode::Auto, "gemini-2.5-flash"));
    assert!(!skips_gemini_thinking(LlmMode::Fast, "gemini-2.5-pro"));
}

#[test]
fn fast_mode_without_a_fast_model_uses_the_default_openai_model() {
    let router = LlmRouter::new(Config {
        openai_api_key: "test".to_string(),
        openai_model: "gpt-5.4-mini".to_string(),
        ..Config::test_default()
    });
    router.store_models(
        "openai",
        vec!["babbage-002".to_string(), "gpt-5.4-mini".to_string()],
    );
    let selection = router
        .candidate_for("openai", LlmMode::Fast, None)
        .expect("openai candidate");
    assert_eq!(selection.model, "gpt-5.4-mini");
}

#[test]
fn turns_reasoning_off_only_for_openai_luna_models() {
    assert!(needs_reasoning_off_for_tools("openai", "gpt-6-luna"));
    assert!(needs_reasoning_off_for_tools("openai", "gpt-5.6-luna"));
    assert!(!needs_reasoning_off_for_tools("openai", "gpt-5.4-mini"));
    assert!(!needs_reasoning_off_for_tools("ollama", "gpt-6-luna"));
}

#[test]
fn round_trips_dotted_tool_names_through_openai_safe_names() {
    let tool = LlmToolDefinition {
        name: "task.list".to_string(),
        description: String::new(),
        parameters: json!({}),
    };
    assert_eq!(openai_tool(&tool, true)["function"]["name"], "task__list");
    assert_eq!(openai_tool(&tool, false)["function"]["name"], "task.list");
    let calls = parse_openai_tool_calls(Some(&json!([{
        "id": "c1",
        "function": { "name": "task__list", "arguments": "{}" }
    }])));
    assert_eq!(calls[0].name, "task.list");
}

#[test]
fn cooling_down_expires() {
    let router = LlmRouter::new(Config::test_default());
    router
        .cooldowns
        .lock()
        .unwrap()
        .insert("openai".into(), Instant::now() + Duration::from_secs(60));
    router
        .cooldowns
        .lock()
        .unwrap()
        .insert("gemini".into(), Instant::now() - Duration::from_secs(1));
    assert!(router.cooling_down("openai"));
    assert!(!router.cooling_down("gemini"));
    assert!(!router.cooling_down("ollama"));
}

#[test]
fn auto_mode_keeps_the_local_model_as_the_last_resort() {
    assert_eq!(fallback_order(LlmMode::Auto).first(), Some(&"openai"));
    assert_eq!(fallback_order(LlmMode::Auto).last(), Some(&"ollama"));
}

#[test]
fn generate_falls_back_to_ollama_when_the_pinned_provider_has_no_key() {
    let router = LlmRouter::new(Config {
        ollama_model: "qwen3:8b".to_string(),
        ..Config::test_default()
    });

    // anthropic has no api key configured, so select() itself resolves
    // straight to select_fallback -> ollama; generate's own runtime
    // fallback loop never has to run, but this pins the contract that a
    // caller asking for an unconfigured provider in a non-Private mode
    // still gets a usable candidate back instead of an error.
    let selection = router
        .select(LlmMode::Auto, Some("anthropic"), None)
        .expect("expected the ollama fallback");
    assert_eq!(selection.id, "ollama");
}

#[test]
fn list_reports_not_configured_without_an_api_key_regardless_of_cache() {
    let router = LlmRouter::new(Config::test_default());
    router.store_models("gemini", vec!["gemini-1.5-pro".to_string()]);

    let gemini = router
        .list()
        .into_iter()
        .find(|provider| provider.id == "gemini")
        .expect("gemini provider entry");

    assert!(!gemini.configured);
}

fn selection() -> ProviderSelection {
    ProviderSelection {
        id: "openai".into(),
        name: "OpenAI".into(),
        model: "m".into(),
    }
}

#[test]
fn stream_accumulator_rebuilds_text_tool_calls_and_usage() {
    let mut accumulator = StreamAccumulator::default();
    let chunks = [
        json!({"choices":[{"delta":{"content":"Vou checar "}}]}),
        json!({"choices":[{"delta":{"content":"o ponto."}}]}),
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"task__list","arguments":"{\"da"}}]}}]}),
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"y\":1}"}}]}}]}),
        json!({"choices":[],"usage":{"prompt_tokens":120,"completion_tokens":18,"prompt_tokens_details":{"cached_tokens":96}}}),
    ];
    let deltas: Vec<String> = chunks
        .iter()
        .filter_map(|chunk| accumulator.apply(chunk))
        .collect();
    assert_eq!(deltas, vec!["Vou checar ", "o ponto."]);
    let result = accumulator.into_result(&selection());
    assert_eq!(result.text, "Vou checar o ponto.");
    assert_eq!(result.tool_calls.len(), 1);
    assert_eq!(result.tool_calls[0].id, "call_1");
    assert_eq!(result.tool_calls[0].arguments, json!({"day": 1}));
    assert_eq!(result.prompt_tokens, Some(120));
    assert_eq!(result.completion_tokens, Some(18));
    assert_eq!(result.cached_prompt_tokens, Some(96));
}

#[test]
fn stream_accumulator_keeps_reasoning_and_ignores_empty_calls() {
    let mut accumulator = StreamAccumulator::default();
    accumulator.apply(&json!({"choices":[{"delta":{"reasoning_content":"pensando "}}]}));
    accumulator.apply(&json!({"choices":[{"delta":{"reasoning_content":"mais","content":"Oi."}}]}));
    accumulator.apply(&json!({"choices":[{"delta":{"tool_calls":[{"index":1}]}}]}));
    let result = accumulator.into_result(&selection());
    assert_eq!(result.provider_data, Some(json!("pensando mais")));
    assert!(result.tool_calls.is_empty());
    assert_eq!(result.text, "Oi.");
}

#[test]
fn sse_payloads_survive_split_lines_and_split_characters() {
    let mut buffer: Vec<u8> = Vec::new();
    let full = "data: {\"a\":\"ç\"}\n\ndata: [DONE]\n".as_bytes().to_vec();
    let cut = full
        .iter()
        .position(|byte| *byte == 0xC3)
        .expect("multi-byte char")
        + 1;
    buffer.extend_from_slice(&full[..cut]);
    assert!(drain_sse_payloads(&mut buffer).is_empty());
    buffer.extend_from_slice(&full[cut..]);
    assert_eq!(
        drain_sse_payloads(&mut buffer),
        vec!["{\"a\":\"ç\"}", "[DONE]"]
    );
    assert!(buffer.is_empty());
}

#[test]
fn text_sink_remembers_that_it_spoke() {
    let sink = TextSink::new(|_| {});
    assert!(!sink.has_emitted());
    sink.emit("");
    assert!(!sink.has_emitted());
    sink.emit("Oi");
    assert!(sink.has_emitted());
}

#[test]
fn extract_svg_text_handles_data_url_and_raw_xml() {
    let raw_svg = "<svg width=\"100\" height=\"100\"><circle cx=\"50\" cy=\"50\" r=\"40\" fill=\"red\" /></svg>";
    let image_raw = LlmImage {
        mime_type: "image/svg+xml".to_string(),
        data: raw_svg.to_string(),
        file_name: Some("test.svg".to_string()),
    };
    assert_eq!(extract_svg_text(&image_raw), Some(raw_svg.to_string()));

    let b64 = base64::engine::general_purpose::STANDARD.encode(raw_svg.as_bytes());
    let image_b64 = LlmImage {
        mime_type: "image/svg+xml".to_string(),
        data: format!("data:image/svg+xml;base64,{b64}"),
        file_name: Some("test.svg".to_string()),
    };
    assert_eq!(extract_svg_text(&image_b64), Some(raw_svg.to_string()));

    let png_image = LlmImage {
        mime_type: "image/png".to_string(),
        data: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==".to_string(),
        file_name: Some("test.png".to_string()),
    };
    assert_eq!(extract_svg_text(&png_image), None);
}

#[test]
fn hoists_every_system_message_to_one_leading_message() {
    let messages = vec![
        LlmMessage::text("system", "A"),
        LlmMessage::text("user", "oi"),
        LlmMessage::text("system", "B"),
        LlmMessage::text("assistant", "olá"),
    ];
    let hoisted = hoist_system_messages(&messages);
    let roles: Vec<&str> = hoisted
        .iter()
        .map(|message| message.role.as_str())
        .collect();
    assert_eq!(roles, vec!["system", "user", "assistant"]);
    assert_eq!(hoisted[0].content, "A\n\nB");
}

#[test]
fn openai_messages_never_sends_svg_or_unsupported_mimes_as_image_url() {
    let raw_svg =
        "<svg width=\"50\" height=\"50\"><rect width=\"50\" height=\"50\" fill=\"blue\"/></svg>";
    let b64_svg = base64::engine::general_purpose::STANDARD.encode(raw_svg.as_bytes());
    let msg = LlmMessage {
        role: "user".to_string(),
        content: "Aqui está o mascote:".to_string(),
        images: vec![
            LlmImage {
                mime_type: "image/svg+xml".to_string(),
                data: format!("data:image/svg+xml;base64,{b64_svg}"),
                file_name: Some("mascote.svg".to_string()),
            },
            LlmImage {
                mime_type: "image/bmp".to_string(),
                data: "Qk06AAAAAAAAADYAAAAoAAAAAQAAAAEAAAABABgAAAAAAAQAAADEDgAAxA4AAAAAAAAAAAAA////AA==".to_string(),
                file_name: Some("outro.bmp".to_string()),
            },
            LlmImage {
                mime_type: "image/png".to_string(),
                data: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==".to_string(),
                file_name: Some("valido.png".to_string()),
            },
        ],
        tool_calls: Vec::new(),
        tool_call_id: None,
        tool_name: None,
        provider_call_id: None,
        provider_data: None,
    };

    let values = openai_messages(&[msg], false);
    assert_eq!(values.len(), 1);
    let content_parts = values[0]["content"]
        .as_array()
        .expect("content must be array");

    for part in content_parts {
        if part.get("type").and_then(Value::as_str) == Some("image_url") {
            let url = part["image_url"]["url"].as_str().expect("url string");
            assert!(
                !url.contains("image/svg+xml"),
                "OpenAI image_url must never contain image/svg+xml: {url}"
            );
            assert!(
                !url.contains("image/bmp"),
                "OpenAI image_url must never contain image/bmp: {url}"
            );
            assert!(
                url.starts_with("data:image/png")
                    || url.starts_with("data:image/jpeg")
                    || url.starts_with("data:image/webp")
                    || url.starts_with("data:image/gif"),
                "OpenAI image_url must have a supported format: {url}"
            );
        }
    }
}

#[test]
fn anthropic_messages_never_sends_svg_or_unsupported_media_types() {
    let raw_svg =
        "<svg width=\"50\" height=\"50\"><rect width=\"50\" height=\"50\" fill=\"blue\"/></svg>";
    let b64_svg = base64::engine::general_purpose::STANDARD.encode(raw_svg.as_bytes());
    let msg = LlmMessage {
        role: "user".to_string(),
        content: "Aqui está o mascote:".to_string(),
        images: vec![
            LlmImage {
                mime_type: "image/svg+xml".to_string(),
                data: format!("data:image/svg+xml;base64,{b64_svg}"),
                file_name: Some("mascote.svg".to_string()),
            },
            LlmImage {
                mime_type: "image/bmp".to_string(),
                data: "dummy".to_string(),
                file_name: Some("outro.bmp".to_string()),
            },
        ],
        tool_calls: Vec::new(),
        tool_call_id: None,
        tool_name: None,
        provider_call_id: None,
        provider_data: None,
    };

    let values = anthropic_messages(&[msg]);
    assert_eq!(values.len(), 1);
    let content_parts = values[0]["content"].as_array().expect("content array");

    for part in content_parts {
        if part.get("type").and_then(Value::as_str) == Some("image") {
            let media_type = part["source"]["media_type"].as_str().expect("media_type");
            assert_ne!(media_type, "image/svg+xml");
            assert_ne!(media_type, "image/bmp");
            assert!(matches!(
                media_type,
                "image/jpeg" | "image/png" | "image/gif" | "image/webp"
            ));
        }
    }
}

#[test]
fn gemini_messages_never_sends_svg_or_unsupported_mimes() {
    let raw_svg =
        "<svg width=\"50\" height=\"50\"><rect width=\"50\" height=\"50\" fill=\"blue\"/></svg>";
    let b64_svg = base64::engine::general_purpose::STANDARD.encode(raw_svg.as_bytes());
    let msg = LlmMessage {
        role: "user".to_string(),
        content: "Aqui está o mascote:".to_string(),
        images: vec![
            LlmImage {
                mime_type: "image/svg+xml".to_string(),
                data: format!("data:image/svg+xml;base64,{b64_svg}"),
                file_name: Some("mascote.svg".to_string()),
            },
            LlmImage {
                mime_type: "image/bmp".to_string(),
                data: "dummy".to_string(),
                file_name: Some("outro.bmp".to_string()),
            },
        ],
        tool_calls: Vec::new(),
        tool_call_id: None,
        tool_name: None,
        provider_call_id: None,
        provider_data: None,
    };

    let values = gemini_messages(&[msg]);
    assert_eq!(values.len(), 1);
    let parts = values[0]["parts"].as_array().expect("parts array");

    for part in parts {
        if let Some(inline) = part.get("inlineData") {
            let mime = inline["mimeType"].as_str().expect("mimeType");
            assert_ne!(mime, "image/svg+xml");
            assert_ne!(mime, "image/bmp");
            assert!(matches!(
                mime,
                "image/jpeg" | "image/png" | "image/webp" | "image/heic" | "image/heif"
            ));
        }
    }
}

#[test]
fn an_explicit_model_is_never_replaced_by_a_default_or_media_model() {
    let router = LlmRouter::new(Config {
        openai_api_key: "fake".into(),
        openai_model: "gpt-6-luna".into(),
        ..Config::test_default()
    });
    router.store_models("openai", vec!["gpt-6-luna".into(), "gpt-image-1".into()]);
    assert!(router
        .select(LlmMode::Auto, Some("openai"), Some("missing-model"))
        .is_err());
    assert!(router
        .select(LlmMode::Auto, Some("openai"), Some("gpt-image-1"))
        .is_err());
    assert_eq!(
        router
            .select(LlmMode::Auto, Some("openai"), Some("gpt-6-luna"))
            .unwrap()
            .model,
        "gpt-6-luna"
    );
}

#[tokio::test]
async fn gemini_catalog_reads_all_pages_and_omits_unwanted_specialties() {
    use axum::{extract::Query, routing::get, Json, Router};
    use std::collections::HashMap;
    let app = Router::new().route("/v1beta/models", get(|Query(query): Query<HashMap<String,String>>| async move {
        assert_eq!(query.get("pageSize").map(String::as_str), Some("1000"));
        Json(if query.contains_key("pageToken") {
            assert_eq!(query["pageToken"], "page-two");
            json!({"models":[{"name":"models/gemini-nano-banana-2.1"},{"name":"models/gemini-embedding-001"},{"name":"models/gemini-3.8-flash-tts"}]})
        } else {
            json!({"models":[{"name":"models/gemini-3.5-flash"}],"nextPageToken":"page-two"})
        })
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let router = LlmRouter::new(Config {
        gemini_api_key: "fake".into(),
        gemini_base_url: format!("http://{address}"),
        ..Config::test_default()
    });
    router.refresh_gemini().await;
    assert_eq!(
        router.cached_models("gemini").unwrap(),
        vec![
            "gemini-3.5-flash",
            "gemini-3.8-flash-tts",
            "gemini-nano-banana-2.1"
        ]
    );
    server.abort();
}
