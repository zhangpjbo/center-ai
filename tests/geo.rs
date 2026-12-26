mod common;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::get,
};
use common::Harness;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::sync::Semaphore;
use uuid::Uuid;

#[derive(Clone)]
struct GeoMock {
    hits: Arc<AtomicUsize>,
    gate: Arc<Semaphore>,
}

async fn response(
    State(mock): State<GeoMock>,
    Path(ip): Path<String>,
    headers: HeaderMap,
) -> Json<Value> {
    assert!(headers.get("authorization").is_none());
    assert!(headers.get("cookie").is_none());
    mock.hits.fetch_add(1, Ordering::SeqCst);
    if ip == "8.8.8.8" {
        mock.gate.acquire().await.unwrap().forget();
    }
    Json(if ip == "1.1.1.1" {
        json!({"status":"fail","message":"lookup unavailable"})
    } else {
        json!({"status":"success","country":"中国","regionName":"广东省","city":"深圳市"})
    })
}

async fn fixture() -> (Harness, GeoMock, tokio::task::JoinHandle<()>) {
    let mock = GeoMock {
        hits: Arc::new(AtomicUsize::new(0)),
        gate: Arc::new(Semaphore::new(0)),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = Router::new()
        .route("/geo/{ip}", get(response))
        .with_state(mock.clone());
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let mut h = Harness::new().await;
    let mut cfg = (*h.state.config).clone();
    cfg.ip_geo_url = Some(format!("http://{addr}/geo/{{ip}}"));
    h.state.config = Arc::new(cfg);
    h.router = center_ai::router(h.state.clone());
    (h, mock, task)
}

async fn log(h: &Harness, user: Uuid, ip: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO requests(id,user_id,model,protocol,status,request_hash,metadata,finished_at) VALUES($1,$2,'geo-test','chat','succeeded','fixture',$3,now())")
        .bind(id).bind(user).bind(json!({"ip":ip,"client":"My Custom Client/1.0","user_agent":"My Custom Client/1.0 (Linux)"})).execute(&h.state.pool).await.unwrap();
    id
}

async fn region(h: &Harness, id: Uuid) -> Option<String> {
    sqlx::query_scalar("SELECT metadata->>'region' FROM requests WHERE id=$1")
        .bind(id)
        .fetch_one(&h.state.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn slow_lookup_is_shared_continues_after_log_response_and_respects_owner_and_switch() {
    let (h, mock, task) = fixture().await;
    let owner = h.user("geo-owner", 0).await;
    let other = h.user("geo-other", 0).await;
    let (cookie, _, _) = h
        .login("geo-owner@example.test", "ordinary-user-password-123")
        .await;
    let (admin, csrf, _) = h
        .login("admin@example.test", "test-admin-password-123")
        .await;
    let id = log(&h, owner, "8.8.8.8").await;
    let other_id = log(&h, other, "8.8.4.4").await;
    let detail = format!("/api/logs/{id}");
    // Permission checks run before the geolocation service is contacted.
    assert_eq!(
        h.request(
            "GET",
            &format!("/api/logs/{other_id}"),
            Value::Null,
            Some(&cookie),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(mock.hits.load(Ordering::SeqCst), 0);
    for enabled in [false, true] {
        assert_eq!(
            h.request(
                "POST",
                "/api/settings/site",
                json!({"geo":enabled}),
                Some(&admin),
                Some(&csrf)
            )
            .await
            .0,
            StatusCode::OK
        );
        let (status, body, _) = tokio::time::timeout(
            Duration::from_secs(1),
            h.request("GET", &detail, Value::Null, Some(&cookie), None),
        )
        .await
        .expect("log API must return while provider is blocked");
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["item"]["metadata"]["client"], "My Custom Client/1.0");
        assert!(body["item"]["metadata"].get("region").is_none());
        assert_eq!(
            body["item"]["metadata"]["region_pending"]
                .as_bool()
                .unwrap_or(false),
            enabled
        );
        assert_eq!(mock.hits.load(Ordering::SeqCst), usize::from(enabled));
    }
    let second = log(&h, owner, "8.8.8.8").await;
    let (_, body, _) = h
        .request(
            "GET",
            "/api/logs?query=Linux",
            Value::Null,
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(body["total"], 2);
    assert_eq!(mock.hits.load(Ordering::SeqCst), 1);
    mock.gate.add_permits(1);
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if region(&h, id).await.is_some() && region(&h, second).await.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(region(&h, id).await.as_deref(), Some("中国 广东省 深圳市"));
    assert!(region(&h, other_id).await.is_none());
    h.request("GET", &detail, Value::Null, Some(&cookie), None)
        .await;
    assert_eq!(mock.hits.load(Ordering::SeqCst), 1);
    h.finish().await;
    task.abort();
}

#[tokio::test]
async fn failed_lookups_are_cached_local_addresses_stay_offline_and_shutdown_cancels_work() {
    let (h, mock, task) = fixture().await;
    let user = h.user("geo-failure", 0).await;
    let (cookie, _, _) = h
        .login("geo-failure@example.test", "ordinary-user-password-123")
        .await;
    let id = log(&h, user, "1.1.1.1").await;
    for _ in 0..2 {
        let (status, body, _) = h
            .request(
                "GET",
                &format!("/api/logs/{id}"),
                Value::Null,
                Some(&cookie),
                None,
            )
            .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body["item"]["metadata"].get("region").is_none());
    }
    assert_eq!(mock.hits.load(Ordering::SeqCst), 1);
    let local = log(&h, user, "2001:db8::42").await;
    let (_, body, _) = h
        .request(
            "GET",
            &format!("/api/logs/{local}"),
            Value::Null,
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(body["item"]["metadata"]["region"], "保留地址");
    assert_eq!(mock.hits.load(Ordering::SeqCst), 1);
    let pending = log(&h, user, "8.8.8.8").await;
    h.request(
        "GET",
        &format!("/api/logs/{pending}"),
        Value::Null,
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(mock.hits.load(Ordering::SeqCst), 2);
    tokio::time::timeout(Duration::from_secs(1), h.finish())
        .await
        .expect("shutdown must cancel lookup");
    task.abort();
}
