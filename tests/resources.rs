mod common;

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode},
};
use common::Harness;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

struct Session {
    cookie: String,
    csrf: String,
    id: Uuid,
}

impl Session {
    async fn login(h: &Harness, email: &str, password: &str) -> Self {
        let (cookie, csrf, id) = h.login(email, password).await;
        Self { cookie, csrf, id }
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
        expected: StatusCode,
    ) -> Value {
        let (status, value, _) = h
            .request(method, path, body, Some(&self.cookie), Some(&self.csrf))
            .await;
        assert_eq!(status, expected, "{method} {path}: {value}");
        value
    }
}

fn id(value: &Value) -> Uuid {
    Uuid::parse_str(value["item"]["id"].as_str().unwrap()).unwrap()
}

fn prices() -> Value {
    json!({"input":1_000_000,"output":2_000_000,"cache_read":250_000,"cache_write":1_500_000})
}

fn channel_body() -> Value {
    json!({
        "name":"Local fixture", "protocol":"openai", "base_url":"http://127.0.0.1:1",
        "keys":["sk-test-upstream-one-secret","sk-test-upstream-two-secret"],
        "config":{"available_models":["upstream-model"]}
    })
}

async fn model_status(h: &Harness, token: &str) -> StatusCode {
    let mut request = Request::builder()
        .uri("/v1/models")
        .header("authorization", format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    request.extensions_mut().insert(ConnectInfo(
        "127.0.0.1:50000".parse::<std::net::SocketAddr>().unwrap(),
    ));
    h.router.clone().oneshot(request).await.unwrap().status()
}

#[tokio::test]
async fn user_crud_enforces_admin_csrf_and_preserves_disabled_history() {
    let h = Harness::new().await;
    let admin = Session::admin(&h).await;
    let body = json!({"email":"alice@example.test","name":"Alice","password":"ordinary-user-password-123"});
    let (status, _, _) = h
        .request(
            "POST",
            "/api/users",
            body.clone(),
            Some(&admin.cookie),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let created = admin
        .call(&h, "POST", "/api/users", body, StatusCode::OK)
        .await;
    let alice_id = id(&created);
    assert!(created["item"].get("password_hash").is_none());
    let alice = Session::login(&h, "alice@example.test", "ordinary-user-password-123").await;
    for path in ["/api/users", "/api/channels", "/api/proxies"] {
        alice
            .call(&h, "GET", path, json!(null), StatusCode::FORBIDDEN)
            .await;
    }
    alice
        .call(
            &h,
            "PATCH",
            &format!("/api/users/{alice_id}"),
            json!({"role":"admin"}),
            StatusCode::FORBIDDEN,
        )
        .await;
    for body in [json!({"role":"user"}), json!({"enabled":false})] {
        admin
            .call(
                &h,
                "PATCH",
                &format!("/api/users/{}", admin.id),
                body,
                StatusCode::CONFLICT,
            )
            .await;
    }
    let edited = admin
        .call(
            &h,
            "PATCH",
            &format!("/api/users/{alice_id}"),
            json!({"name":"Alice changed","concurrency":7}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(edited["item"]["name"], "Alice changed");
    assert_eq!(edited["item"]["concurrency"], 7);
    admin
        .call(
            &h,
            "GET",
            "/api/users?limit=7",
            json!(null),
            StatusCode::BAD_REQUEST,
        )
        .await;
    admin
        .call(
            &h,
            "DELETE",
            &format!("/api/users/{alice_id}"),
            json!(null),
            StatusCode::OK,
        )
        .await;
    alice
        .call(
            &h,
            "GET",
            "/api/auth/me",
            json!(null),
            StatusCode::UNAUTHORIZED,
        )
        .await;
    let disabled: bool = sqlx::query_scalar("SELECT NOT enabled FROM users WHERE id=$1")
        .bind(alice_id)
        .fetch_one(&h.state.pool)
        .await
        .unwrap();
    assert!(disabled);
    let audits: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE target=$1 AND actor_id=$2")
            .bind(alice_id.to_string())
            .bind(admin.id)
            .fetch_one(&h.state.pool)
            .await
            .unwrap();
    assert_eq!(audits, 3);
    h.finish().await;
}

#[tokio::test]
async fn api_keys_isolate_owners_rotate_without_enabling_and_never_revive_revoked_keys() {
    let h = Harness::new().await;
    h.user("alice", 0).await;
    h.user("bob", 0).await;
    let alice = Session::login(&h, "alice@example.test", "ordinary-user-password-123").await;
    let bob = Session::login(&h, "bob@example.test", "ordinary-user-password-123").await;
    let created = alice
        .call(
            &h,
            "POST",
            "/api/keys",
            json!({"name":"CLI"}),
            StatusCode::OK,
        )
        .await;
    let key_id = id(&created);
    let token = created["token"].as_str().unwrap();
    let path = format!("/api/keys/{key_id}");
    assert!(created["item"].get("key_hash").is_none());
    let stored: String = sqlx::query_scalar("SELECT key_hash FROM api_keys WHERE id=$1")
        .bind(key_id)
        .fetch_one(&h.state.pool)
        .await
        .unwrap();
    assert_eq!(stored, center_ai::crypto::digest(token));
    assert_eq!(model_status(&h, token).await, StatusCode::OK);
    let revealed = alice
        .call(
            &h,
            "POST",
            &format!("{path}/secret"),
            json!(null),
            StatusCode::OK,
        )
        .await;
    assert_eq!(revealed["token"], token);
    bob.call(
        &h,
        "POST",
        &format!("{path}/secret"),
        json!(null),
        StatusCode::NOT_FOUND,
    )
    .await;
    for method in ["GET", "PATCH", "DELETE"] {
        bob.call(
            &h,
            method,
            &path,
            json!({"enabled":true}),
            StatusCode::NOT_FOUND,
        )
        .await;
    }
    bob.call(
        &h,
        "POST",
        &format!("{path}/reset"),
        json!(null),
        StatusCode::NOT_FOUND,
    )
    .await;
    bob.call(
        &h,
        "POST",
        "/api/keys",
        json!({"name":"forged","user_id":alice.id}),
        StatusCode::FORBIDDEN,
    )
    .await;
    bob.call(
        &h,
        "GET",
        &format!("/api/keys?user_id={}", alice.id),
        json!(null),
        StatusCode::FORBIDDEN,
    )
    .await;
    alice
        .call(&h, "PATCH", &path, json!({"enabled":false}), StatusCode::OK)
        .await;
    assert_eq!(model_status(&h, token).await, StatusCode::UNAUTHORIZED);
    let rotated = alice
        .call(
            &h,
            "POST",
            &format!("{path}/reset"),
            json!(null),
            StatusCode::OK,
        )
        .await;
    assert_eq!(rotated["item"]["enabled"], false);
    let fresh = rotated["token"].as_str().unwrap();
    assert_ne!(token, fresh);
    assert_eq!(model_status(&h, fresh).await, StatusCode::UNAUTHORIZED);
    alice
        .call(&h, "PATCH", &path, json!({"enabled":true}), StatusCode::OK)
        .await;
    assert_eq!(model_status(&h, fresh).await, StatusCode::OK);
    assert_eq!(model_status(&h, token).await, StatusCode::UNAUTHORIZED);
    let revealed_fresh = alice
        .call(
            &h,
            "POST",
            &format!("{path}/secret"),
            json!(null),
            StatusCode::OK,
        )
        .await;
    assert_eq!(revealed_fresh["token"], fresh);
    sqlx::query("UPDATE api_keys SET used_micros=40,reserved_micros=10 WHERE id=$1")
        .bind(key_id)
        .execute(&h.state.pool)
        .await
        .unwrap();
    alice
        .call(
            &h,
            "PATCH",
            &path,
            json!({"quota_micros":49}),
            StatusCode::CONFLICT,
        )
        .await;
    for _ in 0..2 {
        alice
            .call(&h, "DELETE", &path, json!(null), StatusCode::OK)
            .await;
    }
    alice
        .call(
            &h,
            "PATCH",
            &path,
            json!({"enabled":true}),
            StatusCode::CONFLICT,
        )
        .await;
    alice
        .call(
            &h,
            "POST",
            &format!("{path}/reset"),
            json!(null),
            StatusCode::CONFLICT,
        )
        .await;
    alice
        .call(
            &h,
            "POST",
            &format!("{path}/secret"),
            json!(null),
            StatusCode::CONFLICT,
        )
        .await;
    let revoked_cipher: Option<String> =
        sqlx::query_scalar("SELECT secret_cipher FROM api_keys WHERE id=$1")
            .bind(key_id)
            .fetch_one(&h.state.pool)
            .await
            .unwrap();
    assert!(revoked_cipher.is_none());
    assert_eq!(model_status(&h, fresh).await, StatusCode::UNAUTHORIZED);
    let listed = alice
        .call(&h, "GET", "/api/keys", json!(null), StatusCode::OK)
        .await;
    assert_eq!(listed["total"], 1);
    assert!(!listed.to_string().contains(token));
    assert!(!listed.to_string().contains(fresh));
    assert!(!listed.to_string().contains("key_hash"));
    assert!(!listed.to_string().contains("secret_cipher"));
    let audits: Value = sqlx::query_scalar("SELECT jsonb_agg(to_jsonb(a)) FROM audit_events a")
        .fetch_one(&h.state.pool)
        .await
        .unwrap();
    assert!(!audits.to_string().contains(fresh));
    h.finish().await;
}

#[tokio::test]
async fn key_ip_constraints_accept_exact_addresses_and_networks() {
    let h = Harness::new().await;
    let admin = Session::admin(&h).await;
    for (ip, expected) in [
        ("127.0.0.1", StatusCode::OK),
        ("127.0.0.0/8", StatusCode::OK),
        ("203.0.113.1", StatusCode::FORBIDDEN),
    ] {
        let created = admin
            .call(
                &h,
                "POST",
                "/api/keys",
                json!({"name":"IP restriction","allowed_ips":[ip]}),
                StatusCode::OK,
            )
            .await;
        assert_eq!(
            model_status(&h, created["token"].as_str().unwrap()).await,
            expected,
            "allowed_ips={ip}"
        );
    }
    h.finish().await;
}

#[tokio::test]
async fn model_prices_groups_and_deletion_keep_explicit_units_and_default_assignment() {
    let h = Harness::new().await;
    let admin = Session::admin(&h).await;
    let group = admin
        .call(
            &h,
            "POST",
            "/api/groups",
            json!({"name":"Premium","rate_ppm":2_000_000}),
            StatusCode::OK,
        )
        .await;
    let group_id = id(&group);
    for invalid_rate in [-1, 100_000_001] {
        admin
            .call(
                &h,
                "PATCH",
                &format!("/api/groups/{group_id}"),
                json!({"rate_ppm":invalid_rate}),
                StatusCode::BAD_REQUEST,
            )
            .await;
    }
    let model = admin
        .call(
            &h,
            "POST",
            "/api/models",
            json!({"name":"priced-model","group_id":group_id,"prices":prices()}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(model["item"]["prices"], prices());
    assert_eq!(model["item"]["rate_ppm"], 2_000_000);
    let mut negative = prices();
    negative["input"] = json!(-1);
    admin
        .call(
            &h,
            "PATCH",
            "/api/models/priced-model",
            json!({"prices":negative}),
            StatusCode::BAD_REQUEST,
        )
        .await;
    admin
        .call(
            &h,
            "PATCH",
            "/api/models/priced-model",
            json!({"name":"renamed-model"}),
            StatusCode::BAD_REQUEST,
        )
        .await;
    admin
        .call(
            &h,
            "PATCH",
            &format!("/api/groups/{group_id}"),
            json!({"models":["missing-model"]}),
            StatusCode::BAD_REQUEST,
        )
        .await;
    admin
        .call(
            &h,
            "DELETE",
            &format!("/api/groups/{group_id}"),
            json!(null),
            StatusCode::OK,
        )
        .await;
    let reassigned = admin
        .call(
            &h,
            "GET",
            "/api/models/priced-model",
            json!(null),
            StatusCode::OK,
        )
        .await;
    assert_eq!(reassigned["item"]["group_name"], "default");
    assert_eq!(reassigned["item"]["rate_ppm"], 1_000_000);
    assert_eq!(reassigned["item"]["prices"], prices());
    let fallback = reassigned["item"]["group_id"].as_str().unwrap();
    admin
        .call(
            &h,
            "DELETE",
            &format!("/api/groups/{fallback}"),
            json!(null),
            StatusCode::CONFLICT,
        )
        .await;
    admin
        .call(
            &h,
            "DELETE",
            "/api/models/priced-model",
            json!(null),
            StatusCode::OK,
        )
        .await;
    admin
        .call(
            &h,
            "GET",
            "/api/models/priced-model",
            json!(null),
            StatusCode::NOT_FOUND,
        )
        .await;
    h.finish().await;
}

#[tokio::test]
async fn channels_hide_secrets_validate_routes_and_preserve_routes_on_channel_patch() {
    let h = Harness::new().await;
    let admin = Session::admin(&h).await;
    h.user("viewer", 0).await;
    let viewer = Session::login(&h, "viewer@example.test", "ordinary-user-password-123").await;
    let created = admin
        .call(&h, "POST", "/api/channels", channel_body(), StatusCode::OK)
        .await;
    let channel_id = id(&created);
    let channel_path = format!("/api/channels/{channel_id}");
    for path in [
        "/api/channels".into(),
        channel_path.clone(),
        format!("{channel_path}/keys"),
    ] {
        let read = admin
            .call(&h, "GET", &path, json!(null), StatusCode::OK)
            .await;
        assert!(!read.to_string().contains("sk-test-upstream"));
        assert!(!read.to_string().contains("secret_cipher"));
    }
    let key_id = Uuid::parse_str(created["item"]["keys"][0]["id"].as_str().unwrap()).unwrap();
    let cipher: String = sqlx::query_scalar("SELECT secret_cipher FROM channel_keys WHERE id=$1")
        .bind(key_id)
        .fetch_one(&h.state.pool)
        .await
        .unwrap();
    assert!(!cipher.contains("sk-test-upstream"));
    assert!(
        h.state
            .crypto
            .open(&cipher, &format!("channel-key:{key_id}"))
            .unwrap()
            .starts_with("sk-test-upstream")
    );
    assert!(
        h.state
            .crypto
            .open(&cipher, &format!("channel-key:{}", Uuid::new_v4()))
            .is_err()
    );
    let copied = admin
        .call(
            &h,
            "POST",
            &format!("{channel_path}/copy"),
            json!({"name":"Copied"}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(copied["item"]["enabled"], false);
    assert!(!copied.to_string().contains("sk-test-upstream"));
    let valid_route =
        json!({"channel_id":channel_id,"weight":100,"upstream_model":"upstream-model"});
    for routes in [
        json!([[{"channel_id":Uuid::new_v4(),"weight":100,"upstream_model":"upstream-model"}]]),
        json!([[{"channel_id":channel_id,"weight":100,"upstream_model":"   "}]]),
        json!([[{"channel_id":channel_id,"weight":0,"upstream_model":"upstream-model"}]]),
        json!([[valid_route.clone(), valid_route.clone()]]),
    ] {
        admin
            .call(
                &h,
                "POST",
                "/api/models",
                json!({"name":"public-model","prices":prices(),"routes":routes}),
                StatusCode::BAD_REQUEST,
            )
            .await;
    }
    admin
        .call(
            &h,
            "POST",
            "/api/models",
            json!({"name":"public-model","prices":prices(),"routes":[[valid_route]]}),
            StatusCode::OK,
        )
        .await;
    let public = viewer
        .call(
            &h,
            "GET",
            "/api/models/public-model",
            json!(null),
            StatusCode::OK,
        )
        .await;
    assert_eq!(public["item"]["available"], true);
    assert!(public["item"].get("routes").is_none());
    assert!(!public.to_string().contains(&channel_id.to_string()));
    assert!(!public.to_string().contains("upstream-model"));
    viewer
        .call(
            &h,
            "PATCH",
            "/api/models/public-model",
            json!({"enabled":false}),
            StatusCode::FORBIDDEN,
        )
        .await;
    // Updating channel available_models (discovery cache) must never delete existing model routes.
    admin
        .call(
            &h,
            "PATCH",
            &channel_path,
            json!({"config":{"available_models":["another-model"]}}),
            StatusCode::OK,
        )
        .await;
    let preserved = admin
        .call(
            &h,
            "GET",
            "/api/models/public-model",
            json!(null),
            StatusCode::OK,
        )
        .await;
    assert_eq!(preserved["item"]["routes"].as_array().unwrap().len(), 1);
    admin
        .call(
            &h,
            "DELETE",
            &format!("{channel_path}/keys/{key_id}"),
            json!(null),
            StatusCode::OK,
        )
        .await;
    admin
        .call(
            &h,
            "PATCH",
            &format!("{channel_path}/keys/{key_id}"),
            json!({"enabled":true}),
            StatusCode::NOT_FOUND,
        )
        .await;
    let remaining = admin
        .call(
            &h,
            "GET",
            &format!("{channel_path}/keys"),
            json!(null),
            StatusCode::OK,
        )
        .await;
    assert_eq!(remaining["total"], 1);
    let last = remaining["items"][0]["id"].as_str().unwrap();
    admin
        .call(
            &h,
            "DELETE",
            &format!("{channel_path}/keys/{last}"),
            json!(null),
            StatusCode::CONFLICT,
        )
        .await;
    admin
        .call(
            &h,
            "PATCH",
            &channel_path,
            json!({"enabled":false}),
            StatusCode::OK,
        )
        .await;
    admin
        .call(
            &h,
            "DELETE",
            &format!("{channel_path}/keys/{last}"),
            json!(null),
            StatusCode::OK,
        )
        .await;
    admin
        .call(
            &h,
            "PATCH",
            &channel_path,
            json!({"enabled":true}),
            StatusCode::CONFLICT,
        )
        .await;
    h.finish().await;
}

#[tokio::test]
async fn proxy_detach_is_explicit_and_channel_deletion_retains_request_history() {
    let h = Harness::new().await;
    let admin = Session::admin(&h).await;
    let proxy=admin.call(&h,"POST","/api/proxies",json!({"name":"Local proxy","kind":"http","host":"127.0.0.1","port":1,"username":"fixture","password":"proxy-test-password"}),StatusCode::OK).await;
    let proxy_id = id(&proxy);
    assert!(!proxy.to_string().contains("proxy-test-password"));
    assert!(!proxy.to_string().contains("url_cipher"));
    let mut channel_input = channel_body();
    channel_input["proxy_id"] = json!(proxy_id);
    let channel = admin
        .call(&h, "POST", "/api/channels", channel_input, StatusCode::OK)
        .await;
    let channel_id = id(&channel);
    let key_id = Uuid::parse_str(channel["item"]["keys"][0]["id"].as_str().unwrap()).unwrap();
    admin
        .call(
            &h,
            "DELETE",
            &format!("/api/proxies/{proxy_id}"),
            json!(null),
            StatusCode::CONFLICT,
        )
        .await;
    let detached = admin
        .call(
            &h,
            "DELETE",
            &format!("/api/proxies/{proxy_id}?detach=true"),
            json!(null),
            StatusCode::OK,
        )
        .await;
    assert_eq!(detached["detached_channels"], 1);
    let after = admin
        .call(
            &h,
            "GET",
            &format!("/api/channels/{channel_id}"),
            json!(null),
            StatusCode::OK,
        )
        .await;
    assert!(after["item"]["proxy_id"].is_null());
    admin.call(&h,"POST","/api/models",json!({"name":"public-model","prices":prices(),"routes":[[{"channel_id":channel_id,"weight":100,"upstream_model":"upstream-model"}]]}),StatusCode::OK).await;
    let request_id = Uuid::new_v4();
    sqlx::query("INSERT INTO requests(id,user_id,model,protocol,status,request_hash,finished_at) VALUES($1,$2,'public-model','chat','succeeded','fixture',now())").bind(request_id).bind(admin.id).execute(&h.state.pool).await.unwrap();
    sqlx::query("INSERT INTO request_attempts(request_id,channel_id,channel_key_id,attempt,status_code,finished_at) VALUES($1,$2,$3,1,200,now())").bind(request_id).bind(channel_id).bind(key_id).execute(&h.state.pool).await.unwrap();
    admin
        .call(
            &h,
            "DELETE",
            &format!("/api/channels/{channel_id}"),
            json!(null),
            StatusCode::OK,
        )
        .await;
    admin
        .call(
            &h,
            "GET",
            &format!("/api/channels/{channel_id}"),
            json!(null),
            StatusCode::NOT_FOUND,
        )
        .await;
    let retained:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM request_attempts a JOIN channels c ON c.id=a.channel_id JOIN channel_keys k ON k.id=a.channel_key_id WHERE a.request_id=$1 AND c.deleted_at IS NOT NULL AND NOT c.enabled AND k.revoked_at IS NOT NULL)").bind(request_id).fetch_one(&h.state.pool).await.unwrap();
    assert!(retained);
    let model = admin
        .call(
            &h,
            "GET",
            "/api/models/public-model",
            json!(null),
            StatusCode::OK,
        )
        .await;
    assert_eq!(model["item"]["routes"], json!([]));
    let history = admin
        .call(
            &h,
            "GET",
            &format!("/api/logs/{request_id}"),
            json!(null),
            StatusCode::OK,
        )
        .await;
    assert_eq!(history["attempts"][0]["channel_id"], channel_id.to_string());
    assert!(!history.to_string().contains("sk-test-upstream"));
    assert!(!history.to_string().contains("secret_cipher"));
    h.finish().await;
}

#[tokio::test]
async fn channel_onboard_is_atomic_supports_multi_public_aliases_and_preserves_tiers() {
    let h = Harness::new().await;
    let admin = Session::admin(&h).await;
    let mut empty = channel_body();
    empty["config"] = json!({});
    let first = admin
        .call(&h, "POST", "/api/channels", empty.clone(), StatusCode::OK)
        .await;
    let cid = id(&first);
    // Single upstream model can be onboarded to multiple public aliases atomically.
    let onboard = admin
        .call(
            &h,
            "POST",
            &format!("/api/channels/{cid}/onboard"),
            json!({
                "items":[
                    {"upstream_model":"native","public_name":"bound","mode":"create","weight":80,"tier":0,"prices":prices()},
                    {"upstream_model":"native","public_name":"bound-alias","mode":"create","weight":50,"tier":0,"prices":prices()}
                ]
            }),
            StatusCode::OK,
        )
        .await;
    assert_eq!(onboard["created"], json!(["bound", "bound-alias"]));
    assert_eq!(onboard["updated"], json!([]));
    let public = admin
        .call(&h, "GET", "/api/models/bound", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(public["item"]["routes"][0][0]["upstream_model"], "native");
    assert_eq!(public["item"]["routes"][0][0]["weight"], 80);
    assert_eq!(public["item"]["group_name"], "default");
    assert_eq!(public["item"]["prices"], prices());
    let path = format!("/api/channels/{cid}");
    let channel = admin
        .call(&h, "GET", &path, Value::Null, StatusCode::OK)
        .await;
    assert_eq!(
        channel["item"]["config"]["available_models"],
        json!(["native"])
    );
    // Attach mode adds a second channel to an existing model and updates weights in place.
    let routes = json!([[{"channel_id":cid,"upstream_model":"native","weight":20}]]);
    admin
        .call(
            &h,
            "PATCH",
            "/api/models/bound",
            json!({"routes":routes}),
            StatusCode::OK,
        )
        .await;
    let second = admin
        .call(&h, "POST", "/api/channels", empty, StatusCode::OK)
        .await;
    let cid2 = id(&second);
    admin
        .call(
            &h,
            "POST",
            &format!("/api/channels/{cid2}/onboard"),
            json!({"items":[{"upstream_model":"native-2","public_name":"bound","mode":"attach","weight":100,"tier":0}]}),
            StatusCode::OK,
        )
        .await;
    let bound = admin
        .call(&h, "GET", "/api/models/bound", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(bound["item"]["routes"][0].as_array().unwrap().len(), 2);
    assert_eq!(bound["item"]["routes"][0][0]["weight"], 20);
    let separated = json!([[{"channel_id":cid,"upstream_model":"native","weight":20}],[{"channel_id":cid2,"upstream_model":"native-2","weight":100}]]);
    admin
        .call(
            &h,
            "PATCH",
            "/api/models/bound",
            json!({"routes":separated}),
            StatusCode::OK,
        )
        .await;
    admin
        .call(
            &h,
            "POST",
            &format!("/api/channels/{cid2}/onboard"),
            json!({"items":[{"upstream_model":"native-2","public_name":"bound","mode":"attach","weight":40,"tier":1}]}),
            StatusCode::OK,
        )
        .await;
    let repeat = admin
        .call(&h, "GET", "/api/models/bound", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(repeat["item"]["routes"].as_array().unwrap().len(), 2);
    assert_eq!(repeat["item"]["routes"][1][0]["weight"], 40);
    // Creating an already existing public model returns 409 and rolls back the whole batch.
    admin
        .call(
            &h,
            "POST",
            &format!("/api/channels/{cid}/onboard"),
            json!({
                "items":[
                    {"upstream_model":"rollback-up","public_name":"rollback-new","mode":"create","prices":prices()},
                    {"upstream_model":"native","public_name":"bound","mode":"create","prices":prices()}
                ]
            }),
            StatusCode::CONFLICT,
        )
        .await;
    admin
        .call(
            &h,
            "GET",
            "/api/models/rollback-new",
            Value::Null,
            StatusCode::NOT_FOUND,
        )
        .await;
    let after = admin
        .call(&h, "GET", &path, Value::Null, StatusCode::OK)
        .await;
    assert_eq!(after["item"]["config"], channel["item"]["config"]);
    h.user("onboard-viewer", 0).await;
    let viewer = Session::login(
        &h,
        "onboard-viewer@example.test",
        "ordinary-user-password-123",
    )
    .await;
    viewer
        .call(
            &h,
            "POST",
            &format!("/api/channels/{cid}/onboard"),
            json!({"items":[{"upstream_model":"native","public_name":"bound","mode":"attach"}]}),
            StatusCode::FORBIDDEN,
        )
        .await;
    h.finish().await;
}

#[tokio::test]
async fn same_upstream_aliases_merge_atomically_and_list_once_for_users() {
    let harness = Harness::new().await;
    let admin = Session::admin(&harness).await;
    harness.user("model-directory", 0).await;
    let viewer = Session::login(
        &harness,
        "model-directory@example.test",
        "ordinary-user-password-123",
    )
    .await;
    for (name, upstream, weight) in [
        ("primary", "same", 40),
        ("legacy", "same", 60),
        ("different", "different", 80),
    ] {
        let channel = admin
            .call(
                &harness,
                "POST",
                "/api/channels",
                channel_body(),
                StatusCode::OK,
            )
            .await;
        admin.call(&harness,"POST","/api/models",json!({"name":name,"prices":prices(),"routes":[[{"channel_id":id(&channel),"upstream_model":upstream,"weight":weight}]]}),StatusCode::OK).await;
    }
    let path = "/api/models/primary/merge-routes";
    viewer
        .call(
            &harness,
            "POST",
            path,
            json!({"source_name":"legacy"}),
            StatusCode::FORBIDDEN,
        )
        .await;
    admin
        .call(
            &harness,
            "POST",
            path,
            json!({"source_name":"different"}),
            StatusCode::CONFLICT,
        )
        .await;
    let merged = admin
        .call(
            &harness,
            "POST",
            path,
            json!({"source_name":"legacy"}),
            StatusCode::OK,
        )
        .await;
    let routes = merged["item"]["routes"][0].as_array().unwrap();
    assert_eq!(routes.len(), 2);
    assert_ne!(routes[0]["channel_id"], routes[1]["channel_id"]);
    assert_eq!(routes[0]["weight"], 40);
    assert_eq!(routes[1]["weight"], 60);
    for (session, path, count) in [
        (&admin, "/api/models", 3),
        (&admin, "/api/models?public_only=true", 2),
        (&viewer, "/api/models?public_only=false", 2),
    ] {
        let response = session
            .call(&harness, "GET", path, Value::Null, StatusCode::OK)
            .await;
        assert_eq!(response["total"], count);
        if count == 2 {
            assert_eq!(response["items"][1]["name"], "primary");
            assert!(
                response["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|row| row.get("routes").is_none())
            );
        }
    }
    let legacy = admin
        .call(
            &harness,
            "GET",
            "/api/models/legacy",
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(legacy["item"]["enabled"], true);
    assert_eq!(legacy["item"]["prices"], prices());
    assert_eq!(legacy["item"]["routes"][0].as_array().unwrap().len(), 1);
    assert_eq!(legacy["item"]["config"]["listed"], false);
    admin
        .call(
            &harness,
            "PATCH",
            "/api/models/legacy",
            json!({"config":{"listed":true}}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(
        viewer
            .call(&harness, "GET", "/api/models", Value::Null, StatusCode::OK)
            .await["total"],
        3
    );
    harness.finish().await;
}

#[tokio::test]
async fn price_catalog_is_admin_only_reference_data_and_never_overrides_submitted_prices() {
    let h = Harness::new().await;
    let (status, _, _) = h
        .request("GET", "/api/price-catalog", Value::Null, None, None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    h.user("catalog-viewer", 0).await;
    let viewer = Session::login(
        &h,
        "catalog-viewer@example.test",
        "ordinary-user-password-123",
    )
    .await;
    viewer
        .call(
            &h,
            "GET",
            "/api/price-catalog",
            Value::Null,
            StatusCode::FORBIDDEN,
        )
        .await;
    let admin = Session::admin(&h).await;
    let catalog = admin
        .call(&h, "GET", "/api/price-catalog", Value::Null, StatusCode::OK)
        .await;
    assert!(
        catalog["source"]["name"]
            .as_str()
            .is_some_and(|name| !name.is_empty())
    );
    assert!(
        catalog["source"]["url"]
            .as_str()
            .is_some_and(|url| url.starts_with("https://"))
    );
    assert_eq!(catalog["generated_at"].as_str().map(str::len), Some(10));
    let items = catalog["items"].as_array().unwrap();
    assert!(!items.is_empty());
    let mut names = std::collections::HashSet::new();
    for item in items {
        let name = item["name"].as_str().unwrap();
        assert!(names.insert(name.to_ascii_lowercase()), "duplicate {name}");
        for field in ["input", "output"] {
            assert!(
                item["prices"][field].as_i64().is_some_and(|v| v >= 0),
                "{name} {field}"
            );
        }
        for field in ["cache_read", "cache_write"] {
            // Absent means the source lists no separate cache price: it must
            // never surface as null, a negative number or a guessed zero.
            assert!(
                item["prices"]
                    .get(field)
                    .is_none_or(|v| v.as_i64().is_some_and(|n| n >= 0)),
                "{name} {field}"
            );
        }
    }
    // The catalog only suggests. A model saved under a catalog name with other
    // prices keeps exactly what the administrator submitted.
    let entry = items
        .iter()
        .find(|item| {
            item["prices"]["input"].as_i64().is_some_and(|v| v > 0)
                && item["name"].as_str().is_some_and(|name| {
                    name.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
                })
        })
        .expect("the catalog needs at least one priced model with a plain name");
    let name = entry["name"].as_str().unwrap();
    let submitted = json!({
        "input": entry["prices"]["input"].as_i64().unwrap() + 1,
        "output": 9,
        "cache_read": 0,
        "cache_write": 0
    });
    let created = admin
        .call(
            &h,
            "POST",
            "/api/models",
            json!({"name":name,"prices":submitted}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(created["item"]["prices"], submitted);
    let read = admin
        .call(
            &h,
            "GET",
            &format!("/api/models/{name}"),
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(read["item"]["prices"], submitted);
    // Catalog limits are a consistent pair or absent.
    for item in items {
        match (
            item.get("context_window").and_then(Value::as_u64),
            item.get("max_output_tokens").and_then(Value::as_u64),
        ) {
            (None, None) => {}
            (Some(context), Some(output)) => assert!(output >= 1 && output <= context),
            other => panic!("{}: {other:?}", item["name"]),
        }
    }
    // The default output limit is optional, bounded by the maximum, and clearable.
    let path = format!("/api/models/{name}");
    assert!(
        read["item"]["config"]
            .get("default_output_tokens")
            .is_none()
    );
    for bad in [0, 4097] {
        admin
            .call(
                &h,
                "PATCH",
                &path,
                json!({"config":{"default_output_tokens":bad}}),
                StatusCode::BAD_REQUEST,
            )
            .await;
    }
    let set = admin
        .call(
            &h,
            "PATCH",
            &path,
            json!({"config":{"default_output_tokens":1024}}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(set["item"]["config"]["default_output_tokens"], 1024);
    assert_eq!(set["item"]["config"]["max_output_tokens"], 4096);
    let cleared = admin
        .call(
            &h,
            "PATCH",
            &path,
            json!({"config":{"default_output_tokens":null}}),
            StatusCode::OK,
        )
        .await;
    assert!(
        cleared["item"]["config"]
            .get("default_output_tokens")
            .is_none()
    );
    for (key, value, expected) in [
        ("failover", "safe", StatusCode::OK),
        ("failover", "always", StatusCode::BAD_REQUEST),
        ("missing_usage", "reservation", StatusCode::OK),
        ("missing_usage", "free", StatusCode::BAD_REQUEST),
    ] {
        admin
            .call(
                &h,
                "POST",
                "/api/settings/routing",
                json!({key:value}),
                expected,
            )
            .await;
    }
    h.finish().await;
}

#[tokio::test]
async fn custom_api_keys_support_unlimited_length_and_updates() {
    let h = Harness::new().await;
    h.user("custom-key-user", 0).await;
    let user = Session::login(
        &h,
        "custom-key-user@example.test",
        "ordinary-user-password-123",
    )
    .await;

    // 1-char short custom key: does not leak plaintext in prefix/tail, authenticates cleanly
    let short_created = user
        .call(
            &h,
            "POST",
            "/api/keys",
            json!({"name":"Short","custom_key":"x"}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(short_created["token"], "x");
    assert_eq!(short_created["item"]["prefix"], "");
    assert_eq!(short_created["item"]["tail"], "");
    assert_eq!(model_status(&h, "x").await, StatusCode::OK);

    // Duplicate custom key rejected with 409
    user.call(
        &h,
        "POST",
        "/api/keys",
        json!({"name":"Dup","custom_key":"x"}),
        StatusCode::CONFLICT,
    )
    .await;

    // Whitespace / non-ASCII custom key rejected with 400
    for bad in ["bad key", "密钥测试"] {
        user.call(
            &h,
            "POST",
            "/api/keys",
            json!({"name":"Bad","custom_key":bad}),
            StatusCode::BAD_REQUEST,
        )
        .await;
    }

    // Unlimited length custom key (1200 chars, including special printable ASCII)
    let long_key = format!("my<key>&\"'-{}", "A1b2C3d4".repeat(150));
    assert!(long_key.len() > 1200);
    let long_created = user
        .call(
            &h,
            "POST",
            "/api/keys",
            json!({"name":"Long","custom_key":long_key}),
            StatusCode::OK,
        )
        .await;
    let long_id = id(&long_created);
    assert_eq!(long_created["token"], long_key);
    assert_eq!(model_status(&h, &long_key).await, StatusCode::OK);
    let revealed = user
        .call(
            &h,
            "POST",
            &format!("/api/keys/{long_id}/secret"),
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(revealed["token"], long_key);

    // Replace existing key with another custom key via PATCH
    let replacement = "custom-replaced-key-999";
    user.call(
        &h,
        "PATCH",
        &format!("/api/keys/{long_id}"),
        json!({"custom_key":replacement}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(model_status(&h, &long_key).await, StatusCode::UNAUTHORIZED);
    assert_eq!(model_status(&h, replacement).await, StatusCode::OK);

    h.finish().await;
}

#[tokio::test]
async fn upstream_client_presets_validate_and_stay_admin_only_on_models_and_channels() {
    let h = Harness::new().await;
    let admin = Session::admin(&h).await;
    h.user("client-viewer", 0).await;
    let viewer = Session::login(
        &h,
        "client-viewer@example.test",
        "ordinary-user-password-123",
    )
    .await;

    // Channel upstream_client validation and persistence
    let mut bad_ch = channel_body();
    bad_ch["config"]["upstream_client"] = json!("unknown-agent");
    admin
        .call(&h, "POST", "/api/channels", bad_ch, StatusCode::BAD_REQUEST)
        .await;

    let mut ch_body = channel_body();
    ch_body["config"]["upstream_client"] = json!("claude-code");
    let ch = admin
        .call(&h, "POST", "/api/channels", ch_body, StatusCode::OK)
        .await;
    let cid = id(&ch);
    assert_eq!(ch["item"]["config"]["upstream_client"], "claude-code");

    // Clear channel upstream_client via PATCH null
    let ch_cleared = admin
        .call(
            &h,
            "PATCH",
            &format!("/api/channels/{cid}"),
            json!({"config":{"upstream_client":null}}),
            StatusCode::OK,
        )
        .await;
    assert!(
        ch_cleared["item"]["config"]
            .get("upstream_client")
            .is_none()
    );

    // Model upstream_client validation, persistence, clearing, and hiding from ordinary users
    admin
        .call(
            &h,
            "POST",
            "/api/models",
            json!({"name":"bad-client-model","prices":prices(),"config":{"upstream_client":"invalid"}}),
            StatusCode::BAD_REQUEST,
        )
        .await;

    let m = admin
        .call(
            &h,
            "POST",
            "/api/models",
            json!({"name":"agent-model","prices":prices(),"config":{"upstream_client":"codex"}}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(m["item"]["config"]["upstream_client"], "codex");

    // Ordinary user projection strips upstream_client
    let user_models = viewer
        .call(&h, "GET", "/api/models", Value::Null, StatusCode::OK)
        .await;
    let item = user_models["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "agent-model")
        .unwrap();
    assert!(item["config"].get("upstream_client").is_none());

    let m_cleared = admin
        .call(
            &h,
            "PATCH",
            "/api/models/agent-model",
            json!({"config":{"upstream_client":null}}),
            StatusCode::OK,
        )
        .await;
    assert!(m_cleared["item"]["config"].get("upstream_client").is_none());

    h.finish().await;
}

#[tokio::test]
async fn discover_draft_reuses_stored_channel_secret_without_mutating_channel_and_validates_inputs()
{
    use axum::{Json, Router, http::HeaderMap, routing::get};
    use std::sync::{Arc, Mutex};

    let h = Harness::new().await;
    let admin = Session::admin(&h).await;
    h.user("discover-viewer", 0).await;
    let viewer = Session::login(
        &h,
        "discover-viewer@example.test",
        "ordinary-user-password-123",
    )
    .await;

    let seen_auth: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let captured = seen_auth.clone();
    let app = Router::new().route(
        "/v1/models",
        get(move |headers: HeaderMap| {
            let captured = captured.clone();
            async move {
                if let Some(auth) = headers
                    .get("authorization")
                    .and_then(|value| value.to_str().ok())
                {
                    captured.lock().unwrap().push(auth.to_owned());
                }
                Json(json!({"data": [{"id": "draft-reused-model"}]}))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let stored_secret = "stored-discover-secret-1234";
    let original_url = "http://127.0.0.1:1";
    let created = admin
        .call(
            &h,
            "POST",
            "/api/channels",
            json!({
                "name": "Discover Reuse Channel",
                "protocol": "openai",
                "base_url": original_url,
                "keys": [stored_secret],
                "config": {"available_models": ["old-model"]}
            }),
            StatusCode::OK,
        )
        .await;
    let cid = id(&created);
    let original_updated_at = created["item"]["updated_at"].as_str().unwrap().to_owned();

    // Reuse stored secret via channel_id with modified draft base_url; DB must remain untouched.
    let discovered = admin
        .call(
            &h,
            "POST",
            "/api/channels/discover",
            json!({
                "channel_id": cid,
                "name": "Discover Reuse Channel",
                "protocol": "openai",
                "base_url": upstream_url,
                "keys": []
            }),
            StatusCode::OK,
        )
        .await;
    assert_eq!(discovered["total"], 1);
    assert_eq!(discovered["items"], json!(["draft-reused-model"]));
    assert!(!discovered.to_string().contains(stored_secret));
    assert_eq!(
        seen_auth.lock().unwrap().as_slice(),
        &[format!("Bearer {stored_secret}")]
    );

    let after = admin
        .call(
            &h,
            "GET",
            &format!("/api/channels/{cid}"),
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(after["item"]["base_url"], original_url);
    assert_eq!(after["item"]["updated_at"], original_updated_at);
    assert_eq!(
        after["item"]["config"]["available_models"],
        json!(["old-model"])
    );

    // Explicit draft key takes precedence over stored key even when channel_id is provided.
    let override_secret = "override-draft-secret-9999";
    admin
        .call(
            &h,
            "POST",
            "/api/channels/discover",
            json!({
                "channel_id": cid,
                "name": "Discover Reuse Channel",
                "protocol": "openai",
                "base_url": upstream_url,
                "keys": [override_secret]
            }),
            StatusCode::OK,
        )
        .await;
    assert_eq!(
        seen_auth.lock().unwrap().last().map(String::as_str),
        Some(format!("Bearer {override_secret}").as_str())
    );

    // Nonexistent channel_id without keys returns 404.
    admin
        .call(
            &h,
            "POST",
            "/api/channels/discover",
            json!({
                "channel_id": Uuid::new_v4(),
                "name": "Missing Channel",
                "protocol": "openai",
                "base_url": upstream_url,
                "keys": []
            }),
            StatusCode::NOT_FOUND,
        )
        .await;

    // Neither keys nor channel_id returns 400.
    admin
        .call(
            &h,
            "POST",
            "/api/channels/discover",
            json!({
                "name": "No Secret Draft",
                "protocol": "openai",
                "base_url": upstream_url,
                "keys": []
            }),
            StatusCode::BAD_REQUEST,
        )
        .await;

    // Invalid proxy_id returns 400.
    admin
        .call(
            &h,
            "POST",
            "/api/channels/discover",
            json!({
                "channel_id": cid,
                "name": "Invalid Proxy Draft",
                "protocol": "openai",
                "base_url": upstream_url,
                "proxy_id": Uuid::new_v4(),
                "keys": []
            }),
            StatusCode::BAD_REQUEST,
        )
        .await;

    // Unknown fields are rejected by deny_unknown_fields.
    let (unknown_status, _, _) = h
        .request(
            "POST",
            "/api/channels/discover",
            json!({
                "channel_id": cid,
                "name": "Unknown Field Draft",
                "protocol": "openai",
                "base_url": upstream_url,
                "keys": [],
                "extra_unexpected_field": true
            }),
            Some(&admin.cookie),
            Some(&admin.csrf),
        )
        .await;
    assert!(
        unknown_status.is_client_error(),
        "expected 4xx for unknown field, got {unknown_status}"
    );

    // Non-admin user is forbidden.
    viewer
        .call(
            &h,
            "POST",
            "/api/channels/discover",
            json!({
                "channel_id": cid,
                "name": "Viewer Attempt",
                "protocol": "openai",
                "base_url": upstream_url,
                "keys": []
            }),
            StatusCode::FORBIDDEN,
        )
        .await;

    server.abort();
    h.finish().await;
}

#[tokio::test]
async fn channel_offboard_removes_routes_disables_empty_models_and_validates_inputs() {
    let h = Harness::new().await;
    let admin = Session::login(&h, "admin@example.test", "test-admin-password-123").await;
    h.user("offboard-viewer", 0).await;
    let viewer = Session::login(
        &h,
        "offboard-viewer@example.test",
        "ordinary-user-password-123",
    )
    .await;

    let ch_a = admin
        .call(
            &h,
            "POST",
            "/api/channels",
            json!({
                "name": "Offboard A",
                "protocol": "openai",
                "base_url": "https://a.example/v1",
                "keys": ["offboard-secret-a-1111"],
                "config": {"available_models": ["up-keep", "up-remove", "up-manual"], "auto_prune_models": true}
            }),
            StatusCode::OK,
        )
        .await;
    let cid_a = id(&ch_a);
    assert_eq!(ch_a["item"]["config"]["auto_prune_models"], true);

    let ch_b = admin
        .call(
            &h,
            "POST",
            "/api/channels",
            json!({
                "name": "Offboard B",
                "protocol": "openai",
                "base_url": "https://b.example/v1",
                "keys": ["offboard-secret-b-2222"],
                "config": {"available_models": ["up-shared"]}
            }),
            StatusCode::OK,
        )
        .await;
    let cid_b = id(&ch_b);

    // Public models:
    // - m-shared: routed to A (up-remove) and B (up-shared)
    // - m-only-a: routed only to A (up-remove)
    // - m-manual: routed only to A (up-manual)
    // - m-stale: routed only to A (up-gone-from-avail, NOT in A's available_models)
    for (name, routes) in [
        (
            "m-shared",
            json!([[{"channel_id": cid_a, "weight": 100, "upstream_model": "up-remove"}, {"channel_id": cid_b, "weight": 100, "upstream_model": "up-shared"}]]),
        ),
        (
            "m-only-a",
            json!([[{"channel_id": cid_a, "weight": 100, "upstream_model": "up-remove"}]]),
        ),
        (
            "m-manual",
            json!([[{"channel_id": cid_a, "weight": 100, "upstream_model": "up-manual"}]]),
        ),
        (
            "m-stale",
            json!([[{"channel_id": cid_a, "weight": 100, "upstream_model": "up-gone-from-avail"}]]),
        ),
    ] {
        admin
            .call(
                &h,
                "POST",
                "/api/models",
                json!({
                    "name": name,
                    "enabled": true,
                    "prices": {"input": 1000, "output": 2000, "cache_read": 0, "cache_write": 0},
                    "capabilities": ["stream"],
                    "routes": routes
                }),
                StatusCode::OK,
            )
            .await;
    }

    // 1. Specific offboard of "up-remove" removes A from m-shared (keeps enabled with B) and disables m-only-a.
    let res = admin
        .call(
            &h,
            "POST",
            &format!("/api/channels/{cid_a}/offboard"),
            json!({"upstream_models": ["up-remove"], "disable_empty_models": true, "remove_from_available": true}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(res["removed_routes"], 2);
    assert_eq!(res["affected_models"], json!(["m-only-a", "m-shared"]));
    assert_eq!(res["disabled_models"], json!(["m-only-a"]));
    assert_eq!(res["removed_upstream_models"], json!(["up-remove"]));
    assert_eq!(res["items"].as_array().unwrap().len(), 2);
    assert_eq!(res["items"][0]["name"], "m-only-a");
    assert_eq!(res["items"][0]["enabled"], false);
    assert_eq!(res["items"][1]["name"], "m-shared");
    assert_eq!(res["items"][1]["enabled"], true);
    assert_eq!(
        res["channel"]["config"]["available_models"],
        json!(["up-keep", "up-manual"])
    );

    let shared = admin
        .call(
            &h,
            "GET",
            "/api/models/m-shared",
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(shared["item"]["enabled"], true);
    assert_eq!(shared["item"]["routes"][0].as_array().unwrap().len(), 1);
    assert_eq!(
        shared["item"]["routes"][0][0]["channel_id"],
        cid_b.to_string()
    );

    let only_a = admin
        .call(
            &h,
            "GET",
            "/api/models/m-only-a",
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(only_a["item"]["enabled"], false);
    assert_eq!(only_a["item"]["routes"], json!([]));

    // Disabled model disappears from viewer catalog.
    let viewer_models = viewer
        .call(&h, "GET", "/api/models", Value::Null, StatusCode::OK)
        .await;
    let viewer_names: Vec<&str> = viewer_models["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["name"].as_str())
        .collect();
    assert!(viewer_names.contains(&"m-shared"));
    assert!(!viewer_names.contains(&"m-only-a"));

    // 2. Specific offboard with disable_empty_models=false keeps public model enabled with empty routes.
    let keep_enabled = admin
        .call(
            &h,
            "POST",
            &format!("/api/channels/{cid_a}/offboard"),
            json!({"upstream_models": ["up-manual"], "disable_empty_models": false}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(keep_enabled["removed_routes"], 1);
    assert_eq!(keep_enabled["disabled_models"], json!([]));
    let manual = admin
        .call(
            &h,
            "GET",
            "/api/models/m-manual",
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(manual["item"]["enabled"], true);
    assert_eq!(manual["item"]["routes"], json!([]));

    // 3. prune_missing=true prunes m-stale whose upstream model is not in available_models.
    let pruned = admin
        .call(
            &h,
            "POST",
            &format!("/api/channels/{cid_a}/offboard"),
            json!({"prune_missing": true, "disable_empty_models": true}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(pruned["removed_routes"], 1);
    assert_eq!(pruned["affected_models"], json!(["m-stale"]));
    assert_eq!(pruned["disabled_models"], json!(["m-stale"]));
    assert_eq!(
        pruned["removed_upstream_models"],
        json!(["up-gone-from-avail"])
    );

    // 4. Validation & auth checks.
    for bad in [
        json!({}),
        json!({"prune_missing": true, "upstream_models": ["up-keep"]}),
    ] {
        admin
            .call(
                &h,
                "POST",
                &format!("/api/channels/{cid_a}/offboard"),
                bad,
                StatusCode::BAD_REQUEST,
            )
            .await;
    }
    // Empty available_models refuses prune_missing=true.
    admin
        .call(
            &h,
            "PATCH",
            &format!("/api/channels/{cid_a}"),
            json!({"config": {"available_models": []}}),
            StatusCode::OK,
        )
        .await;
    admin
        .call(
            &h,
            "POST",
            &format!("/api/channels/{cid_a}/offboard"),
            json!({"prune_missing": true}),
            StatusCode::BAD_REQUEST,
        )
        .await;
    viewer
        .call(
            &h,
            "POST",
            &format!("/api/channels/{cid_a}/offboard"),
            json!({"upstream_models": ["up-keep"]}),
            StatusCode::FORBIDDEN,
        )
        .await;

    h.finish().await;
}
