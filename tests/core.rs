mod common;
use axum::http::StatusCode;
use center_ai::{
    billing::{self, Reservation, Settlement},
    crypto,
    models::User,
};
use common::Harness;
use serde_json::json;
use uuid::Uuid;

#[tokio::test]
async fn authentication_authorization_csrf_and_private_wallets() {
    let h = Harness::new().await;
    assert_eq!(
        h.request("GET", "/api/auth/me", json!(null), None, None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        h.request(
            "POST",
            "/api/auth/login",
            json!({"email":"admin@example.test","password":"bad-password"}),
            None,
            None
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    let (cookie, csrf, admin) = h
        .login("admin@example.test", "test-admin-password-123")
        .await;
    let user_a = h.user("alice", 0).await;
    let user_b = h.user("bob", 1000).await;
    let adjustment = json!({"user_id":user_a,"operation_id":Uuid::new_v4(),"amount_micros":1_000_000,"note":"test topup"});
    assert_eq!(
        h.request(
            "POST",
            "/api/wallet/adjust",
            adjustment.clone(),
            Some(&cookie),
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        h.request(
            "POST",
            "/api/wallet/adjust",
            adjustment.clone(),
            Some(&cookie),
            Some("wrong-token")
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    for _ in 0..2 {
        assert_eq!(
            h.request(
                "POST",
                "/api/wallet/adjust",
                adjustment.clone(),
                Some(&cookie),
                Some(&csrf)
            )
            .await
            .0,
            StatusCode::OK
        );
    }
    let (user_cookie, user_csrf, _) = h
        .login("alice@example.test", "ordinary-user-password-123")
        .await;
    assert_eq!(h.request("POST","/api/wallet/adjust",json!({"user_id":admin,"operation_id":Uuid::new_v4(),"amount_micros":10,"note":"unauthorized"}),Some(&user_cookie),Some(&user_csrf)).await.0,StatusCode::FORBIDDEN);
    assert_eq!(
        h.request(
            "GET",
            &format!("/api/wallet?user_id={user_b}"),
            json!(null),
            Some(&user_cookie),
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let (status, wallet, _) = h
        .request("GET", "/api/wallet", json!(null), Some(&user_cookie), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(wallet["wallet"]["balance_micros"], 1_000_000);
    assert_eq!(wallet["total"], 1);
    let (status, profile, _) = h
        .request("GET", "/api/auth/me", json!(null), Some(&cookie), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(profile["user"].get("password_hash").is_none());
    assert_eq!(
        h.request(
            "POST",
            "/api/auth/logout",
            json!({}),
            Some(&cookie),
            Some(&csrf)
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        h.request("GET", "/api/auth/me", json!(null), Some(&cookie), None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    h.finish().await;
}

fn reservation(user: Uuid, amount: i64) -> Reservation<'static> {
    Reservation {
        user_id: user,
        api_key_id: None,
        model: "test-model",
        protocol: "chat",
        request_hash: "hash",
        idempotency_key: None,
        amount_micros: amount,
        price_snapshot: json!({}),
        metadata: json!({}),
        model_concurrency: 100,
    }
}
fn settlement(amount: i64) -> Settlement {
    Settlement {
        status: "succeeded",
        billed_micros: amount,
        cost_micros: amount / 2,
        usage: json!({"input_tokens":100}),
        error_code: None,
        error_message: None,
        ttfb_ms: Some(10),
        elapsed_ms: 50,
    }
}

#[tokio::test]
async fn concurrent_reservations_and_idempotent_settlement_preserve_ledger() {
    let h = Harness::new().await;
    let user = h.user("payer", 1000).await;
    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..10 {
        let pool = h.state.pool.clone();
        tasks.spawn(async move { billing::reserve(&pool, reservation(user, 300)).await });
    }
    let mut ids = Vec::new();
    while let Some(result) = tasks.join_next().await {
        if let Ok(id) = result.unwrap() {
            ids.push(id);
        }
    }
    assert_eq!(ids.len(), 3);
    let row: User = sqlx::query_as("SELECT * FROM users WHERE id=$1")
        .bind(user)
        .fetch_one(&h.state.pool)
        .await
        .unwrap();
    assert_eq!(row.reserved_micros, 900);
    for id in ids {
        let (a, b) = tokio::join!(
            billing::settle(&h.state.pool, id, settlement(200)),
            billing::settle(&h.state.pool, id, settlement(200))
        );
        a.unwrap();
        b.unwrap();
    }
    let row: User = sqlx::query_as("SELECT * FROM users WHERE id=$1")
        .bind(user)
        .fetch_one(&h.state.pool)
        .await
        .unwrap();
    assert_eq!(row.balance_micros, 400);
    assert_eq!(row.reserved_micros, 0);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM ledger WHERE user_id=$1")
        .bind(user)
        .fetch_one(&h.state.pool)
        .await
        .unwrap();
    assert_eq!(count, 3);
    let operation = Uuid::new_v4();
    assert!(
        billing::adjust(&h.state.pool, user, user, operation, -401, "overdraft")
            .await
            .is_err()
    );
    let mut r = reservation(user, 100);
    r.idempotency_key = Some("same-key");
    let id = billing::reserve(&h.state.pool, r).await.unwrap();
    let mut r = reservation(user, 100);
    r.idempotency_key = Some("same-key");
    assert_eq!(
        billing::reserve(&h.state.pool, r).await.unwrap_err().code,
        "idempotency_replayed"
    );
    billing::settle(
        &h.state.pool,
        id,
        Settlement {
            status: "cancelled",
            billed_micros: 0,
            ..settlement(0)
        },
    )
    .await
    .unwrap();
    h.finish().await;
}

#[tokio::test]
async fn redemption_is_atomic_across_users_and_settings_use_real_stats() {
    let h = Harness::new().await;
    let a = h.user("redeemer-a", 0).await;
    let b = h.user("redeemer-b", 0).await;
    let (cookie, csrf, _) = h
        .login("admin@example.test", "test-admin-password-123")
        .await;
    let (status, value, _) = h
        .request(
            "POST",
            "/api/codes",
            json!({"amount_micros":500,"count":1,"expires_days":30}),
            Some(&cookie),
            Some(&csrf),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let hash = crypto::digest(value["items"][0]["code"].as_str().unwrap());
    let (ra, rb) = tokio::join!(
        billing::redeem(&h.state.pool, a, &hash),
        billing::redeem(&h.state.pool, b, &hash)
    );
    assert_ne!(ra.is_ok(), rb.is_ok());
    let total: i64 =
        sqlx::query_scalar("SELECT sum(balance_micros)::bigint FROM users WHERE id=ANY($1)")
            .bind(vec![a, b])
            .fetch_one(&h.state.pool)
            .await
            .unwrap();
    assert_eq!(total, 500);
    let (status, value, _) = h
        .request("GET", "/api/stats", json!(null), Some(&cookie), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    assert_eq!(value["summary"]["requests"], 0);
    assert_eq!(value["daily"], json!([]));
    let (status, value, _) = h
        .request(
            "POST",
            "/api/settings/site",
            json!({"registration":true,"email_domains":["example.test"]}),
            Some(&cookie),
            Some(&csrf),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    assert_eq!(
        h.request(
            "POST",
            "/api/auth/register",
            json!({"email":"new@unapproved.test","name":"New","password":"new-user-password-123"}),
            None,
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        h.request(
            "POST",
            "/api/auth/register",
            json!({"email":"new@example.test","name":"New","password":"new-user-password-123"}),
            None,
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        h.request(
            "POST",
            "/api/settings/site",
            json!({"mail":true}),
            Some(&cookie),
            Some(&csrf)
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    h.finish().await;
}

#[tokio::test]
async fn cloudflare_tunnel_origin_login_and_csrf_succeed_while_cross_site_fails() {
    use axum::{body::Body, extract::ConnectInfo, http::Request};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    let h = Harness::new().await;
    let send = |method: &'static str,
                path: &'static str,
                body: serde_json::Value,
                extra_headers: Vec<(&'static str, String)>| {
        let router = h.router.clone();
        async move {
            let mut builder = Request::builder()
                .method(method)
                .uri(path)
                .header("content-type", "application/json");
            for (k, v) in extra_headers {
                builder = builder.header(k, v);
            }
            let mut req = builder.body(Body::from(body.to_string())).unwrap();
            req.extensions_mut().insert(ConnectInfo(
                "127.0.0.1:50000".parse::<std::net::SocketAddr>().unwrap(),
            ));
            let res = router.oneshot(req).await.unwrap();
            let status = res.status();
            let set_cookie = res
                .headers()
                .get("set-cookie")
                .map(|v| v.to_str().unwrap().to_string());
            let bytes = res.into_body().collect().await.unwrap().to_bytes();
            let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or(json!({}));
            (status, json, set_cookie)
        }
    };

    let creds = json!({"email":"admin@example.test","password":"test-admin-password-123"});

    // 1. Standard Cloudflare Tunnel: Origin + Host + Cf-Visitor https
    let (status, body, set_cookie) = send(
        "POST",
        "/api/auth/login",
        creds.clone(),
        vec![
            ("origin", "https://ai.tunnel.example".into()),
            ("host", "ai.tunnel.example".into()),
            ("cf-visitor", r#"{"scheme":"https"}"#.into()),
            ("x-forwarded-proto", "https".into()),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let full_cookie = set_cookie.expect("expected Set-Cookie");
    assert!(full_cookie.contains("; Secure"), "{full_cookie}");
    let cookie = full_cookie.split(';').next().unwrap().to_string();
    let csrf = body["csrf_token"].as_str().unwrap().to_string();

    // Mutating CSRF-protected call over the same tunnel succeeds
    let (status, _, _) = send(
        "POST",
        "/api/auth/logout",
        json!({}),
        vec![
            ("origin", "https://ai.tunnel.example".into()),
            ("host", "ai.tunnel.example".into()),
            ("cf-visitor", r#"{"scheme":"https"}"#.into()),
            ("cookie", cookie),
            ("x-csrf-token", csrf),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // 2. Cloudflare Tunnel with httpHostHeader overriding Host to 127.0.0.1,
    //    browser sends Sec-Fetch-Site: same-origin
    let (status, body, _) = send(
        "POST",
        "/api/auth/login",
        creds.clone(),
        vec![
            ("origin", "https://custom.tunnel.example".into()),
            ("host", "127.0.0.1:80".into()),
            ("cf-ray", "1234567890abcdef-SIN".into()),
            ("cf-visitor", r#"{"scheme":"https"}"#.into()),
            ("sec-fetch-site", "same-origin".into()),
            ("referer", "https://custom.tunnel.example/".into()),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // 3. Cross-site request with mismatched Origin must still be rejected
    let (status, _, _) = send(
        "POST",
        "/api/auth/login",
        creds.clone(),
        vec![
            ("origin", "https://evil.example".into()),
            ("host", "ai.tunnel.example".into()),
            ("cf-visitor", r#"{"scheme":"https"}"#.into()),
            ("sec-fetch-site", "cross-site".into()),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _, _) = send(
        "POST",
        "/api/auth/login",
        creds,
        vec![
            ("origin", "https://evil.example".into()),
            ("host", "localhost:8080".into()),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    h.finish().await;
}
