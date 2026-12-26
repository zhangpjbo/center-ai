mod common;
#[path = "common/proxy.rs"]
mod proxy_fixture;
use axum::{
    Json, Router,
    body::Body,
    extract::{ConnectInfo, DefaultBodyLimit, FromRequest, Multipart, OriginalUri, State},
    http::{HeaderMap, Request, StatusCode},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use center_ai::{billing, crypto};
use common::Harness;
use serde_json::{Value, json};
use std::{net::SocketAddr, sync::Arc, time::Duration};
use tokio::{
    sync::{Mutex, Notify},
    task::JoinHandle,
};
use tower::ServiceExt;
use uuid::Uuid;

struct Server {
    url: String,
    addr: SocketAddr,
    task: JoinHandle<()>,
}
impl Server {
    async fn start(router: Router) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            axum::serve(
                listener,
                router.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await
            .unwrap();
        });
        Self {
            url: format!("http://{addr}"),
            addr,
            task,
        }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}
#[derive(Clone)]
struct Reply {
    status: StatusCode,
    body: Value,
    delay: bool,
    reject_once: bool,
}
struct Mock {
    reply: Mutex<Reply>,
    seen: Mutex<Vec<Value>>,
    entered: Notify,
    release: Notify,
}
async fn mock_handler(
    State(state): State<Arc<Mock>>,
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
    request: axum::extract::Request,
) -> Response {
    let multipart = headers
        .get("content-type")
        .is_some_and(|v| v.to_str().unwrap_or("").starts_with("multipart/form-data"));
    let body = if multipart {
        let mut form = Multipart::from_request(request, &()).await.unwrap();
        let mut body = json!({"images":[]});
        while let Some(field) = form.next_field().await.unwrap() {
            let name = field.name().unwrap().to_owned();
            if matches!(name.as_str(), "image[]" | "image" | "mask") {
                let mime = field.content_type().unwrap().to_owned();
                let bytes = field.bytes().await.unwrap();
                let value =
                    json!({"image_url":format!("data:{mime};base64,{}",STANDARD.encode(bytes))});
                if name == "mask" {
                    body["mask"] = value;
                } else {
                    body["images"].as_array_mut().unwrap().push(value);
                }
            } else {
                let text = field.text().await.unwrap();
                body[&name] = if name == "n" {
                    json!(text.parse::<u64>().unwrap())
                } else {
                    json!(text)
                };
            }
        }
        body
    } else {
        Json::<Value>::from_request(request, &()).await.unwrap().0
    };
    state.seen.lock().await.push(json!({"multipart":multipart,"path":uri.to_string(),"body":body,"authorization":headers.get("authorization").and_then(|v|v.to_str().ok()),"gemini_key":headers.get("x-goog-api-key").and_then(|v|v.to_str().ok()),"ua":headers.get("user-agent").and_then(|v|v.to_str().ok())}));
    let reply = {
        let mut reply = state.reply.lock().await;
        let current = reply.clone();
        reply.reject_once = false;
        current
    };
    state.entered.notify_one();
    if reply.delay {
        state.release.notified().await;
    }
    if reply.reject_once {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error":{"message":"fixture denied"}})),
        )
            .into_response();
    }
    (reply.status, Json(reply.body)).into_response()
}
fn png(size: u32) -> String {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(size, size)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    STANDARD.encode(bytes.into_inner())
}
fn image_reply(provider: &str) -> Value {
    if provider == "openai" {
        json!({"created":1,"data":[{"b64_json":png(64)}],"usage":{"input_tokens":80000,"output_tokens":90000,"input_tokens_details":{"text_tokens":80000,"image_tokens":0}}})
    } else {
        json!({"candidates":[{"content":{"role":"model","parts":[{"text":"image ready"},{"inlineData":{"mimeType":"image/png","data":png(1024)},"thoughtSignature":"fixture-signature"}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":20,"candidatesTokenCount":1000,"candidatesTokensDetails":[{"modality":"IMAGE","tokenCount":1000}]}})
    }
}
fn config(provider: &str, price: i64) -> Value {
    json!({"provider":provider,"max_images":if provider=="openai" {4}else{1},"variants":[{"size":if provider=="openai" {"64x64"}else{"1K"},"quality":if provider=="openai" {"medium"}else{""},"aspect_ratio":if provider=="gemini" {"1:1"}else{""},"price_micros":price}]})
}
fn payload(provider: &str) -> Value {
    if provider == "openai" {
        json!({"model":"image-fixture","prompt":"A green leaf","n":2})
    } else {
        json!({"contents":[{"role":"user","parts":[{"text":"A green leaf"}]}],"generationConfig":{"responseModalities":["TEXT","IMAGE"]}})
    }
}
struct Fixture {
    h: Harness,
    mock: Arc<Mock>,
    upstream: Server,
    app: Server,
    channel: Uuid,
    user: Uuid,
    key: Uuid,
    token: String,
    group: Uuid,
    cookie: String,
    csrf: String,
    provider: &'static str,
}
impl Fixture {
    async fn new(provider: &'static str) -> Self {
        let h = Harness::new().await;
        let mock = Arc::new(Mock {
            reply: Mutex::new(Reply {
                status: StatusCode::OK,
                body: image_reply(provider),
                delay: false,
                reject_once: false,
            }),
            seen: Mutex::new(Vec::new()),
            entered: Notify::new(),
            release: Notify::new(),
        });
        let upstream = Server::start(
            Router::new()
                .fallback(mock_handler)
                .layer(DefaultBodyLimit::max(24 * 1024 * 1024))
                .with_state(mock.clone()),
        )
        .await;
        let (cookie, csrf, _) = h
            .login("admin@example.test", "test-admin-password-123")
            .await;
        let (status,result,_)=h.request("POST","/api/channels",json!({"name":"image upstream","protocol":provider,"base_url":format!("{}/v1",upstream.url),"keys":["image-fixture-secret","image-fixture-second-secret"],"config":{"guard":false,"limit_guard":false,"cost_rate_ppm":500000,"ttfb_seconds":1,"total_seconds":2,"upstream_client":"custom:Image Test/1"}}),Some(&cookie),Some(&csrf)).await;
        assert_eq!(status, StatusCode::OK, "{result}");
        let channel = Uuid::parse_str(result["item"]["id"].as_str().unwrap()).unwrap();
        let group = Uuid::new_v4();
        sqlx::query("INSERT INTO model_groups(id,name,rate_ppm) VALUES($1,'image-group',1500000)")
            .bind(group)
            .execute(&h.state.pool)
            .await
            .unwrap();
        let (status,result,_)=h.request("POST","/api/models",json!({"name":"image-fixture","group_id":group,"prices":{"input":0,"output":0,"cache_read":0,"cache_write":0},"capabilities":["image_generation"],"routes":[[{"channel_id":channel,"weight":100,"upstream_model":"upstream-image"}]],"config":{"image_generation":config(provider,101)}}),Some(&cookie),Some(&csrf)).await;
        assert_eq!(status, StatusCode::OK, "{result}");
        let user = h.user("image_caller", 1000000).await;
        let key = Uuid::new_v4();
        let token = crypto::token("image-test-");
        sqlx::query("INSERT INTO api_keys(id,user_id,name,key_hash,prefix,tail,model_patterns,rpm,concurrency) VALUES($1,$2,'image-key',$3,'test','test','[\"image-fixture\"]',1000,10)").bind(key).bind(user).bind(crypto::digest(&token)).execute(&h.state.pool).await.unwrap();
        let app = Server::start(h.router.clone()).await;
        Self {
            h,
            mock,
            upstream,
            app,
            channel,
            user,
            key,
            token,
            group,
            cookie,
            csrf,
            provider,
        }
    }
    fn url(&self) -> String {
        format!(
            "{}{}",
            self.app.url,
            if self.provider == "openai" {
                "/v1/images/generations"
            } else {
                "/v1beta/models/image-fixture:generateContent"
            }
        )
    }
    fn client(&self) -> reqwest::Client {
        reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(8))
            .build()
            .unwrap()
    }
    fn request(&self, body: Value) -> reqwest::RequestBuilder {
        let r = self.client().post(self.url()).json(&body);
        if self.provider == "gemini" {
            r.header("x-goog-api-key", &self.token)
        } else {
            r.bearer_auth(&self.token)
        }
    }
    async fn row(&self) -> Value {
        sqlx::query_scalar(
            "SELECT to_jsonb(r) FROM requests r WHERE user_id=$1 ORDER BY created_at DESC LIMIT 1",
        )
        .bind(self.user)
        .fetch_one(&self.h.state.pool)
        .await
        .unwrap()
    }
    async fn finish(self) {
        drop(self.app);
        drop(self.upstream);
        self.h.finish().await;
    }
}

#[tokio::test]
async fn image_native_results_are_validated_billed_by_count_and_preserved() {
    for provider in ["openai", "gemini"] {
        let f = Fixture::new(provider).await;
        sqlx::query(
            "UPDATE settings SET value=value||'{\"log_bodies\":true}'::jsonb WHERE key='site'",
        )
        .execute(&f.h.state.pool)
        .await
        .unwrap();
        let response = f
            .request(payload(provider))
            .header("idempotency-key", "image-once")
            .send()
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "{}",
            response.text().await.unwrap()
        );
        let body: Value = response.json().await.unwrap();
        if provider == "openai" {
            assert_eq!(body["data"][0]["b64_json"], png(64));
        } else {
            assert_eq!(
                body["candidates"][0]["content"]["parts"][1]["thoughtSignature"],
                "fixture-signature"
            );
        }
        let seen = f.mock.seen.lock().await;
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0]["ua"], "Image Test/1");
        if provider == "openai" {
            assert_eq!(seen[0]["path"], "/v1/images/generations");
            assert_eq!(seen[0]["body"]["model"], "upstream-image");
            assert_eq!(seen[0]["body"]["size"], "64x64");
            assert!(
                [
                    "Bearer image-fixture-secret",
                    "Bearer image-fixture-second-secret"
                ]
                .contains(&seen[0]["authorization"].as_str().unwrap())
            );
            assert!(seen[0]["body"].get("max_tokens").is_none());
        } else {
            assert_eq!(seen[0]["path"], "/v1/models/upstream-image:generateContent");
            assert!(
                ["image-fixture-secret", "image-fixture-second-secret"]
                    .contains(&seen[0]["gemini_key"].as_str().unwrap())
            );
            assert_eq!(
                seen[0]["body"]["generationConfig"]["imageConfig"]["imageSize"],
                "1K"
            );
            assert!(
                seen[0]["body"]["generationConfig"]
                    .get("maxOutputTokens")
                    .is_none()
            );
        }
        drop(seen);
        let row = f.row().await;
        assert_eq!(row["status"], "succeeded");
        assert_eq!(row["billed_micros"], 152);
        assert_eq!(row["cost_micros"], 51);
        assert_eq!(
            row["reserved_micros"],
            if provider == "openai" { 303 } else { 152 }
        );
        assert_eq!(row["usage"]["source"], "image_count");
        assert_eq!(row["usage"]["images"], 1);
        assert!(row["usage"].get("tokens").is_none());
        assert_eq!(row["price_snapshot"]["cost_rate_ppm"], 500000);
        assert!(
            !row.to_string().contains(&png(64)),
            "image bytes must not enter request logs"
        );
        assert!(!row.to_string().contains("image-fixture-secret"));
        let duplicate = f
            .request(payload(provider))
            .header("idempotency-key", "image-once")
            .send()
            .await
            .unwrap();
        assert_eq!(duplicate.status(), StatusCode::CONFLICT);
        assert_eq!(f.mock.seen.lock().await.len(), 1);
        // Missing token usage is still exact per-image billing, not uncertain text estimation.
        {
            let mut reply = f.mock.reply.lock().await;
            reply
                .body
                .as_object_mut()
                .unwrap()
                .remove(if provider == "openai" {
                    "usage"
                } else {
                    "usageMetadata"
                });
        }
        assert_eq!(
            f.request(payload(provider)).send().await.unwrap().status(),
            StatusCode::OK
        );
        assert_eq!(f.row().await["status"], "succeeded");
        let totals:(i64,i64,i64)=sqlx::query_as("SELECT balance_micros,reserved_micros,(SELECT count(*) FROM ledger WHERE user_id=$1) FROM users WHERE id=$1").bind(f.user).fetch_one(&f.h.state.pool).await.unwrap();
        assert_eq!(totals, (1000000 - 304, 0, 2));
        let (user_cookie, user_csrf, _) =
            f.h.login("image_caller@example.test", "ordinary-user-password-123")
                .await;
        let (_, public, _) =
            f.h.request(
                "GET",
                "/api/models/image-fixture",
                Value::Null,
                Some(&user_cookie),
                None,
            )
            .await;
        assert!(public["item"].get("routes").is_none());
        assert_eq!(
            public["item"]["config"]["image_generation"]["variants"][0]["price_micros"],
            101
        );
        let mut play = payload(provider);
        play["model"] = json!("image-fixture");
        play["protocol"] = json!(if provider == "openai" {
            "images"
        } else {
            "gemini"
        });
        let (status, _, _) =
            f.h.request(
                "POST",
                "/api/play",
                play.clone(),
                Some(&user_cookie),
                Some(&user_csrf),
            )
            .await;
        assert_eq!(status, StatusCode::OK);
        let (_, logs, _) =
            f.h.request("GET", "/api/logs", Value::Null, Some(&user_cookie), None)
                .await;
        let own = &logs["items"][0];
        assert_eq!(own["price_snapshot"]["billing_mode"], "per_image");
        assert_eq!(own["price_snapshot"]["image"]["price_micros"], 101);
        assert!(own["price_snapshot"].get("cost_rate_ppm").is_none());
        assert!(own.get("cost_micros").is_none());
        play["user_id"] = json!(Uuid::new_v4());
        let (status, _, _) =
            f.h.request(
                "POST",
                "/api/play",
                play,
                Some(&user_cookie),
                Some(&user_csrf),
            )
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        f.finish().await;
    }
}

#[tokio::test]
async fn image_invalid_requests_and_models_are_rejected_before_charging_or_forwarding() {
    let f = Fixture::new("openai").await;
    let mut cases = vec![
        json!({"model":"image-fixture","prompt":""}),
        json!({"model":"image-fixture","prompt":"leaf","n":5}),
        json!({"model":"image-fixture","prompt":"leaf","size":"128x128"}),
        json!({"model":"image-fixture","prompt":"leaf","stream":true}),
        json!({"model":"image-fixture","prompt":"leaf","image":"unused"}),
        json!({"model":"image-fixture","prompt":"leaf","response_format":"url"}),
    ];
    cases.push(json!({"model":"image-fixture","prompt":"leaf","quality":"auto"}));
    for case in cases {
        let r = f.request(case).send().await.unwrap();
        assert_eq!(
            r.status(),
            StatusCode::BAD_REQUEST,
            "{}",
            r.text().await.unwrap()
        );
    }
    let unauthorized = f
        .client()
        .post(f.url())
        .json(&payload("openai"))
        .send()
        .await
        .unwrap();
    assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);
    let response = f
        .client()
        .post(format!("{}/v1/responses", f.app.url))
        .bearer_auth(&f.token)
        .json(
            &json!({"model":"image-fixture","input":"leaf","tools":[{"type":"image_generation"}]}),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let mut changed = config("openai", 10);
    changed["variants"][0]["size"] = json!("auto");
    let (status, _, _) =
        f.h.request(
            "PATCH",
            "/api/models/image-fixture",
            json!({"config":{"image_generation":changed}}),
            Some(&f.cookie),
            Some(&f.csrf),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _, _) =
        f.h.request(
            "PATCH",
            "/api/models/image-fixture",
            json!({"config":{"image_generation":config("gemini",10)}}),
            Some(&f.cookie),
            Some(&f.csrf),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(f.mock.seen.lock().await.is_empty());
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM requests")
        .fetch_one(&f.h.state.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    f.finish().await;
}

#[tokio::test]
async fn image_failures_release_funds_and_ambiguous_errors_never_generate_twice() {
    let f = Fixture::new("openai").await;
    let invalids = vec![
        json!({"data":[]}),
        json!({"data":[{"b64_json":"not-base64!"}]}),
        json!({"data":[{"b64_json":STANDARD.encode(b"not an image")}]}),
        json!({"data":[{"b64_json":png(128)}]}),
        json!({"data":[{"url":"https://example.test/result.png"}]}),
        json!({"data":[{"b64_json":png(64)},{"b64_json":png(64)},{"b64_json":png(64)}]}),
    ];
    for (i, body) in invalids.into_iter().enumerate() {
        f.mock.reply.lock().await.body = body;
        let r = f.request(payload("openai")).send().await.unwrap();
        assert_eq!(r.status(), StatusCode::BAD_GATEWAY);
        assert_eq!(
            f.mock.seen.lock().await.len(),
            i + 1,
            "never retry a generated invalid result"
        );
        let row = f.row().await;
        assert_eq!(row["billed_micros"], 0);
        assert_eq!(row["status"], "uncertain");
    }
    {
        let mut reply = f.mock.reply.lock().await;
        reply.status = StatusCode::INTERNAL_SERVER_ERROR;
        reply.body = json!({"error":{"message":"unknown execution"}});
    }
    let before = f.mock.seen.lock().await.len();
    assert_eq!(
        f.request(payload("openai")).send().await.unwrap().status(),
        StatusCode::BAD_GATEWAY
    );
    assert_eq!(f.mock.seen.lock().await.len(), before + 1);
    {
        let mut reply = f.mock.reply.lock().await;
        reply.status = StatusCode::OK;
        reply.body = image_reply("openai");
        reply.delay = true;
    }
    assert_eq!(
        f.request(payload("openai")).send().await.unwrap().status(),
        StatusCode::GATEWAY_TIMEOUT
    );
    assert_eq!(f.mock.seen.lock().await.len(), before + 2);
    let balances: (i64, i64) =
        sqlx::query_as("SELECT balance_micros,reserved_micros FROM users WHERE id=$1")
            .bind(f.user)
            .fetch_one(&f.h.state.pool)
            .await
            .unwrap();
    assert_eq!(balances, (1000000, 0));
    f.finish().await;
}

#[tokio::test]
async fn image_reservations_enforce_concurrent_budget_and_keep_original_prices() {
    let f = Fixture::new("openai").await;
    let mut request = payload("openai");
    request["n"] = json!(1);
    sqlx::query("UPDATE users SET balance_micros=151 WHERE id=$1")
        .bind(f.user)
        .execute(&f.h.state.pool)
        .await
        .unwrap();
    assert_eq!(
        f.request(request.clone()).send().await.unwrap().status(),
        StatusCode::PAYMENT_REQUIRED
    );
    sqlx::query("UPDATE users SET balance_micros=152 WHERE id=$1")
        .bind(f.user)
        .execute(&f.h.state.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE api_keys SET quota_micros=151 WHERE id=$1")
        .bind(f.key)
        .execute(&f.h.state.pool)
        .await
        .unwrap();
    assert_eq!(
        f.request(request.clone()).send().await.unwrap().status(),
        StatusCode::PAYMENT_REQUIRED
    );
    sqlx::query("UPDATE api_keys SET quota_micros=152 WHERE id=$1")
        .bind(f.key)
        .execute(&f.h.state.pool)
        .await
        .unwrap();
    f.mock.reply.lock().await.delay = true;
    let pending = tokio::spawn(f.request(request.clone()).send());
    tokio::time::timeout(Duration::from_secs(2), f.mock.entered.notified())
        .await
        .unwrap();
    assert_eq!(
        f.request(request).send().await.unwrap().status(),
        StatusCode::PAYMENT_REQUIRED
    );
    sqlx::query("UPDATE models SET config=jsonb_set(config,'{image_generation}', $1) WHERE name='image-fixture'").bind(config("openai",100000)).execute(&f.h.state.pool).await.unwrap();
    sqlx::query("UPDATE model_groups SET rate_ppm=9000000 WHERE id=$1")
        .bind(f.group)
        .execute(&f.h.state.pool)
        .await
        .unwrap();
    f.mock.release.notify_one();
    assert_eq!(pending.await.unwrap().unwrap().status(), StatusCode::OK);
    let row = f.row().await;
    assert_eq!(row["billed_micros"], 152);
    assert_eq!(row["cost_micros"], 51);
    assert_eq!(row["price_snapshot"]["image"]["price_micros"], 101);
    let balances: (i64, i64) =
        sqlx::query_as("SELECT balance_micros,reserved_micros FROM users WHERE id=$1")
            .bind(f.user)
            .fetch_one(&f.h.state.pool)
            .await
            .unwrap();
    assert_eq!(balances, (0, 0));
    assert_eq!(f.mock.seen.lock().await.len(), 1);
    f.finish().await;
}

#[tokio::test]
async fn image_cancellation_and_restart_release_reservations_without_token_estimates() {
    let f = Fixture::new("openai").await;
    f.mock.reply.lock().await.delay = true;
    let mut request = Request::builder()
        .method("POST")
        .uri("/v1/images/generations")
        .header("authorization", format!("Bearer {}", f.token))
        .header("content-type", "application/json")
        .body(Body::from(payload("openai").to_string()))
        .unwrap();
    request.extensions_mut().insert(ConnectInfo(
        "127.0.0.1:10000".parse::<SocketAddr>().unwrap(),
    ));
    let task = tokio::spawn(f.h.router.clone().oneshot(request));
    tokio::time::timeout(Duration::from_secs(2), f.mock.entered.notified())
        .await
        .unwrap();
    task.abort();
    let _ = task.await;
    for _ in 0..40 {
        if f.row().await["finished_at"].is_string() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let row = f.row().await;
    assert_eq!(row["status"], "uncertain");
    assert_eq!(row["billed_micros"], 0);
    assert_eq!(row["error_code"], "client_disconnected");
    sqlx::query("INSERT INTO settings(key,value) VALUES('routing','{\"missing_usage\":\"reservation\"}') ON CONFLICT(key) DO UPDATE SET value=settings.value||excluded.value").execute(&f.h.state.pool).await.unwrap();
    let id=billing::reserve(&f.h.state.pool,billing::Reservation{user_id:f.user,api_key_id:Some(f.key),model:"image-fixture",protocol:"images",request_hash:"image-crash",idempotency_key:Some("image-crash"),amount_micros:303,price_snapshot:json!({"billing_mode":"per_image"}),metadata:json!({"operation":"image_generation","sent_to_upstream":true,"missing_usage_policy":"delivered"}),model_concurrency:5}).await.unwrap();
    center_ai::jobs::recover(&f.h.state).await.unwrap();
    center_ai::jobs::recover(&f.h.state).await.unwrap();
    let recovered: Value = sqlx::query_scalar("SELECT to_jsonb(r) FROM requests r WHERE id=$1")
        .bind(id)
        .fetch_one(&f.h.state.pool)
        .await
        .unwrap();
    assert_eq!(recovered["billed_micros"], 0);
    assert_eq!(recovered["status"], "uncertain");
    let totals:(i64,i64,i64)=sqlx::query_as("SELECT balance_micros,reserved_micros,(SELECT count(*) FROM ledger WHERE user_id=$1) FROM users WHERE id=$1").bind(f.user).fetch_one(&f.h.state.pool).await.unwrap();
    assert_eq!(totals, (1000000, 0, 2));
    f.finish().await;
}

#[tokio::test]
async fn image_requests_use_channel_proxies_and_only_retry_definite_refusals() {
    let f = Fixture::new("openai").await;
    let proxy = proxy_fixture::ProxyServer::start(f.upstream.addr, "http").await;
    let proxy_id = Uuid::new_v4();
    let url = format!("http://127.0.0.1:{}", proxy.port);
    let cipher =
        f.h.state
            .crypto
            .seal(&url, &format!("proxy:{proxy_id}"))
            .unwrap();
    sqlx::query("INSERT INTO proxies(id,name,url_cipher,display_url,config) VALUES($1,'image-proxy',$2,$3,'{}')").bind(proxy_id).bind(cipher).bind(url).execute(&f.h.state.pool).await.unwrap();
    sqlx::query(
        "UPDATE channels SET proxy_id=$2,base_url='http://images-fixture.invalid/v1' WHERE id=$1",
    )
    .bind(f.channel)
    .bind(proxy_id)
    .execute(&f.h.state.pool)
    .await
    .unwrap();
    f.mock.reply.lock().await.reject_once = true;
    let r = f.request(payload("openai")).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::OK, "{}", r.text().await.unwrap());
    assert_eq!(f.mock.seen.lock().await.len(), 2);
    assert_eq!(proxy.hosts.lock().await.len(), 2);
    assert!(
        proxy
            .hosts
            .lock()
            .await
            .iter()
            .all(|host| host == "images-fixture.invalid")
    );
    sqlx::query("UPDATE proxies SET enabled=false WHERE id=$1")
        .bind(proxy_id)
        .execute(&f.h.state.pool)
        .await
        .unwrap();
    let r = f.request(payload("openai")).send().await.unwrap();
    assert!(!r.status().is_success());
    assert_eq!(f.mock.seen.lock().await.len(), 2);
    f.finish().await;
}

#[tokio::test]
async fn image_global_slots_bound_inflight_work_and_release_after_completion() {
    let f = Fixture::new("openai").await;
    f.mock.reply.lock().await.delay = true;
    let first = tokio::spawn(f.request(payload("openai")).send());
    tokio::time::timeout(Duration::from_secs(2), f.mock.entered.notified())
        .await
        .unwrap();
    let second = tokio::spawn(f.request(payload("openai")).send());
    tokio::time::timeout(Duration::from_secs(2), f.mock.entered.notified())
        .await
        .unwrap();
    let third = f.request(payload("openai")).send().await.unwrap();
    assert_eq!(third.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(f.mock.seen.lock().await.len(), 2);
    f.mock.release.notify_waiters();
    assert_eq!(first.await.unwrap().unwrap().status(), StatusCode::OK);
    assert_eq!(second.await.unwrap().unwrap().status(), StatusCode::OK);
    f.mock.reply.lock().await.delay = false;
    assert_eq!(
        f.request(payload("openai")).send().await.unwrap().status(),
        StatusCode::OK
    );
    f.finish().await;
}

#[tokio::test]
async fn image_gemini_rejects_wrong_resolution_missing_output_and_bad_input_without_retries() {
    let f = Fixture::new("gemini").await;
    for body in [
        json!({"candidates":[{"content":{"parts":[{"text":"no image"}]},"finishReason":"STOP"}]}),
        json!({"promptFeedback":{"blockReason":"SAFETY"}}),
        json!({"candidates":[{"content":{"parts":[{"inlineData":{"mimeType":"image/png","data":png(64)}}]},"finishReason":"STOP"}]}),
    ] {
        f.mock.reply.lock().await.body = body;
        let before = f.mock.seen.lock().await.len();
        assert_eq!(
            f.request(payload("gemini")).send().await.unwrap().status(),
            StatusCode::BAD_GATEWAY
        );
        assert_eq!(f.mock.seen.lock().await.len(), before + 1);
        assert_eq!(f.row().await["billed_micros"], 0);
    }
    let before = f.mock.seen.lock().await.len();
    let mut input = payload("gemini");
    input["generationConfig"]["imageConfig"] = json!({"imageSize":"4K","aspectRatio":"1:1"});
    assert_eq!(
        f.request(input).send().await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    let mut input = payload("gemini");
    input["contents"][0]["parts"]
        .as_array_mut()
        .unwrap()
        .push(json!({"inlineData":{"mimeType":"image/png","data":png(64)}}));
    assert_eq!(
        f.request(input).send().await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    let r = f
        .client()
        .post(format!(
            "{}/v1beta/models/image-fixture:streamGenerateContent?alt=sse",
            f.app.url
        ))
        .header("x-goog-api-key", &f.token)
        .json(&payload("gemini"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);
    assert_eq!(f.mock.seen.lock().await.len(), before);
    f.finish().await;
}

#[tokio::test]
async fn image_cancelled_after_decode_before_settlement_still_releases_funds() {
    for editing in [false, true] {
        let f = Fixture::new("openai").await;
        if editing {
            enable_edit(&f).await;
        }
        f.mock.reply.lock().await.delay = true;
        let mut request = Request::builder()
            .method("POST")
            .uri(if editing {
                "/v1/images/edits"
            } else {
                "/v1/images/generations"
            })
            .header("authorization", format!("Bearer {}", f.token))
            .header("content-type", "application/json")
            .body(Body::from(
                (if editing {
                    edit_payload("openai")
                } else {
                    payload("openai")
                })
                .to_string(),
            ))
            .unwrap();
        request.extensions_mut().insert(ConnectInfo(
            "127.0.0.1:10000".parse::<SocketAddr>().unwrap(),
        ));
        let task = tokio::spawn(f.h.router.clone().oneshot(request));
        tokio::time::timeout(Duration::from_secs(2), f.mock.entered.notified())
            .await
            .unwrap();
        // Lock the post-decode health update after admission. This puts cancellation
        // after a real image has passed validation but before settlement or delivery.
        let mut lock = f.h.state.pool.begin().await.unwrap();
        sqlx::query("SELECT id FROM channel_keys WHERE channel_id=$1 FOR UPDATE")
            .bind(f.channel)
            .fetch_all(&mut *lock)
            .await
            .unwrap();
        f.mock.release.notify_one();
        tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let waiting: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE datname=current_database() AND wait_event_type='Lock' AND query LIKE 'UPDATE channel_keys SET failure_count=0%')")
                .fetch_one(&f.h.state.pool).await.unwrap();
            if waiting { break; }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }).await.unwrap();
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        lock.rollback().await.unwrap();
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                if f.row().await["finished_at"].is_string() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        let row = f.row().await;
        let totals: (i64, i64, i64) = sqlx::query_as("SELECT balance_micros,reserved_micros,(SELECT count(*) FROM ledger WHERE user_id=$1 AND amount_micros<0) FROM users WHERE id=$1")
        .bind(f.user).fetch_one(&f.h.state.pool).await.unwrap();
        let seen = f.mock.seen.lock().await.len();
        // Always release this fixture, including when the regression assertion fails.
        f.finish().await;
        assert_eq!(row["status"], "uncertain");
        assert_eq!(row["billed_micros"], 0);
        assert_eq!(row["usage"]["images"], 0);
        assert_eq!(row["error_code"], "client_disconnected");
        assert_eq!(totals, (1_000_000, 0, 0));
        assert_eq!(seen, 1);
    }
}

fn edit_payload(provider: &str) -> Value {
    let mut body = payload(provider);
    if provider == "openai" {
        body["images"] = json!([{"image_url":format!("data:image/png;base64,{}",png(64))}]);
    } else {
        body["contents"][0]["parts"]
            .as_array_mut()
            .unwrap()
            .push(json!({"inlineData":{"mimeType":"image/png","data":png(64)}}));
    }
    body
}
fn mask_png(size: u32) -> String {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(size, size)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    STANDARD.encode(bytes.into_inner())
}
async fn enable_edit(f: &Fixture) {
    let mut image = config(f.provider, 101);
    image["editing"] = json!({"max_input_images":2,"masks":f.provider=="openai"});
    image["variants"][0]["edit_price_micros"] = json!(203);
    let (status, result, _) =
        f.h.request(
            "PATCH",
            "/api/models/image-fixture",
            json!({"config":{"image_generation":image}}),
            Some(&f.cookie),
            Some(&f.csrf),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{result}");
}
fn edit_request(f: &Fixture, body: &Value) -> reqwest::RequestBuilder {
    if f.provider == "openai" {
        f.client()
            .post(format!("{}/v1/images/edits", f.app.url))
            .bearer_auth(&f.token)
            .json(body)
    } else {
        f.request(body.clone())
    }
}

#[tokio::test]
async fn image_edits_native_multipart_json_gemini_and_play_use_independent_prices() {
    for provider in ["openai", "gemini"] {
        let f = Fixture::new(provider).await;
        enable_edit(&f).await;
        sqlx::query(
            "UPDATE settings SET value=value||'{\"log_bodies\":true}'::jsonb WHERE key='site'",
        )
        .execute(&f.h.state.pool)
        .await
        .unwrap();
        let mut body = edit_payload(provider);
        if provider == "openai" {
            body["mask"] = json!({"image_url":format!("data:image/png;base64,{}",mask_png(64))});
        }
        let response = edit_request(&f, &body)
            .header("idempotency-key", "edit-once")
            .send()
            .await
            .unwrap();
        let status = response.status();
        let response: Value = response.json().await.unwrap();
        assert_eq!(status, StatusCode::OK, "{response}");
        let row = f.row().await;
        assert_eq!(row["billed_micros"], 305);
        assert_eq!(row["cost_micros"], 102);
        assert_eq!(row["price_snapshot"]["image"]["operation"], "edit");
        assert_eq!(row["price_snapshot"]["image"]["price_micros"], 203);
        assert_eq!(row["usage"]["images"], 1);
        assert_eq!(row["usage"]["input_images"], 1);
        assert!(!row["metadata"].to_string().contains(&png(64)));
        let seen = f.mock.seen.lock().await;
        if provider == "openai" {
            assert_eq!(seen[0]["multipart"], true);
            assert_eq!(seen[0]["path"], "/v1/images/edits");
            assert_eq!(seen[0]["body"]["images"], body["images"]);
            assert_eq!(seen[0]["body"]["mask"], body["mask"]);
        } else {
            assert_eq!(seen[0]["body"]["contents"], body["contents"]);
        }
        drop(seen);
        assert_eq!(
            edit_request(&f, &body)
                .header("idempotency-key", "edit-once")
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::CONFLICT
        );
        assert_eq!(f.mock.seen.lock().await.len(), 1);
        if provider == "openai" {
            let form = reqwest::multipart::Form::new()
                .text("model", "image-fixture")
                .text("prompt", "edit this leaf")
                .text("n", "2")
                .part(
                    "image",
                    reqwest::multipart::Part::bytes(STANDARD.decode(png(64)).unwrap())
                        .file_name("private-filename.png")
                        .mime_str("image/png")
                        .unwrap(),
                )
                .part(
                    "mask",
                    reqwest::multipart::Part::bytes(STANDARD.decode(mask_png(64)).unwrap())
                        .file_name("secret-mask.png")
                        .mime_str("image/png")
                        .unwrap(),
                );
            let result = f
                .client()
                .post(format!("{}/v1/images/edits", f.app.url))
                .bearer_auth(&f.token)
                .multipart(form)
                .send()
                .await
                .unwrap();
            let status = result.status();
            let content = result.text().await.unwrap();
            assert_eq!(status, StatusCode::OK, "{content}");
            assert!(!f.row().await.to_string().contains("private-filename"));
        }
        let (cookie, csrf, _) =
            f.h.login("image_caller@example.test", "ordinary-user-password-123")
                .await;
        let mut play = body;
        play["protocol"] = json!(if provider == "openai" {
            "image_edits"
        } else {
            "gemini"
        });
        play["model"] = json!("image-fixture");
        let (status, result, _) =
            f.h.request("POST", "/api/play", play, Some(&cookie), Some(&csrf))
                .await;
        assert_eq!(status, StatusCode::OK, "{result}");
        assert_eq!(f.row().await["billed_micros"], 305);
        f.finish().await;
    }
}

#[tokio::test]
async fn image_edits_reject_bad_configuration_media_and_permissions_before_forwarding() {
    for provider in ["openai", "gemini"] {
        let f = Fixture::new(provider).await;
        let body = edit_payload(provider);
        assert_eq!(
            edit_request(&f, &body).send().await.unwrap().status(),
            StatusCode::BAD_REQUEST
        );
        let mut invalid = config(provider, 101);
        invalid["editing"] = json!({"max_input_images":2,"masks":false});
        let (status, _, _) =
            f.h.request(
                "PATCH",
                "/api/models/image-fixture",
                json!({"config":{"image_generation":invalid}}),
                Some(&f.cookie),
                Some(&f.csrf),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        enable_edit(&f).await;
        let mut bad_cases = Vec::new();
        if provider == "openai" {
            for reference in [
                json!({"image_url":"https://example.test/image.png"}),
                json!({"file_id":"file-private"}),
                json!({"image_url":"data:image/png;base64,bm90LXBuZw=="}),
                json!({"image_url":format!("data:image/jpeg;base64,{}",png(64))}),
            ] {
                let mut bad = body.clone();
                bad["images"] = json!([reference]);
                bad_cases.push(bad);
            }
            for mask in [png(64), mask_png(65)] {
                let mut bad = body.clone();
                bad["mask"] = json!({"image_url":format!("data:image/png;base64,{mask}")});
                bad_cases.push(bad);
            }
            let mut bad = body.clone();
            bad["images"] = json!([
                body["images"][0].clone(),
                body["images"][0].clone(),
                body["images"][0].clone()
            ]);
            bad_cases.push(bad);
        } else {
            for part in [
                json!({"inlineData":{"mimeType":"image/png","data":"bad"}}),
                json!({"fileData":{"mimeType":"image/png","fileUri":"https://example.test/private"}}),
                json!({"inlineData":{"mimeType":"image/jpeg","data":png(64)}}),
            ] {
                let mut bad = body.clone();
                bad["contents"][0]["parts"][1] = part;
                bad_cases.push(bad);
            }
            let mut bad = body.clone();
            bad["contents"][0]["role"] = json!("model");
            bad_cases.push(bad);
        }
        let mut streaming = body.clone();
        streaming["stream"] = json!(true);
        if provider == "openai" {
            bad_cases.push(streaming);
        }
        for bad in bad_cases {
            let response = edit_request(&f, &bad).send().await.unwrap();
            let status = response.status();
            assert_eq!(
                status,
                StatusCode::BAD_REQUEST,
                "{}",
                response.text().await.unwrap()
            );
        }
        let url = if provider == "openai" {
            format!("{}/v1/images/edits", f.app.url)
        } else {
            f.url()
        };
        assert_eq!(
            f.client()
                .post(url)
                .json(&body)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
        let (cookie, csrf, _) =
            f.h.login("image_caller@example.test", "ordinary-user-password-123")
                .await;
        let mut play = body.clone();
        play["protocol"] = json!(if provider == "openai" {
            "image_edits"
        } else {
            "gemini"
        });
        play["model"] = json!("image-fixture");
        play["channel_id"] = json!(f.channel);
        assert_eq!(
            f.h.request("POST", "/api/play", play, Some(&cookie), Some(&csrf))
                .await
                .0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(f.mock.seen.lock().await.len(), 0);
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM requests")
            .fetch_one(&f.h.state.pool)
            .await
            .unwrap();
        assert_eq!(count, 0);
        f.finish().await;
    }
}

#[tokio::test]
async fn image_edit_failures_keep_prices_reserved_and_never_retry_ambiguous_work() {
    let f = Fixture::new("openai").await;
    enable_edit(&f).await;
    f.mock.reply.lock().await.delay = true;
    let request = edit_request(&f, &edit_payload("openai"));
    let task = tokio::spawn(async move { request.send().await.unwrap() });
    tokio::time::timeout(Duration::from_secs(2), f.mock.entered.notified())
        .await
        .unwrap();
    let row = f.row().await;
    assert_eq!(row["reserved_micros"], 609);
    sqlx::query("UPDATE models SET config=jsonb_set(config,'{image_generation,variants,0,edit_price_micros}','999999') WHERE name='image-fixture'").execute(&f.h.state.pool).await.unwrap();
    f.mock.release.notify_one();
    assert_eq!(task.await.unwrap().status(), StatusCode::OK);
    assert_eq!(f.row().await["billed_micros"], 305);
    enable_edit(&f).await;
    let (status, _, _) =
        f.h.request(
            "POST",
            "/api/settings/errors",
            json!({"enabled":false,"keep_raw":true,"hide_url":false}),
            Some(&f.cookie),
            Some(&f.csrf),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    f.mock.reply.lock().await.delay = false;
    f.mock.reply.lock().await.body = json!({"error":{
        "message":format!("bad image: data:image/png;base64,{}; encoded: {}",png(64),png(64)),
        "image_url":format!("data:image/png;base64,{}",png(64))
    }});
    // Both transport errors and HTTP 200 error envelopes must scrub media even
    // when the operator disables custom error rewriting and keeps raw errors.
    for status in [StatusCode::INTERNAL_SERVER_ERROR, StatusCode::OK] {
        f.mock.reply.lock().await.status = status;
        let before = f.mock.seen.lock().await.len();
        let response = edit_request(&f, &edit_payload("openai"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
        let client_error = response.text().await.unwrap();
        assert!(client_error.contains("bad image"));
        assert!(!client_error.contains(&png(64)));
        let row = f.row().await;
        assert_eq!(row["status"], "uncertain");
        assert_eq!(row["billed_micros"], 0);
        assert_eq!(f.mock.seen.lock().await.len(), before + 1);
        let original: String =
            sqlx::query_scalar("SELECT original_redacted FROM error_events WHERE request_id=$1")
                .bind(Uuid::parse_str(row["id"].as_str().unwrap()).unwrap())
                .fetch_one(&f.h.state.pool)
                .await
                .unwrap();
        assert!(original.contains("bad image"));
        assert!(!original.contains(&png(64)));
        assert!(!row["error_message"].to_string().contains(&png(64)));
    }
    let reserved: i64 = sqlx::query_scalar("SELECT reserved_micros FROM users WHERE id=$1")
        .bind(f.user)
        .fetch_one(&f.h.state.pool)
        .await
        .unwrap();
    assert_eq!(reserved, 0);
    f.finish().await;
}

#[tokio::test]
async fn image_edit_upload_limits_and_channel_proxy_are_enforced() {
    let f = Fixture::new("openai").await;
    enable_edit(&f).await;
    let proxy = proxy_fixture::ProxyServer::start(f.upstream.addr, "http").await;
    let proxy_id = Uuid::new_v4();
    let url = format!("http://127.0.0.1:{}", proxy.port);
    let cipher =
        f.h.state
            .crypto
            .seal(&url, &format!("proxy:{proxy_id}"))
            .unwrap();
    sqlx::query("INSERT INTO proxies(id,name,url_cipher,display_url,config) VALUES($1,'edit-proxy',$2,$3,'{}')").bind(proxy_id).bind(cipher).bind(url).execute(&f.h.state.pool).await.unwrap();
    sqlx::query(
        "UPDATE channels SET proxy_id=$2,base_url='http://edit-fixture.invalid/v1' WHERE id=$1",
    )
    .bind(f.channel)
    .bind(proxy_id)
    .execute(&f.h.state.pool)
    .await
    .unwrap();
    // A >2 MiB real PNG proves image-specific limits do not inherit the text cap.
    let mut random = 7u32;
    let pixels = image::RgbImage::from_fn(900, 900, |_, _| {
        random ^= random << 13;
        random ^= random >> 17;
        random ^= random << 5;
        image::Rgb([(random >> 16) as u8, (random >> 8) as u8, random as u8])
    });
    let mut encoded = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(pixels)
        .write_to(&mut encoded, image::ImageFormat::Png)
        .unwrap();
    let bytes = encoded.into_inner();
    assert!(bytes.len() > 2 * 1024 * 1024);
    let mut body = edit_payload("openai");
    body["images"][0]["image_url"] =
        json!(format!("data:image/png;base64,{}", STANDARD.encode(bytes)));
    let result = edit_request(&f, &body).send().await.unwrap();
    let status = result.status();
    assert_eq!(status, StatusCode::OK, "{}", result.text().await.unwrap());
    assert_eq!(
        *proxy.hosts.lock().await,
        vec!["edit-fixture.invalid".to_owned()]
    );
    let mut bad = edit_payload("openai");
    bad["images"][0]["image_url"] = json!(format!(
        "data:image/png;base64,{}",
        STANDARD.encode(vec![0u8; 5 * 1024 * 1024 + 1])
    ));
    assert_eq!(
        edit_request(&f, &bad).send().await.unwrap().status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    let duplicate = reqwest::multipart::Form::new()
        .text("model", "image-fixture")
        .text("model", "other");
    assert_eq!(
        f.client()
            .post(format!("{}/v1/images/edits", f.app.url))
            .bearer_auth(&f.token)
            .multipart(duplicate)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(f.mock.seen.lock().await.len(), 1);
    sqlx::query("UPDATE proxies SET enabled=false WHERE id=$1")
        .bind(proxy_id)
        .execute(&f.h.state.pool)
        .await
        .unwrap();
    assert!(
        !edit_request(&f, &edit_payload("openai"))
            .send()
            .await
            .unwrap()
            .status()
            .is_success()
    );
    assert_eq!(f.mock.seen.lock().await.len(), 1);
    f.finish().await;
}

async fn enable_conversation(f: &Fixture, max_turns: u8) {
    let mut image = config(f.provider, 101);
    image["max_images"] = json!(1);
    image["editing"] = json!({"max_input_images":4,"masks":false});
    image["variants"][0]["edit_price_micros"] = json!(203);
    image["conversation"] = json!({"max_turns":max_turns});
    if f.provider == "openai" {
        image["responses"] = json!({"tool_model":"fixture-image-tool"});
    }
    let (status, result, _) =
        f.h.request(
            "PATCH",
            "/api/models/image-fixture",
            json!({"config":{"image_generation":image}}),
            Some(&f.cookie),
            Some(&f.csrf),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    sqlx::query("UPDATE settings SET value=value||'{\"log_bodies\":true}'::jsonb WHERE key='site'")
        .execute(&f.h.state.pool)
        .await
        .unwrap();
}
fn response_image(id: &str) -> Value {
    json!({"id":id,"status":"completed","output":[{"type":"image_generation_call","id":"ig_fixture","status":"completed","result":png(64)}],"usage":{"input_tokens":90000,"output_tokens":90000}})
}
fn response_payload() -> Value {
    json!({"model":"image-fixture","input":"A green leaf","tools":[{"type":"image_generation"}]})
}
fn conversation_request(f: &Fixture, body: &Value) -> reqwest::RequestBuilder {
    if f.provider == "openai" {
        f.client()
            .post(format!("{}/v1/responses", f.app.url))
            .bearer_auth(&f.token)
            .json(body)
    } else {
        f.request(body.clone())
    }
}

#[tokio::test]
async fn responses_images_continue_with_owned_route_and_separate_edit_price() {
    let f = Fixture::new("openai").await;
    enable_conversation(&f, 3).await;
    f.mock.reply.lock().await.body = response_image("resp_image_first");
    let response = conversation_request(&f, &response_payload())
        .header("idempotency-key", "response-first")
        .send()
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        response.text().await.unwrap()
    );
    assert_eq!(
        response.json::<Value>().await.unwrap()["output"][0]["result"],
        png(64)
    );
    assert_eq!(f.row().await["billed_micros"], 152);
    assert_eq!(
        conversation_request(&f, &response_payload())
            .header("idempotency-key", "response-first")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    let mut body = response_payload();
    body["previous_response_id"] = json!("resp_image_first");
    body["input"] = json!("Make it blue");
    for (id, turn) in [("resp_image_second", 2), ("resp_image_third", 3)] {
        f.mock.reply.lock().await.body = response_image(id);
        let response = conversation_request(&f, &body).send().await.unwrap();
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "{}",
            response.text().await.unwrap()
        );
        let row = f.row().await;
        assert_eq!(row["billed_micros"], 305);
        assert_eq!(row["cost_micros"], 102);
        assert_eq!(row["price_snapshot"]["image"]["turn"], turn);
        assert_eq!(row["price_snapshot"]["image"]["operation"], "edit");
        assert_eq!(row["usage"]["images"], 1);
        assert!(!row["metadata"].to_string().contains("resp_image_first"));
        assert!(!row["metadata"].to_string().contains(&png(64)));
        body["previous_response_id"] = json!(id);
    }
    let denied = conversation_request(&f, &body).send().await.unwrap();
    assert_eq!(denied.status(), StatusCode::BAD_REQUEST);
    let seen = f.mock.seen.lock().await;
    assert_eq!(seen.len(), 3);
    for (i, item) in seen.iter().enumerate() {
        assert_eq!(item["path"], "/v1/responses");
        assert_eq!(item["body"]["model"], "upstream-image");
        assert_eq!(item["body"]["tools"][0]["model"], "fixture-image-tool");
        assert_eq!(
            item["body"]["tools"][0]["action"],
            if i == 0 { "generate" } else { "edit" }
        );
        assert_eq!(
            item["body"]["tool_choice"],
            json!({"type":"image_generation"})
        );
        assert_eq!(item["body"]["max_tool_calls"], 1);
        assert_eq!(item["body"]["parallel_tool_calls"], false);
        assert_eq!(item["authorization"], seen[0]["authorization"]);
    }
    drop(seen);
    let balance: (i64, i64) =
        sqlx::query_as("SELECT balance_micros,reserved_micros FROM users WHERE id=$1")
            .bind(f.user)
            .fetch_one(&f.h.state.pool)
            .await
            .unwrap();
    assert_eq!(balance, (1_000_000 - 762, 0));
    f.finish().await;
}

#[tokio::test]
async fn responses_image_history_rejects_other_owners_keys_tools_and_unsuccessful_requests() {
    let f = Fixture::new("openai").await;
    enable_conversation(&f, 3).await;
    f.mock.reply.lock().await.body = response_image("resp_owned_image");
    assert_eq!(
        conversation_request(&f, &response_payload())
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let mut body = response_payload();
    body["previous_response_id"] = json!("resp_owned_image");
    for user in [f.user, f.h.user("another_image_owner", 100000).await] {
        let token = crypto::token("other-image-key-");
        sqlx::query("INSERT INTO api_keys(id,user_id,name,key_hash,prefix,tail,model_patterns) VALUES($1,$2,'other',$3,'test','test','[\"*\"]')").bind(Uuid::new_v4()).bind(user).bind(crypto::digest(&token)).execute(&f.h.state.pool).await.unwrap();
        let response = f
            .client()
            .post(format!("{}/v1/responses", f.app.url))
            .bearer_auth(token)
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
    // Session ownership is separate from an API key even for the same user.
    let (status,_,_)=f.h.request("POST","/api/play",json!({"protocol":"responses","user_id":f.user,"model":"image-fixture","input":"change","tools":[{"type":"image_generation"}],"previous_response_id":"resp_owned_image"}),Some(&f.cookie),Some(&f.csrf)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    sqlx::query("UPDATE models SET config=jsonb_set(config,'{image_generation,responses,tool_model}','\"changed-tool\"') WHERE name='image-fixture'").execute(&f.h.state.pool).await.unwrap();
    assert_eq!(
        conversation_request(&f, &body)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    sqlx::query("UPDATE models SET config=jsonb_set(config,'{image_generation,responses,tool_model}','\"fixture-image-tool\"') WHERE name='image-fixture'").execute(&f.h.state.pool).await.unwrap();
    sqlx::query("UPDATE requests SET status='uncertain' WHERE id=(SELECT request_id FROM upstream_responses WHERE response_id='resp_owned_image')").execute(&f.h.state.pool).await.unwrap();
    assert_eq!(
        conversation_request(&f, &body)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(f.mock.seen.lock().await.len(), 1);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM requests")
            .fetch_one(&f.h.state.pool)
            .await
            .unwrap(),
        1
    );
    f.finish().await;
}

#[tokio::test]
async fn responses_images_validate_inputs_tool_limits_and_complete_outputs() {
    let f = Fixture::new("openai").await;
    enable_conversation(&f, 3).await;
    let mut edit = response_payload();
    edit["input"] = json!([{"role":"user","content":[{"type":"input_text","text":"Edit this leaf"},{"type":"input_image","image_url":format!("data:image/png;base64,{}",png(64))}]}]);
    f.mock.reply.lock().await.body = response_image("resp_reference_image");
    let response = conversation_request(&f, &edit).send().await.unwrap();
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        response.text().await.unwrap()
    );
    assert_eq!(f.row().await["billed_micros"], 305);
    assert_eq!(f.row().await["price_snapshot"]["image"]["input_images"], 1);
    assert_eq!(f.mock.seen.lock().await[0]["body"]["input"], edit["input"]);
    for (pointer, value) in [
        (
            "/tools",
            json!([{"type":"image_generation"},{"type":"web_search"}]),
        ),
        ("/tools/0/model", json!("unpriced-tool")),
        ("/tools/0/action", json!("generate")),
        ("/tools/0/size", json!("auto")),
        ("/max_tool_calls", json!(2)),
        ("/parallel_tool_calls", json!(true)),
        ("/tool_choice", json!("auto")),
        ("/stream", json!(true)),
        ("/store", json!(false)),
        ("/max_output_tokens", json!(999999)),
        (
            "/input/0/content/1/image_url",
            json!("https://example.test/image.png"),
        ),
        (
            "/input/0/content/1/image_url",
            json!("data:image/png;base64,YWJj"),
        ),
    ] {
        let mut invalid = edit.clone();
        if let Some(slot) = invalid.pointer_mut(pointer) {
            *slot = value;
        } else {
            invalid[pointer.trim_start_matches('/')] = value;
        }
        let response = conversation_request(&f, &invalid).send().await.unwrap();
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "{pointer}: {}",
            response.text().await.unwrap()
        );
    }
    assert_eq!(f.mock.seen.lock().await.len(), 1);
    let mut bad = response_image("resp_bad");
    bad["status"] = json!("incomplete");
    let mut no_image = response_image("resp_bad");
    no_image["output"] = json!([]);
    let mut multiple = response_image("resp_bad");
    let extra = multiple["output"][0].clone();
    multiple["output"].as_array_mut().unwrap().push(extra);
    let mut wrong = response_image("resp_bad");
    wrong["output"][0]["result"] = json!(png(128));
    let mut failed = response_image("resp_bad");
    failed["output"][0]["status"] = json!("in_progress");
    for output in [bad, no_image, multiple, wrong, failed] {
        let count = f.mock.seen.lock().await.len();
        f.mock.reply.lock().await.body = output;
        let response = conversation_request(&f, &response_payload())
            .send()
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::BAD_GATEWAY,
            "{}",
            response.text().await.unwrap()
        );
        assert_eq!(f.mock.seen.lock().await.len(), count + 1);
        assert_eq!(f.row().await["billed_micros"], 0);
        assert_eq!(f.row().await["status"], "uncertain");
    }
    f.finish().await;
}

#[tokio::test]
async fn gemini_image_conversation_preserves_all_parts_and_enforces_history_limits() {
    let f = Fixture::new("gemini").await;
    enable_conversation(&f, 3).await;
    let mut body = payload("gemini");
    let response = conversation_request(&f, &body).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let mut content = response.json::<Value>().await.unwrap()["candidates"][0]["content"].clone();
    content["parts"].as_array_mut().unwrap().insert(0,json!({"thought":true,"text":"fixture thought","thoughtSignature":"opaque-private-signature"}));
    content["parts"]
        .as_array_mut()
        .unwrap()
        .push(json!({"thoughtSignature":"opaque-signature-only"}));
    body["contents"].as_array_mut().unwrap().extend([
        content.clone(),
        json!({"role":"user","parts":[{"text":"Make it blue"}]}),
    ]);
    let response = conversation_request(&f, &body).send().await.unwrap();
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        response.text().await.unwrap()
    );
    assert_eq!(f.mock.seen.lock().await[1]["body"]["contents"][1], content);
    let row = f.row().await;
    assert_eq!(row["billed_micros"], 305);
    assert_eq!(row["usage"]["turn"], 2);
    assert_eq!(row["price_snapshot"]["image"]["input_images"], 1);
    assert!(
        !row["metadata"]
            .to_string()
            .contains("opaque-private-signature")
    );
    assert!(!row["metadata"].to_string().contains("fixture-signature"));
    assert!(!row["metadata"].to_string().contains(&png(1024)));
    for (pointer, value) in [
        ("/contents/1/role", json!("user")),
        ("/contents/2/role", json!("model")),
        ("/contents/1/parts/0/thoughtSignature", json!(17)),
        (
            "/contents/0/parts/0/thoughtSignature",
            json!("user-cannot-supply-signature"),
        ),
        ("/contents/1/parts/2/inlineData/data", json!("YWJj")),
    ] {
        let mut invalid = body.clone();
        if let Some(slot) = invalid.pointer_mut(pointer) {
            *slot = value;
        } else {
            invalid["contents"][0]["parts"][0]["thoughtSignature"] = value;
        }
        assert_eq!(
            conversation_request(&f, &invalid)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::BAD_REQUEST,
            "{pointer}"
        );
    }
    let mut over = body.clone();
    over["contents"].as_array_mut().unwrap().extend([
        content.clone(),
        json!({"role":"user","parts":[{"text":"again"}]}),
        content,
        json!({"role":"user","parts":[{"text":"again"}]}),
    ]);
    assert_eq!(
        conversation_request(&f, &over)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(f.mock.seen.lock().await.len(), 2);
    sqlx::query("UPDATE models SET config=config #- '{image_generation,conversation}' WHERE name='image-fixture'").execute(&f.h.state.pool).await.unwrap();
    assert_eq!(
        conversation_request(&f, &body)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    f.finish().await;
}

#[tokio::test]
async fn image_conversation_cancellation_releases_funds_and_cannot_be_continued() {
    for provider in ["openai", "gemini"] {
        let f = Fixture::new(provider).await;
        enable_conversation(&f, 3).await;
        if provider == "openai" {
            f.mock.reply.lock().await.body = response_image("resp_cancelled_image");
        }
        f.mock.reply.lock().await.delay = true;
        let mut request = Request::builder()
            .method("POST")
            .uri(if provider == "openai" {
                "/v1/responses"
            } else {
                "/v1beta/models/image-fixture:generateContent"
            })
            .header("authorization", format!("Bearer {}", f.token))
            .header("content-type", "application/json")
            .body(Body::from(
                if provider == "openai" {
                    response_payload()
                } else {
                    payload(provider)
                }
                .to_string(),
            ))
            .unwrap();
        request.extensions_mut().insert(ConnectInfo(
            "127.0.0.1:10000".parse::<SocketAddr>().unwrap(),
        ));
        let task = tokio::spawn(f.h.router.clone().oneshot(request));
        tokio::time::timeout(Duration::from_secs(2), f.mock.entered.notified())
            .await
            .unwrap();
        task.abort();
        let _ = task.await;
        for _ in 0..40 {
            if f.row().await["finished_at"].is_string() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert_eq!(f.row().await["billed_micros"], 0);
        assert_eq!(f.row().await["status"], "uncertain");
        let reserved: i64 = sqlx::query_scalar("SELECT reserved_micros FROM users WHERE id=$1")
            .bind(f.user)
            .fetch_one(&f.h.state.pool)
            .await
            .unwrap();
        assert_eq!(reserved, 0);
        assert_eq!(f.mock.seen.lock().await.len(), 1);
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM upstream_responses")
                .fetch_one(&f.h.state.pool)
                .await
                .unwrap(),
            0
        );
        f.mock.release.notify_one();
        f.finish().await;
    }
}

#[tokio::test]
async fn responses_image_continuation_rejects_model_changes_revoked_keys_and_id_collisions() {
    let f = Fixture::new("openai").await;
    enable_conversation(&f, 3).await;
    f.mock.reply.lock().await.body = response_image("resp_route_owner");
    assert_eq!(
        conversation_request(&f, &response_payload())
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let original = f.row().await;
    let model: Value =
        sqlx::query_scalar("SELECT to_jsonb(m) FROM models m WHERE name='image-fixture'")
            .fetch_one(&f.h.state.pool)
            .await
            .unwrap();
    let (status,result,_)=f.h.request("POST","/api/models",json!({"name":"different-image-model","group_id":f.group,"prices":model["prices"],"capabilities":model["capabilities"],"config":model["config"],"routes":model["routes"]}),Some(&f.cookie),Some(&f.csrf)).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    sqlx::query("UPDATE api_keys SET model_patterns='[\"*\"]' WHERE id=$1")
        .bind(f.key)
        .execute(&f.h.state.pool)
        .await
        .unwrap();
    let mut body = response_payload();
    body["previous_response_id"] = json!("resp_route_owner");
    body["model"] = json!("different-image-model");
    assert_eq!(
        conversation_request(&f, &body)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    body["model"] = json!("image-fixture");
    sqlx::query("UPDATE channel_keys SET enabled=false WHERE id=(SELECT channel_key_id FROM upstream_responses WHERE response_id='resp_route_owner')").execute(&f.h.state.pool).await.unwrap();
    assert_eq!(
        conversation_request(&f, &body)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(
        f.mock.seen.lock().await.len(),
        1,
        "continuation must never switch to the other enabled key"
    );
    assert_eq!(f.row().await["billed_micros"], 0);
    sqlx::query("UPDATE channel_keys SET enabled=true WHERE channel_id=$1")
        .bind(f.channel)
        .execute(&f.h.state.pool)
        .await
        .unwrap();
    // The mock reuses an existing response ID for a different request: no new paid success.
    assert_eq!(
        conversation_request(&f, &body)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_GATEWAY
    );
    for _ in 0..40 {
        if f.row().await["finished_at"].is_string() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(f.row().await["billed_micros"], 0);
    let stored: Uuid = sqlx::query_scalar(
        "SELECT request_id FROM upstream_responses WHERE response_id='resp_route_owner'",
    )
    .fetch_one(&f.h.state.pool)
    .await
    .unwrap();
    assert_eq!(stored.to_string(), original["id"].as_str().unwrap());
    assert_eq!(f.mock.seen.lock().await.len(), 2);
    f.finish().await;
}

#[tokio::test]
async fn responses_image_configuration_and_plain_text_limits_are_enforced() {
    let f = Fixture::new("openai").await;
    enable_conversation(&f, 3).await;
    let original: Value = sqlx::query_scalar(
        "SELECT config->'image_generation' FROM models WHERE name='image-fixture'",
    )
    .fetch_one(&f.h.state.pool)
    .await
    .unwrap();
    for (pointer, value) in [
        ("/max_images", json!(2)),
        ("/responses/tool_model", json!("bad\nmodel")),
        ("/conversation/max_turns", json!(5)),
        ("/editing/masks", json!(true)),
        ("/editing", Value::Null),
    ] {
        let mut invalid = original.clone();
        *invalid.pointer_mut(pointer).unwrap() = value;
        let (status, _, _) =
            f.h.request(
                "PATCH",
                "/api/models/image-fixture",
                json!({"config":{"image_generation":invalid}}),
                Some(&f.cookie),
                Some(&f.csrf),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{pointer}");
    }
    sqlx::query("UPDATE models SET config=config-'image_generation',capabilities='[]' WHERE name='image-fixture'").execute(&f.h.state.pool).await.unwrap();
    let response = conversation_request(
        &f,
        &json!({"model":"image-fixture","input":"a".repeat(2*1024*1024)}),
    )
    .send()
    .await
    .unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert!(f.mock.seen.lock().await.is_empty());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM requests")
            .fetch_one(&f.h.state.pool)
            .await
            .unwrap(),
        0
    );
    f.finish().await;
}

async fn enable_simple(f: &Fixture, edit_price: Option<i64>) {
    let mut image = json!({"provider":f.provider,"mode":"passthrough","price_micros":101,"max_images":if f.provider=="openai" {4}else{1}});
    if let Some(price) = edit_price {
        image["edit_price_micros"] = json!(price);
    }
    let (status, result, _) =
        f.h.request(
            "PATCH",
            "/api/models/image-fixture",
            json!({"config":{"image_generation":image}}),
            Some(&f.cookie),
            Some(&f.csrf),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(
        result["item"]["config"]["image_generation"]["mode"],
        "passthrough"
    );
    sqlx::query("UPDATE settings SET value=value||'{\"log_bodies\":true}'::jsonb WHERE key='site'")
        .execute(&f.h.state.pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn simple_images_preserve_parameters_and_charge_uniform_price_without_defaults() {
    let f = Fixture::new("openai").await;
    enable_simple(&f, None).await;
    for (index, extra) in [
        json!({}),
        json!({"size":"auto","quality":"auto","vendor_options":{"style":"ink"},"price_micros":0}),
        json!({"size":"1536x1024","quality":"future-quality","seed":42}),
    ]
    .into_iter()
    .enumerate()
    {
        let mut body = json!({"model":"image-fixture","prompt":"A green leaf","n":2});
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let id = format!("simple-native-{index}");
        let response = f
            .request(body.clone())
            .header("idempotency-key", &id)
            .send()
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "{}",
            response.text().await.unwrap()
        );
        let row = f.row().await;
        assert_eq!(row["billed_micros"], 152);
        assert_eq!(row["cost_micros"], 51);
        assert_eq!(row["reserved_micros"], 303);
        assert_eq!(row["price_snapshot"]["image"]["passthrough"], true);
        assert_eq!(row["usage"]["images"], 1);
        let mut expected = body.clone();
        expected["model"] = json!("upstream-image");
        assert_eq!(f.mock.seen.lock().await.last().unwrap()["body"], expected);
        assert_eq!(
            f.request(body)
                .header("idempotency-key", &id)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::CONFLICT
        );
    }
    let mut edit = edit_payload("openai");
    edit.as_object_mut().unwrap().remove("size");
    edit.as_object_mut().unwrap().remove("quality");
    let response = edit_request(&f, &edit).send().await.unwrap();
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        response.text().await.unwrap()
    );
    assert_eq!(f.row().await["billed_micros"], 152);
    assert_eq!(
        f.row().await["price_snapshot"]["image"]["operation"],
        "edit"
    );
    enable_simple(&f, Some(203)).await;
    assert_eq!(
        edit_request(&f, &edit).send().await.unwrap().status(),
        StatusCode::OK
    );
    assert_eq!(f.row().await["billed_micros"], 305);
    let calls = f.mock.seen.lock().await.len();
    for body in [
        json!({"model":"image-fixture","prompt":"leaf","n":5}),
        json!({"model":"image-fixture","prompt":"leaf","stream":true}),
        json!({"model":"image-fixture","prompt":"leaf","response_format":"url"}),
    ] {
        assert_eq!(
            f.request(body).send().await.unwrap().status(),
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(f.mock.seen.lock().await.len(), calls);
    f.finish().await;
}

#[tokio::test]
async fn simple_responses_tools_are_caller_supplied_and_continuations_remain_owned() {
    let f = Fixture::new("openai").await;
    enable_simple(&f, None).await;
    let mut body = response_payload();
    body["tools"][0]["size"] = json!("auto");
    body["tools"][0]["vendor_option"] = json!("unchanged");
    body["metadata"] = json!({"custom":"preserved"});
    body["tool_choice"] = json!("auto");
    for turn in 1..=4 {
        let id = format!("resp_simple_{turn}");
        f.mock.reply.lock().await.body = response_image(&id);
        let response = conversation_request(&f, &body).send().await.unwrap();
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "{}",
            response.text().await.unwrap()
        );
        let row = f.row().await;
        assert_eq!(row["billed_micros"], 152);
        assert_eq!(row["price_snapshot"]["image"]["turn"], turn);
        assert!(!row["metadata"].to_string().contains(&png(64)));
        assert!(!row["metadata"].to_string().contains("resp_simple_"));
        let seen = f.mock.seen.lock().await;
        let request = &seen.last().unwrap()["body"];
        assert_eq!(request["tools"], body["tools"]);
        assert_eq!(request["metadata"], body["metadata"]);
        assert!(request["tools"][0].get("model").is_none());
        assert!(request["tools"][0].get("quality").is_none());
        assert!(request.get("max_output_tokens").is_none());
        assert_eq!(request["max_tool_calls"], 1);
        assert_eq!(
            seen.last().unwrap()["authorization"],
            seen[0]["authorization"]
        );
        drop(seen);
        if turn == 1 {
            let mut denied = body.clone();
            denied["previous_response_id"] = json!(&id);
            denied["tools"][0]["model"] = json!("changed-tool");
            assert_eq!(
                conversation_request(&f, &denied)
                    .send()
                    .await
                    .unwrap()
                    .status(),
                StatusCode::BAD_REQUEST
            );
            let other = crypto::token("other-image-key-");
            let other_id = Uuid::new_v4();
            sqlx::query("INSERT INTO api_keys(id,user_id,name,key_hash,prefix,tail,model_patterns,rpm) VALUES($1,$2,'other-image-key',$3,'test','test','[\"image-fixture\"]',1000)").bind(other_id).bind(f.user).bind(crypto::digest(&other)).execute(&f.h.state.pool).await.unwrap();
            denied["tools"][0].as_object_mut().unwrap().remove("model");
            let response = f
                .client()
                .post(format!("{}/v1/responses", f.app.url))
                .bearer_auth(other)
                .json(&denied)
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        }
        body["previous_response_id"] = json!(id);
    }
    assert_eq!(
        conversation_request(&f, &body)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    for extra in [
        json!({"max_tool_calls":2}),
        json!({"background":true}),
        json!({"conversation":"foreign"}),
        json!({"tools":[{"type":"web_search"},{"type":"image_generation"}]}),
        json!({"tools":[{"type":"image_generation","input_image_mask":{"file_id":"foreign-file"}}]}),
        json!({"tools":[{"type":"image_generation","n":2}]}),
    ] {
        let mut request = response_payload();
        request
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        assert_eq!(
            conversation_request(&f, &request)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(f.mock.seen.lock().await.len(), 4);
    f.finish().await;
}

#[tokio::test]
async fn simple_gemini_preserves_generation_options_and_signed_history_without_spec_registration() {
    let f = Fixture::new("gemini").await;
    enable_simple(&f, None).await;
    let mut body = payload("gemini");
    body["generationConfig"]["imageConfig"] =
        json!({"imageSize":"FUTURE","aspectRatio":"7:5","vendorOption":"native"});
    body["generationConfig"]["thinkingConfig"] = json!({"includeThoughts":true});
    for turn in 1..=2 {
        let response = f.request(body.clone()).send().await.unwrap();
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "{}",
            response.text().await.unwrap()
        );
        let result: Value = response.json().await.unwrap();
        assert_eq!(f.row().await["billed_micros"], 152);
        assert_eq!(f.row().await["price_snapshot"]["image"]["turn"], turn);
        let seen = f.mock.seen.lock().await;
        assert_eq!(
            seen.last().unwrap()["body"]["generationConfig"],
            body["generationConfig"]
        );
        assert_eq!(seen.last().unwrap()["body"]["contents"], body["contents"]);
        drop(seen);
        body["contents"].as_array_mut().unwrap().extend([
            result["candidates"][0]["content"].clone(),
            json!({"role":"user","parts":[{"text":"Make it blue"}]}),
        ]);
    }
    let row = f.row().await;
    assert!(!row["metadata"].to_string().contains("fixture-signature"));
    let bare = json!({"contents":[{"parts":[{"text":"A leaf"}]}]});
    assert_eq!(
        f.request(bare).send().await.unwrap().status(),
        StatusCode::OK
    );
    assert!(
        f.mock.seen.lock().await.last().unwrap()["body"]
            .get("generationConfig")
            .is_none()
    );
    let calls = f.mock.seen.lock().await.len();
    body["tools"] = json!([{"googleSearch":{}}]);
    assert_eq!(
        f.request(body).send().await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(f.mock.seen.lock().await.len(), calls);
    f.finish().await;
}

#[tokio::test]
async fn simple_images_failures_keep_funds_and_legacy_configuration_remains_strict() {
    let f = Fixture::new("openai").await;
    let invalid = [
        json!({"provider":"openai","mode":"passthrough"}),
        json!({"provider":"openai","mode":"passthrough","price_micros":-1}),
        json!({"provider":"openai","mode":"passthrough","price_micros":101,"conversation":{"max_turns":4}}),
    ];
    for image in invalid {
        let (status, result, _) =
            f.h.request(
                "PATCH",
                "/api/models/image-fixture",
                json!({"config":{"image_generation":image}}),
                Some(&f.cookie),
                Some(&f.csrf),
            )
            .await;
        assert!(status.is_client_error(), "{result}");
    }
    let body = json!({"model":"image-fixture","prompt":"leaf","size":"auto"});
    assert_eq!(
        f.request(body.clone()).send().await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    enable_simple(&f, None).await;
    for (status, result) in [
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"error":{"message":"failed"}}),
        ),
        (
            StatusCode::OK,
            json!({"data":[{"b64_json":"broken-image"}]}),
        ),
        (StatusCode::OK, json!({"data":[]})),
    ] {
        {
            let mut reply = f.mock.reply.lock().await;
            reply.status = status;
            reply.body = result;
        }
        let count = f.mock.seen.lock().await.len();
        let response = f.request(body.clone()).send().await.unwrap();
        assert!(response.status().is_server_error());
        assert_eq!(f.mock.seen.lock().await.len(), count + 1);
        assert_eq!(f.row().await["billed_micros"], 0);
        let reserved: i64 = sqlx::query_scalar("SELECT reserved_micros FROM users WHERE id=$1")
            .bind(f.user)
            .fetch_one(&f.h.state.pool)
            .await
            .unwrap();
        assert_eq!(reserved, 0);
    }
    // Switching back explicitly restores the old exact-specification behavior.
    let (status, _, _) =
        f.h.request(
            "PATCH",
            "/api/models/image-fixture",
            json!({"config":{"image_generation":config("openai",101)}}),
            Some(&f.cookie),
            Some(&f.csrf),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        f.request(body).send().await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    f.finish().await;
}

#[tokio::test]
async fn simple_image_prices_are_snapshotted_and_cancellation_refunds_without_replay() {
    let f = Fixture::new("openai").await;
    enable_simple(&f, None).await;
    f.mock.reply.lock().await.delay = true;
    let pending = tokio::spawn(
        f.request(json!({"model":"image-fixture","prompt":"leaf","n":1}))
            .send(),
    );
    tokio::time::timeout(Duration::from_secs(2), f.mock.entered.notified())
        .await
        .unwrap();
    let (status,result,_)=f.h.request("PATCH","/api/models/image-fixture",json!({"config":{"image_generation":{"provider":"openai","mode":"passthrough","price_micros":9999}}}),Some(&f.cookie),Some(&f.csrf)).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    f.mock.release.notify_one();
    assert_eq!(pending.await.unwrap().unwrap().status(), StatusCode::OK);
    assert_eq!(f.row().await["billed_micros"], 152);
    assert_eq!(
        f.row().await["price_snapshot"]["image"]["price_micros"],
        101
    );
    let mut request = Request::builder()
        .method("POST")
        .uri("/v1/images/generations")
        .header("authorization", format!("Bearer {}", f.token))
        .header("content-type", "application/json")
        .body(Body::from(
            json!({"model":"image-fixture","prompt":"cancel this image"}).to_string(),
        ))
        .unwrap();
    request.extensions_mut().insert(ConnectInfo(
        "127.0.0.1:10000".parse::<SocketAddr>().unwrap(),
    ));
    let task = tokio::spawn(f.h.router.clone().oneshot(request));
    tokio::time::timeout(Duration::from_secs(2), f.mock.entered.notified())
        .await
        .unwrap();
    task.abort();
    let _ = task.await;
    for _ in 0..40 {
        if f.row().await["finished_at"].is_string() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(f.row().await["billed_micros"], 0);
    assert_eq!(f.row().await["status"], "uncertain");
    let reserved: i64 = sqlx::query_scalar("SELECT reserved_micros FROM users WHERE id=$1")
        .bind(f.user)
        .fetch_one(&f.h.state.pool)
        .await
        .unwrap();
    assert_eq!(reserved, 0);
    assert_eq!(f.mock.seen.lock().await.len(), 2);
    f.mock.release.notify_one();
    f.finish().await;
}

#[tokio::test]
async fn image_response_normalizes_data_uri_whitespace_unpadded_base64_and_inline_url() {
    let f = Fixture::new("openai").await;
    enable_simple(&f, None).await;
    let (status, _, _) =
        f.h.request(
            "POST",
            "/api/settings/site",
            json!({"log_bodies":true}),
            Some(&f.cookie),
            Some(&f.csrf),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let clean = png(64);
    let wrapped_unpadded = clean
        .trim_end_matches('=')
        .as_bytes()
        .chunks(64)
        .map(|chunk| std::str::from_utf8(chunk).unwrap())
        .collect::<Vec<_>>()
        .join("\r\n");
    for (label, reply_body) in [
        (
            "data_uri_in_b64_json",
            json!({"created":1,"data":[{"b64_json":format!("data:image/png;base64,{clean}")}]}),
        ),
        (
            "wrapped_unpadded_b64",
            json!({"created":1,"data":[{"b64_json":wrapped_unpadded}]}),
        ),
        (
            "inline_data_uri_in_url_field",
            json!({"created":1,"data":[{"url":format!("data:image/png;base64,{clean}")}]}),
        ),
    ] {
        f.mock.reply.lock().await.body = reply_body;
        let response = f
            .request(json!({"model":"image-fixture","prompt":"leaf","n":1}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{label}");
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["data"][0]["b64_json"], clean, "{label}");
        assert!(body["data"][0].get("url").is_none(), "{label}");
        assert_eq!(f.row().await["billed_micros"], 152, "{label}");
    }
    // A >64 KiB image payload still logs its redacted envelope instead of omitting the entire body.
    let mut big_img = image::RgbImage::new(512, 512);
    for (x, y, pixel) in big_img.enumerate_pixels_mut() {
        *pixel = image::Rgb([
            (x.wrapping_mul(37) ^ y) as u8,
            (y.wrapping_mul(53) ^ x) as u8,
            ((x + y).wrapping_mul(17)) as u8,
        ]);
    }
    let mut big_bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(big_img)
        .write_to(&mut big_bytes, image::ImageFormat::Png)
        .unwrap();
    let big_b64 = STANDARD.encode(big_bytes.into_inner());
    assert!(big_b64.len() > 65536);
    f.mock.reply.lock().await.body = json!({"created":77,"data":[{"b64_json":big_b64}]});
    let response = f
        .request(json!({"model":"image-fixture","prompt":"big","n":1}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let row = f.row().await;
    assert_eq!(row["metadata"]["response_body"]["created"], 77);
    assert_eq!(
        row["metadata"]["response_body"]["data"][0]["b64_json"],
        "[image omitted]"
    );
    assert!(!row["metadata"].to_string().contains(&big_b64[..64]));
    f.finish().await;

    // Gemini snake_case inline_data + image/jpg alias normalizes to standard inlineData.
    let g = Fixture::new("gemini").await;
    enable_simple(&g, None).await;
    let mut jpg_bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(64, 64)
        .write_to(&mut jpg_bytes, image::ImageFormat::Jpeg)
        .unwrap();
    let jpg_b64 = STANDARD.encode(jpg_bytes.into_inner());
    g.mock.reply.lock().await.body = json!({
        "candidates":[{
            "content":{"role":"model","parts":[{"inline_data":{"mime_type":"image/jpg","data":format!("{}\n", jpg_b64.trim_end_matches('='))}}]},
            "finishReason":"STOP"
        }]
    });
    let response = g.request(payload("gemini")).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = response.json().await.unwrap();
    let part = &body["candidates"][0]["content"]["parts"][0];
    assert_eq!(part["inlineData"]["mimeType"], "image/jpeg");
    assert_eq!(part["inlineData"]["data"], jpg_b64);
    assert!(part.get("inline_data").is_none());
    g.finish().await;
}

#[tokio::test]
async fn admin_sees_redacted_upstream_diagnostics_while_ordinary_users_only_see_client_error() {
    let f = Fixture::new("openai").await;
    enable_simple(&f, None).await;
    // Default errors setting: rewriting enabled, hide_url=true, keep_raw=false; log_bodies=true.
    let (status, _, _) =
        f.h.request(
            "POST",
            "/api/settings/errors",
            json!({"enabled":true,"hide_url":true,"keep_raw":false,"suffix":"（请求 ID：{request_id}）"}),
            Some(&f.cookie),
            Some(&f.csrf),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) =
        f.h.request(
            "POST",
            "/api/settings/site",
            json!({"log_bodies":true}),
            Some(&f.cookie),
            Some(&f.csrf),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (user_cookie, user_csrf, _) =
        f.h.login("image_caller@example.test", "ordinary-user-password-123")
            .await;

    // 1. HTTP 200 image response returning remote URL instead of b64_json.
    f.mock.reply.lock().await.status = StatusCode::OK;
    f.mock.reply.lock().await.body = json!({
        "created": 123,
        "data": [{"url": "https://cdn.pipi.test/out/img.png?token=signed-secret-999"}]
    });
    let play_resp = f
        .client()
        .post(format!("{}/api/play", f.app.url))
        .header("cookie", &user_cookie)
        .header("x-csrf-token", &user_csrf)
        .json(&json!({"protocol":"images","model":"image-fixture","prompt":"leaf","n":1,"stream":false}))
        .send()
        .await
        .unwrap();
    let play_status = play_resp.status();
    let req_id = play_resp
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .expect("error response must carry x-request-id")
        .to_owned();
    let play_body: Value = play_resp.json().await.unwrap();
    assert_eq!(play_status, StatusCode::BAD_GATEWAY, "{play_body}");
    let client_msg = play_body["error"]["message"].as_str().unwrap_or("");
    assert!(client_msg.contains(&req_id), "{play_body}");
    for forbidden in [
        "cdn.pipi.test",
        "signed-secret-999",
        "response_format",
        "b64_json",
    ] {
        assert!(!play_body.to_string().contains(forbidden), "{play_body}");
    }

    // Ordinary user cannot see upstream_error, upstream_status, error_rule_name, or response_body.
    for path in [
        format!("/api/logs/{req_id}"),
        format!("/api/logs/{req_id}?mode=mine"),
    ] {
        let (st, detail, _) =
            f.h.request("GET", &path, Value::Null, Some(&user_cookie), None)
                .await;
        assert_eq!(st, StatusCode::OK, "{detail}");
        assert_eq!(detail["attempts"], json!([]));
        let meta = detail["item"]["metadata"].as_object().unwrap();
        for key in [
            "upstream_error",
            "upstream_status",
            "error_rule_name",
            "response_body",
            "request_body",
        ] {
            assert!(!meta.contains_key(key), "ordinary user saw {key}: {detail}");
        }
        assert!(!detail.to_string().contains("cdn.pipi.test"), "{detail}");
        assert!(
            !detail.to_string().contains("signed-secret-999"),
            "{detail}"
        );
    }

    // Admin sees redacted upstream diagnostic & redacted response_body even with keep_raw=false.
    let (st, admin_detail, _) =
        f.h.request(
            "GET",
            &format!("/api/logs/{req_id}"),
            Value::Null,
            Some(&f.cookie),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{admin_detail}");
    let upstream_err = admin_detail["item"]["metadata"]["upstream_error"]
        .as_str()
        .expect("admin must receive metadata.upstream_error");
    assert!(upstream_err.contains("HTTP 200"), "{upstream_err}");
    assert!(upstream_err.contains("b64_json"), "{upstream_err}");
    assert!(upstream_err.contains("response_format"), "{upstream_err}");
    assert!(
        !upstream_err.contains("signed-secret-999"),
        "{upstream_err}"
    );
    assert_eq!(admin_detail["item"]["metadata"]["upstream_status"], 200);
    assert!(admin_detail["item"]["metadata"]["error_rule_name"].is_string());
    assert_eq!(
        admin_detail["item"]["metadata"]["response_body"]["data"][0]["url"],
        "[upstream]"
    );
    assert!(
        !admin_detail.to_string().contains("signed-secret-999"),
        "{admin_detail}"
    );

    // Admin viewing in personal mode (?mode=mine) mirrors ordinary user isolation.
    let (st, admin_mine, _) =
        f.h.request(
            "GET",
            &format!("/api/logs/{req_id}?mode=mine"),
            Value::Null,
            Some(&f.cookie),
            None,
        )
        .await;
    assert_eq!(
        st,
        StatusCode::NOT_FOUND,
        "not owned by admin: {admin_mine}"
    );

    // 2. Non-2xx upstream error echoing opaque channel secret, api_key, Bearer token, URL auth/query, and embedded PNG.
    sqlx::query("UPDATE users SET balance_micros=1000000 WHERE email='admin@example.test'")
        .execute(&f.h.state.pool)
        .await
        .unwrap();
    let sample_png = png(64);
    {
        let mut reply = f.mock.reply.lock().await;
        reply.status = StatusCode::INTERNAL_SERVER_ERROR;
        reply.body = json!({
            "error": {
                "message": format!(
                    "upstream boom echo1=image-fixture-secret echo2=image-fixture-second-secret api_key=opaque-inline-key Bearer super-secret-tok https://u:p@api.vendor.test/v1?sig=qs data:image/png;base64,{sample_png}"
                )
            }
        });
    }
    let play_resp = f
        .client()
        .post(format!("{}/api/play", f.app.url))
        .header("cookie", &f.cookie)
        .header("x-csrf-token", &f.csrf)
        .json(&json!({"protocol":"images","model":"image-fixture","prompt":"leaf","n":1,"stream":false}))
        .send()
        .await
        .unwrap();
    let play_status = play_resp.status();
    let req_id_header = play_resp
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let play_body: Value = play_resp.json().await.unwrap();
    assert_eq!(play_status, StatusCode::BAD_GATEWAY, "{play_body}");
    let admin_req_id = req_id_header
        .unwrap_or_else(|| panic!("admin play error must carry x-request-id: {play_body}"));
    let sent_secret = f
        .mock
        .seen
        .lock()
        .await
        .last()
        .and_then(|v| v["authorization"].as_str())
        .and_then(|v| v.strip_prefix("Bearer "))
        .expect("upstream request must carry Bearer secret")
        .to_owned();
    assert!(
        !play_body.to_string().contains("upstream boom"),
        "{play_body}"
    );
    let (st, admin_detail, _) =
        f.h.request(
            "GET",
            &format!("/api/logs/{admin_req_id}"),
            Value::Null,
            Some(&f.cookie),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{admin_detail}");
    let upstream_err = admin_detail["item"]["metadata"]["upstream_error"]
        .as_str()
        .expect("admin must see redacted 500 upstream error");
    assert!(upstream_err.contains("HTTP 500"), "{upstream_err}");
    assert!(upstream_err.contains("upstream boom"), "{upstream_err}");
    assert!(
        upstream_err.contains("https://api.vendor.test/v1"),
        "{upstream_err}"
    );
    for secret in [
        sent_secret.as_str(),
        "opaque-inline-key",
        "super-secret-tok",
        "u:p@",
        "sig=qs",
        sample_png.as_str(),
    ] {
        assert!(
            !upstream_err.contains(secret),
            "leaked {secret}: {upstream_err}"
        );
    }
    // Admin's own personal view (?mode=mine) hides admin diagnostics too.
    let (st, self_mine, _) =
        f.h.request(
            "GET",
            &format!("/api/logs/{admin_req_id}?mode=mine"),
            Value::Null,
            Some(&f.cookie),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{self_mine}");
    assert!(
        self_mine["item"]["metadata"]
            .get("upstream_error")
            .is_none(),
        "{self_mine}"
    );
    f.finish().await;
}
