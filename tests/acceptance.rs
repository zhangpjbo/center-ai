mod common;

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use center_ai::{
    billing::{self, Reservation},
    gateway::routing,
    models::Channel,
    state::AppState,
};
use common::Harness;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    task::JoinHandle,
};
use tower::ServiceExt;
use uuid::Uuid;

struct Session {
    cookie: String,
    csrf: String,
}

impl Session {
    async fn login(h: &Harness, email: &str, password: &str) -> Self {
        let (cookie, csrf, _) = h.login(email, password).await;
        Self { cookie, csrf }
    }

    async fn admin(h: &Harness) -> Self {
        Self::login(h, "admin@example.test", "test-admin-password-123").await
    }

    async fn call(
        &self,
        h: &Harness,
        method: &str,
        path: &str,
        body: Value,
        status: StatusCode,
    ) -> Value {
        let (actual, value, _) = h
            .request(method, path, body, Some(&self.cookie), Some(&self.csrf))
            .await;
        assert_eq!(actual, status, "{method} {path}: {value}");
        value
    }
}

#[tokio::test]
async fn announcements_filter_audience_visibility_and_enforce_single_pin() {
    let h = Harness::new().await;
    h.user("notice-viewer", 0).await;
    let admin = Session::admin(&h).await;
    let viewer = Session::login(
        &h,
        "notice-viewer@example.test",
        "ordinary-user-password-123",
    )
    .await;
    let mut ids = Vec::new();
    for (title, audience, enabled) in [
        ("public", "all", true),
        ("private-admin", "admin", true),
        ("hidden-public", "all", false),
    ] {
        let row = admin
            .call(
                &h,
                "POST",
                "/api/announcements",
                json!({"title":title,"body":"Persistent notice","audience":audience,"enabled":enabled,"pinned":true}),
                StatusCode::OK,
            )
            .await;
        ids.push(row["item"]["id"].as_str().unwrap().to_string());
    }
    let public = viewer
        .call(&h, "GET", "/api/announcements", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(public["total"], 1);
    assert_eq!(public["items"][0]["title"], "public");
    assert_eq!(public["items"][0]["pinned"], false);
    assert!(!public.to_string().contains("private-admin"));
    assert!(!public.to_string().contains("hidden-public"));
    let all = admin
        .call(&h, "GET", "/api/announcements", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(all["total"], 3);
    assert_eq!(
        all["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["pinned"] == true)
            .count(),
        1
    );
    for method in ["POST", "DELETE"] {
        viewer
            .call(
                &h,
                method,
                &format!("/api/announcements/{}", ids[0]),
                json!({"title":"forged","body":"not allowed"}),
                StatusCode::FORBIDDEN,
            )
            .await;
    }
    admin
        .call(
            &h,
            "POST",
            &format!("/api/announcements/{}", ids[2]),
            json!({"title":"published","body":"Now visible","enabled":true,"audience":"all","pinned":true}),
            StatusCode::OK,
        )
        .await;
    let public = viewer
        .call(&h, "GET", "/api/announcements", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(public["total"], 2);
    assert_eq!(public["items"][0]["title"], "published");
    viewer
        .call(
            &h,
            "POST",
            "/api/preferences",
            json!({"hide_banner":true}),
            StatusCode::OK,
        )
        .await;
    let owner_preferences = viewer
        .call(&h, "GET", "/api/preferences", Value::Null, StatusCode::OK)
        .await;
    let admin_preferences = admin
        .call(&h, "GET", "/api/preferences", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(owner_preferences["item"]["hide_banner"], true);
    assert!(admin_preferences["item"].get("hide_banner").is_none());
    h.finish().await;
}

fn png() -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(2, 2)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

async fn upload(h: &Harness, owner: &Session, shared: bool, status: StatusCode) -> Value {
    let request = Request::builder()
        .method("POST")
        .uri(format!("/api/assets?name=acceptance.png&shared={shared}"))
        .header("cookie", &owner.cookie)
        .header("x-csrf-token", &owner.csrf)
        .header("content-type", "image/png")
        .body(Body::from(png()))
        .unwrap();
    let response = h.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), status);
    serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
}

#[tokio::test]
async fn shared_assets_and_private_preferences_survive_fresh_application_state() {
    let mut h = Harness::new().await;
    h.user("asset-owner", 0).await;
    h.user("asset-other", 0).await;
    let admin = Session::admin(&h).await;
    let owner = Session::login(&h, "asset-owner@example.test", "ordinary-user-password-123").await;
    let other = Session::login(&h, "asset-other@example.test", "ordinary-user-password-123").await;
    upload(&h, &owner, true, StatusCode::FORBIDDEN).await;
    let shared = upload(&h, &admin, true, StatusCode::OK).await;
    let private = upload(&h, &owner, false, StatusCode::OK).await;
    let shared_url = shared["item"]["url"].as_str().unwrap();
    let private_url = private["item"]["url"].as_str().unwrap();
    other
        .call(&h, "GET", shared_url, Value::Null, StatusCode::OK)
        .await;
    for session in [&other, &admin] {
        session
            .call(&h, "GET", private_url, Value::Null, StatusCode::NOT_FOUND)
            .await;
        session
            .call(
                &h,
                "DELETE",
                private_url,
                Value::Null,
                StatusCode::NOT_FOUND,
            )
            .await;
    }
    other
        .call(&h, "DELETE", shared_url, Value::Null, StatusCode::NOT_FOUND)
        .await;
    let saved = json!({"background":{"global":shared["item"]["id"],"pages":{"user/wallet":private["item"]["id"]},"mask":30,"blur":2,"card":90},"style":{"theme":"dark","density":"compact"},"hide_banner":true});
    owner
        .call(
            &h,
            "POST",
            "/api/preferences",
            saved.clone(),
            StatusCode::OK,
        )
        .await;
    // Rebuild the connection pool, in-memory state and router while retaining only
    // the database and configured master key, just as a new process would.
    let config = (*h.state.config).clone();
    h.state.pool.close().await;
    h.state = AppState::connect(config).await.unwrap();
    center_ai::migrate(&h.state.pool).await.unwrap();
    center_ai::bootstrap(&h.state).await.unwrap();
    h.router = center_ai::router(h.state.clone());
    let restored = owner
        .call(&h, "GET", "/api/preferences", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(restored["item"], saved);
    let theirs = other
        .call(&h, "GET", "/api/preferences", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(theirs["item"], json!({}));
    let listed = other
        .call(&h, "GET", "/api/assets", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(listed["items"].as_array().unwrap().len(), 1);
    assert_eq!(listed["items"][0]["id"], shared["item"]["id"]);
    let request = Request::builder()
        .uri(private_url)
        .header("cookie", &owner.cookie)
        .body(Body::empty())
        .unwrap();
    let response = h.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-type"], "image/png");
    assert_eq!(
        response.into_body().collect().await.unwrap().to_bytes(),
        png()
    );
    owner
        .call(&h, "DELETE", private_url, Value::Null, StatusCode::OK)
        .await;
    other
        .call(&h, "GET", shared_url, Value::Null, StatusCode::OK)
        .await;
    h.finish().await;
}

#[tokio::test]
async fn crash_recovery_charges_sent_reservations_releases_unsent_and_is_idempotent() {
    let h = Harness::new().await;
    let user = h.user("recovery-owner", 1000).await;
    let owner = Session::login(
        &h,
        "recovery-owner@example.test",
        "ordinary-user-password-123",
    )
    .await;
    let created = owner
        .call(
            &h,
            "POST",
            "/api/keys",
            json!({"name":"recovery-key"}),
            StatusCode::OK,
        )
        .await;
    let key = Uuid::parse_str(created["item"]["id"].as_str().unwrap()).unwrap();
    let mut requests = Vec::new();
    for (sent, amount, streaming) in [(true, 300, true), (false, 200, false), (true, 100, false)] {
        let id = billing::reserve(
            &h.state.pool,
            Reservation {
                user_id: user,
                api_key_id: Some(key),
                model: "recovery-fixture",
                protocol: "chat",
                request_hash: "recovery-fixture",
                idempotency_key: None,
                amount_micros: amount,
                price_snapshot: json!({"rate_ppm":1_000_000}),
                metadata: json!({"sent_to_upstream":sent}),
                model_concurrency: 100,
            },
        )
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO request_attempts(request_id,attempt,reserved_cost_micros) VALUES($1,1,50)",
        )
        .bind(id)
        .execute(&h.state.pool)
        .await
        .unwrap();
        if streaming {
            sqlx::query("UPDATE requests SET status='streaming' WHERE id=$1")
                .bind(id)
                .execute(&h.state.pool)
                .await
                .unwrap();
        }
        requests.push(id);
    }
    assert_eq!(center_ai::jobs::recover(&h.state).await.unwrap(), 3);
    for (index, expected_status, amount, source) in [
        (0, "uncertain", 300, "recovery_reservation_estimate"),
        (1, "failed", 0, "not_sent"),
        // Sent, but the caller never received anything: free, still reviewed.
        (2, "uncertain", 0, "undelivered"),
    ] {
        let row: Value = sqlx::query_scalar("SELECT to_jsonb(r) FROM requests r WHERE id=$1")
            .bind(requests[index])
            .fetch_one(&h.state.pool)
            .await
            .unwrap();
        assert_eq!(row["status"], expected_status);
        assert_eq!(row["billed_micros"], amount);
        assert_eq!(row["usage"]["source"], source);
        assert_eq!(row["usage"]["requires_review"], index != 1);
    }
    let funds: (i64, i64, i64, i64) = sqlx::query_as("SELECT u.balance_micros,u.reserved_micros,k.used_micros,k.reserved_micros FROM users u JOIN api_keys k ON k.user_id=u.id WHERE k.id=$1")
        .bind(key).fetch_one(&h.state.pool).await.unwrap();
    assert_eq!(funds, (700, 0, 300, 0));
    let entries: (i64, i64) =
        sqlx::query_as("SELECT count(*),sum(amount_micros)::bigint FROM ledger WHERE user_id=$1")
            .bind(user)
            .fetch_one(&h.state.pool)
            .await
            .unwrap();
    assert_eq!(entries, (3, -300));
    let open: i64 =
        sqlx::query_scalar("SELECT count(*) FROM request_attempts WHERE finished_at IS NULL")
            .fetch_one(&h.state.pool)
            .await
            .unwrap();
    assert_eq!(open, 0);
    assert_eq!(center_ai::jobs::recover(&h.state).await.unwrap(), 0);
    let after: (i64, i64) =
        sqlx::query_as("SELECT count(*),sum(amount_micros)::bigint FROM ledger WHERE user_id=$1")
            .bind(user)
            .fetch_one(&h.state.pool)
            .await
            .unwrap();
    assert_eq!(after, entries);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT balance_micros FROM users WHERE id=$1")
            .bind(user)
            .fetch_one(&h.state.pool)
            .await
            .unwrap(),
        700
    );
    h.finish().await;
}

#[tokio::test]
async fn new_user_defaults_apply_to_both_creation_paths_without_rewriting_preferences() {
    let h = Harness::new().await;
    let admin = Session::admin(&h).await;
    let initial = admin
        .call(
            &h,
            "POST",
            "/api/users",
            json!({"email":"default-user@example.test","name":"Default","password":"ordinary-user-password-123"}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(initial["item"]["concurrency"], 6);
    assert_eq!(initial["item"]["notify_below_micros"], 5_000_000);
    assert_eq!(initial["item"]["balance_micros"], 0);
    let id = initial["item"]["id"].as_str().unwrap();
    admin
        .call(
            &h,
            "POST",
            "/api/settings/site",
            json!({"registration":true,"default_concurrency":8,"default_notify_below_micros":2_000_000,"default_balance_micros":12345}),
            StatusCode::OK,
        )
        .await;
    // This additive migration must not overwrite explicit site defaults or any
    // existing user row when applied to an established deployment.
    sqlx::raw_sql(include_str!("../migrations/0008_new_user_defaults.sql"))
        .execute(&h.state.pool)
        .await
        .unwrap();
    let next = admin
        .call(
            &h,
            "POST",
            "/api/users",
            json!({"email":"configured-user@example.test","name":"Configured","password":"ordinary-user-password-123"}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(next["item"]["concurrency"], 8);
    assert_eq!(next["item"]["notify_below_micros"], 2_000_000);
    assert_eq!(next["item"]["balance_micros"], 12345);
    let explicit = admin
        .call(
            &h,
            "POST",
            "/api/users",
            json!({"email":"explicit-user@example.test","name":"Explicit","password":"ordinary-user-password-123","concurrency":11}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(explicit["item"]["concurrency"], 11);
    assert_eq!(explicit["item"]["balance_micros"], 12345);
    let (status, registered, _) = h
        .request(
            "POST",
            "/api/auth/register",
            json!({"email":"registered-user@example.test","name":"Registered","password":"ordinary-user-password-123"}),
            None,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{registered}");
    assert_eq!(registered["user"]["concurrency"], 8);
    assert_eq!(registered["user"]["notify_below_micros"], 2_000_000);
    assert_eq!(registered["user"]["balance_micros"], 12345);
    for user in [&next["item"], &explicit["item"], &registered["user"]] {
        let (count, credited): (i64, i64) = sqlx::query_as(
            "SELECT count(*),sum(amount_micros)::bigint FROM ledger WHERE user_id=$1 AND kind='adjustment'",
        )
        .bind(Uuid::parse_str(user["id"].as_str().unwrap()).unwrap())
        .fetch_one(&h.state.pool)
        .await
        .unwrap();
        assert_eq!((count, credited), (1, 12345));
    }
    let unchanged = admin
        .call(
            &h,
            "GET",
            &format!("/api/users/{id}"),
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(unchanged["item"]["concurrency"], 6);
    assert_eq!(unchanged["item"]["notify_below_micros"], 5_000_000);
    assert_eq!(unchanged["item"]["balance_micros"], 0);
    admin
        .call(
            &h,
            "POST",
            "/api/users",
            json!({"email":"configured-user@example.test","name":"Duplicate","password":"ordinary-user-password-123"}),
            StatusCode::CONFLICT,
        )
        .await;
    let total: i64 = sqlx::query_scalar("SELECT sum(amount_micros)::bigint FROM ledger")
        .fetch_one(&h.state.pool)
        .await
        .unwrap();
    assert_eq!(total, 3 * 12345);
    admin
        .call(
            &h,
            "POST",
            "/api/settings/site",
            json!({"default_notify_below_micros":-1}),
            StatusCode::BAD_REQUEST,
        )
        .await;
    h.finish().await;
}

struct Server {
    address: SocketAddr,
    task: JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn read_headers(stream: &mut TcpStream) -> String {
    let mut bytes = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), async {
        while !bytes.ends_with(b"\r\n\r\n") {
            assert!(bytes.len() < 32768, "fixture HTTP header exceeds limit");
            bytes.push(stream.read_u8().await.unwrap());
        }
    })
    .await
    .expect("fixture HTTP headers timed out");
    String::from_utf8(bytes).unwrap()
}

fn header<'a>(request: &'a str, name: &str) -> Option<&'a str> {
    request.lines().skip(1).find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

async fn origin() -> (Server, mpsc::UnboundedReceiver<String>, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (sender, receiver) = mpsc::unbounded_channel();
    let hits = Arc::new(AtomicUsize::new(0));
    let count = hits.clone();
    let task = tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            let request = read_headers(&mut stream).await;
            count.fetch_add(1, Ordering::SeqCst);
            sender.send(request).unwrap();
            let body = r#"{"via":"local-origin"}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        }
    });
    (Server { address, task }, receiver, hits)
}

struct ProxyObservation {
    target: String,
    request: String,
    credentials: Option<(String, String)>,
}

async fn proxy(kind: &str) -> (Server, mpsc::UnboundedReceiver<ProxyObservation>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (sender, receiver) = mpsc::unbounded_channel();
    let socks = kind == "socks5";
    let task = tokio::spawn(async move {
        let (mut client, _) = listener.accept().await.unwrap();
        if socks {
            assert_eq!(client.read_u8().await.unwrap(), 5);
            let methods = client.read_u8().await.unwrap();
            let mut choices = vec![0; methods as usize];
            client.read_exact(&mut choices).await.unwrap();
            assert!(
                choices.contains(&2),
                "SOCKS username/password must be offered"
            );
            client.write_all(&[5, 2]).await.unwrap();
            assert_eq!(client.read_u8().await.unwrap(), 1);
            let length = client.read_u8().await.unwrap();
            let mut username = vec![0; length as usize];
            client.read_exact(&mut username).await.unwrap();
            let length = client.read_u8().await.unwrap();
            let mut password = vec![0; length as usize];
            client.read_exact(&mut password).await.unwrap();
            client.write_all(&[1, 0]).await.unwrap();
            let mut connect = [0; 4];
            client.read_exact(&mut connect).await.unwrap();
            assert_eq!(&connect[..3], &[5, 1, 0]);
            let target_host = match connect[3] {
                1 => {
                    let mut bytes = [0; 4];
                    client.read_exact(&mut bytes).await.unwrap();
                    IpAddr::V4(Ipv4Addr::from(bytes)).to_string()
                }
                3 => {
                    let length = client.read_u8().await.unwrap();
                    let mut bytes = vec![0; length as usize];
                    client.read_exact(&mut bytes).await.unwrap();
                    String::from_utf8(bytes).unwrap()
                }
                4 => {
                    let mut bytes = [0; 16];
                    client.read_exact(&mut bytes).await.unwrap();
                    IpAddr::V6(Ipv6Addr::from(bytes)).to_string()
                }
                other => panic!("unexpected SOCKS address type {other}"),
            };
            let port = client.read_u16().await.unwrap();
            assert_eq!(target_host, "127.0.0.1");
            let mut upstream = TcpStream::connect((target_host.as_str(), port))
                .await
                .unwrap();
            client
                .write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0])
                .await
                .unwrap();
            let request = read_headers(&mut client).await;
            upstream.write_all(request.as_bytes()).await.unwrap();
            sender
                .send(ProxyObservation {
                    target: format!("{target_host}:{port}"),
                    request,
                    credentials: Some((
                        String::from_utf8(username).unwrap(),
                        String::from_utf8(password).unwrap(),
                    )),
                })
                .unwrap();
            let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
        } else {
            let request = read_headers(&mut client).await;
            let target = request
                .lines()
                .next()
                .unwrap()
                .split_whitespace()
                .nth(1)
                .unwrap();
            let target_url = url::Url::parse(target).unwrap();
            assert_eq!(target_url.host_str(), Some("127.0.0.1"));
            let mut upstream = TcpStream::connect(("127.0.0.1", target_url.port().unwrap()))
                .await
                .unwrap();
            let mut forwarded = format!(
                "GET {} HTTP/1.1\r\n",
                &target_url[url::Position::BeforePath..]
            );
            for line in request.lines().skip(1).filter(|line| !line.is_empty()) {
                if !line
                    .to_ascii_lowercase()
                    .starts_with("proxy-authorization:")
                {
                    forwarded.push_str(line);
                    forwarded.push_str("\r\n");
                }
            }
            forwarded.push_str("\r\n");
            upstream.write_all(forwarded.as_bytes()).await.unwrap();
            sender
                .send(ProxyObservation {
                    target: target.to_string(),
                    request,
                    credentials: None,
                })
                .unwrap();
            let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
        }
    });
    (Server { address, task }, receiver)
}

async fn actual_proxy_transport(kind: &str) {
    let h = Harness::new().await;
    let admin = Session::admin(&h).await;
    let (origin, mut origin_seen, hits) = origin().await;
    let (proxy, mut proxy_seen) = proxy(kind).await;
    let result = admin
        .call(
            &h,
            "POST",
            "/api/proxies",
            json!({"name":"local-proxy","kind":kind,"host":"127.0.0.1","port":proxy.address.port(),"username":"fixture-user","password":"fixture-pass"}),
            StatusCode::OK,
        )
        .await;
    assert!(!result.to_string().contains("fixture-pass"));
    assert!(!result.to_string().contains("url_cipher"));
    let id = Uuid::parse_str(result["item"]["id"].as_str().unwrap()).unwrap();
    let base = format!("http://{}", origin.address);
    let channel: Channel = sqlx::query_as("INSERT INTO channels(id,name,protocol,base_url,proxy_id) VALUES($1,'proxy-test','openai',$2,$3) RETURNING *")
        .bind(Uuid::new_v4()).bind(&base).bind(id).fetch_one(&h.state.pool).await.unwrap();
    let client = routing::channel_client(&h.state, &channel).await.unwrap();
    let target = format!("{base}/v1/models?probe=local");
    let response = client
        .get(&target)
        .bearer_auth("fixture-upstream-key")
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"via":"local-origin"})
    );
    let observed = tokio::time::timeout(Duration::from_secs(5), proxy_seen.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        header(&observed.request, "authorization"),
        Some("Bearer fixture-upstream-key")
    );
    if kind == "http" {
        assert_eq!(observed.target, target);
        assert_eq!(
            header(&observed.request, "proxy-authorization"),
            Some(format!("Basic {}", STANDARD.encode("fixture-user:fixture-pass")).as_str())
        );
    } else {
        assert_eq!(observed.target, origin.address.to_string());
        assert_eq!(
            observed.credentials,
            Some(("fixture-user".into(), "fixture-pass".into()))
        );
    }
    let received = tokio::time::timeout(Duration::from_secs(5), origin_seen.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        received.lines().next(),
        Some("GET /v1/models?probe=local HTTP/1.1")
    );
    assert_eq!(
        header(&received, "authorization"),
        Some("Bearer fixture-upstream-key")
    );
    assert!(header(&received, "proxy-authorization").is_none());
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    admin
        .call(
            &h,
            "PATCH",
            &format!("/api/proxies/{id}"),
            json!({"enabled":false}),
            StatusCode::OK,
        )
        .await;
    let error = routing::channel_client(&h.state, &channel)
        .await
        .unwrap_err();
    assert_eq!(error.code, "proxy_unavailable");
    admin
        .call(
            &h,
            "PATCH",
            &format!("/api/proxies/{id}"),
            json!({"enabled":true}),
            StatusCode::OK,
        )
        .await;
    drop(client);
    drop(proxy);
    // The origin is still reachable, but the required proxy is gone. A network
    // failure must not silently downgrade this channel to a direct connection.
    let client = routing::channel_client(&h.state, &channel).await.unwrap();
    assert!(
        client
            .get(&target)
            .timeout(Duration::from_secs(2))
            .send()
            .await
            .is_err()
    );
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    drop(client);
    drop(origin);
    h.finish().await;
}

#[tokio::test]
async fn http_proxy_transports_real_requests_and_never_silently_connects_directly() {
    actual_proxy_transport("http").await;
}

#[tokio::test]
async fn socks_proxy_authenticates_and_transports_real_requests() {
    actual_proxy_transport("socks5").await;
}

#[tokio::test]
async fn default_group_upgrade_retains_ids_prices_and_user_configuration() {
    let h = Harness::new().await;
    let original: Uuid = sqlx::query_scalar("SELECT id FROM model_groups WHERE name='default'")
        .fetch_one(&h.state.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE model_groups SET name='未分组' WHERE id=$1")
        .bind(original)
        .execute(&h.state.pool)
        .await
        .unwrap();
    let custom = Uuid::new_v4();
    sqlx::query("INSERT INTO model_groups(id,name,rate_ppm,note) VALUES($1,'default',2500000,'keep custom multiplier')").bind(custom).execute(&h.state.pool).await.unwrap();
    for (name, group) in [
        ("old-default-model", original),
        ("custom-default-model", custom),
    ] {
        sqlx::query("INSERT INTO models(name,group_id,prices) VALUES($1,$2,$3)")
            .bind(name)
            .bind(group)
            .bind(json!({"input":123,"output":456,"cache_read":0,"cache_write":0}))
            .execute(&h.state.pool)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE settings SET value=$1 WHERE key='guard'")
        .bind(json!({"enabled":false,"action":"block","ban_after":9}))
        .execute(&h.state.pool)
        .await
        .unwrap();
    sqlx::raw_sql(include_str!("../migrations/0009_management_defaults.sql"))
        .execute(&h.state.pool)
        .await
        .unwrap();
    let group: Uuid = sqlx::query_scalar("SELECT id FROM model_groups WHERE name='default'")
        .fetch_one(&h.state.pool)
        .await
        .unwrap();
    assert_eq!(group, original);
    let custom_group: (String, i64) =
        sqlx::query_as("SELECT name,rate_ppm FROM model_groups WHERE id=$1")
            .bind(custom)
            .fetch_one(&h.state.pool)
            .await
            .unwrap();
    assert!(custom_group.0.starts_with("default (原自定义-"));
    assert_eq!(custom_group.1, 2500000);
    let models: Vec<(String, Uuid, Value)> =
        sqlx::query_as("SELECT name,group_id,prices FROM models ORDER BY name")
            .fetch_all(&h.state.pool)
            .await
            .unwrap();
    assert_eq!(models[0].1, custom);
    assert_eq!(models[1].1, original);
    assert_eq!(models[0].2["input"], 123);
    let guard: Value = sqlx::query_scalar("SELECT value FROM settings WHERE key='guard'")
        .fetch_one(&h.state.pool)
        .await
        .unwrap();
    assert_eq!(guard["enabled"], false);
    assert_eq!(guard["action"], "block");
    assert_eq!(guard["ban_after"], 9);
    sqlx::query("DELETE FROM rules WHERE name='请求超时'")
        .execute(&h.state.pool)
        .await
        .unwrap();
    center_ai::migrate(&h.state.pool).await.unwrap();
    center_ai::bootstrap(&h.state).await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM rules WHERE name='请求超时'")
            .fetch_one(&h.state.pool)
            .await
            .unwrap(),
        0
    );
    h.finish().await;
}
