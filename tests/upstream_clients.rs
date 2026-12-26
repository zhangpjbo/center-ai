mod common;
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::get,
};
use common::Harness;
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[tokio::test]
async fn client_releases_use_real_http_validate_payloads_and_require_admin_csrf() {
    async fn release(
        State(mode): State<Arc<AtomicUsize>>,
        Path(id): Path<String>,
    ) -> axum::response::Response {
        match mode.load(Ordering::SeqCst) {
            1 => return (StatusCode::TOO_MANY_REQUESTS, "provider limited").into_response(),
            2 => return Json(json!({"version":"1.2\r\nInjected: yes"})).into_response(),
            3 => return (StatusCode::FOUND, [("location", "/versions/codex")]).into_response(),
            4 => return "x".repeat(2 * 1024 * 1024 + 1).into_response(),
            _ => {}
        }
        Json(match id.as_str() {
            "openai-sdk" => json!({"info":{"version":"9.8.7"}}),
            "curl" => json!({"tag_name":"curl-9_8_7"}),
            _ => json!({"version":"9.8.7"}),
        })
        .into_response()
    }
    let mut h = Harness::new().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let mode = Arc::new(AtomicUsize::new(0));
    let router = Router::new()
        .route("/versions/{id}", get(release))
        .with_state(mode.clone());
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    Arc::make_mut(&mut h.state.config).client_version_base_url =
        Some(format!("http://{address}/versions"));
    h.router = center_ai::router(h.state.clone());
    let (cookie, csrf, _) = h
        .login("admin@example.test", "test-admin-password-123")
        .await;
    h.user("release-viewer", 0).await;
    let (viewer, viewer_csrf, _) = h
        .login("release-viewer@example.test", "ordinary-user-password-123")
        .await;
    let path = "/api/upstream-clients/codex/latest";
    for (who, token, expected) in [
        (None, None, StatusCode::UNAUTHORIZED),
        (Some(cookie.as_str()), None, StatusCode::FORBIDDEN),
        (
            Some(viewer.as_str()),
            Some(viewer_csrf.as_str()),
            StatusCode::FORBIDDEN,
        ),
    ] {
        assert_eq!(
            h.request("POST", path, json!({}), who, token).await.0,
            expected
        );
    }
    for (id, ua) in [
        ("claude-code", "claude-cli/9.8.7 (external, cli)"),
        ("codex", "codex-cli/9.8.7"),
        ("cursor", "cursor/9.8.7"),
        ("gemini-cli", "GeminiCLI/9.8.7"),
        ("openai-sdk", "openai-python/9.8.7"),
        ("curl", "curl/9.8.7"),
    ] {
        let (status, value, _) = h
            .request(
                "POST",
                &format!("/api/upstream-clients/{id}/latest"),
                json!({}),
                Some(&cookie),
                Some(&csrf),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(value["version"], "9.8.7");
        assert_eq!(value["user_agent"], ua);
        assert_eq!(value["selection"], format!("{id}@9.8.7"));
        assert!(value["checked_at"].is_string());
    }
    assert_eq!(
        h.request(
            "POST",
            "/api/upstream-clients/unknown/latest",
            json!({}),
            Some(&cookie),
            Some(&csrf)
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    for bad in 1..=4 {
        mode.store(bad, Ordering::SeqCst);
        let (status, value, _) = h
            .request("POST", path, json!({}), Some(&cookie), Some(&csrf))
            .await;
        assert_eq!(status, StatusCode::BAD_GATEWAY, "{value}");
        assert!(value.get("version").is_none());
    }
    task.abort();
    let _ = task.await;
    h.finish().await;
}

#[tokio::test]
async fn versioned_and_custom_clients_round_trip_and_stay_admin_only() {
    let h = Harness::new().await;
    let (cookie, csrf, _) = h
        .login("admin@example.test", "test-admin-password-123")
        .await;
    h.user("client-viewer", 0).await;
    let (viewer, _, _) = h
        .login("client-viewer@example.test", "ordinary-user-password-123")
        .await;
    let (status,channel,_)=h.request("POST","/api/channels",json!({"name":"versioned","protocol":"openai","base_url":"https://example.test","keys":["test-secret-versions"]}),Some(&cookie),Some(&csrf)).await;
    assert_eq!(status, StatusCode::OK, "{channel}");
    let channel_path = format!("/api/channels/{}", channel["item"]["id"].as_str().unwrap());
    let (status,value,_)=h.request("POST","/api/models",json!({"name":"versioned-model","prices":{"input":1,"output":1,"cache_read":0,"cache_write":0}}),Some(&cookie),Some(&csrf)).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    for path in [&channel_path, "/api/models/versioned-model"] {
        for selection in [
            "codex@9.8.7",
            "claude-code@2.99.0-beta.1",
            "custom:My App/3.2 (Linux)",
            "curl",
            "",
        ] {
            let (status, value, _) = h
                .request(
                    "PATCH",
                    path,
                    json!({"config":{"upstream_client":selection}}),
                    Some(&cookie),
                    Some(&csrf),
                )
                .await;
            assert_eq!(status, StatusCode::OK, "{value}");
            assert_eq!(
                value["item"]["config"]["upstream_client"],
                if selection.is_empty() {
                    Value::Null
                } else {
                    json!(selection)
                }
            );
        }
        for selection in [
            "codex@latest",
            "codex@",
            "custom:",
            "custom:secret\r\nx-key: x",
            "custom:bad\tua",
            "custom:你好",
        ] {
            assert_eq!(
                h.request(
                    "PATCH",
                    path,
                    json!({"config":{"upstream_client":selection}}),
                    Some(&cookie),
                    Some(&csrf)
                )
                .await
                .0,
                StatusCode::BAD_REQUEST
            );
        }
    }
    h.request(
        "PATCH",
        "/api/models/versioned-model",
        json!({"config":{"upstream_client":"custom:Internal Client/1"}}),
        Some(&cookie),
        Some(&csrf),
    )
    .await;
    let (status, models, _) = h
        .request("GET", "/api/models", Value::Null, Some(&viewer), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!models.to_string().contains("Internal Client"));
    h.finish().await;
}
