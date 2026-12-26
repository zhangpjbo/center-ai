mod common;

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use center_ai::{
    billing::{self, Reservation, Settlement},
    jobs,
};
use common::Harness;
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::Mutex;
use uuid::Uuid;

async fn reserve(harness: &Harness, user_id: Uuid, key: Option<Uuid>, metadata: Value) -> Uuid {
    billing::reserve(
        &harness.state.pool,
        Reservation {
            user_id,
            api_key_id: key,
            model: "review-fixture",
            protocol: "chat",
            request_hash: "local-test-hash",
            idempotency_key: None,
            amount_micros: 200,
            price_snapshot: json!({"estimated_tokens":{"input_tokens":40,"output_tokens":160}}),
            metadata,
            model_concurrency: 10,
        },
    )
    .await
    .unwrap()
}

async fn settle(harness: &Harness, id: Uuid, status: &'static str, billed: i64, usage: Value) {
    billing::settle(
        &harness.state.pool,
        id,
        Settlement {
            status,
            billed_micros: billed,
            cost_micros: 0,
            usage,
            error_code: None,
            error_message: None,
            ttfb_ms: None,
            elapsed_ms: 10,
        },
    )
    .await
    .unwrap();
}

async fn confirm(
    harness: &Harness,
    request_id: Uuid,
    note: &str,
    cookie: Option<&str>,
    csrf: Option<&str>,
) -> (StatusCode, Value) {
    let (status, body, _) = harness
        .request(
            "POST",
            &format!("/api/settlement-reviews/{request_id}"),
            json!({"action":"confirm_estimate","note":note}),
            cookie,
            csrf,
        )
        .await;
    (status, body)
}

async fn books(harness: &Harness, id: Uuid) -> Value {
    sqlx::query_scalar(
        "SELECT jsonb_build_object('request',to_jsonb(r),'balance',u.balance_micros,'hold',u.reserved_micros,
             'key_used',k.used_micros,'key_hold',k.reserved_micros,
             'ledger',(SELECT jsonb_agg(to_jsonb(l) ORDER BY id) FROM ledger l WHERE l.user_id=r.user_id))
         FROM requests r JOIN users u ON u.id=r.user_id LEFT JOIN api_keys k ON k.id=r.api_key_id WHERE r.id=$1",
    )
    .bind(id)
    .fetch_one(&harness.state.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn only_admin_can_review_and_concurrent_replays_leave_the_books_unchanged() {
    let harness = Harness::new().await;
    let user = harness.user("review-owner", 1000).await;
    let other = harness.user("review-other", 1000).await;
    let (owner_cookie, owner_csrf, _) = harness
        .login("review-owner@example.test", "ordinary-user-password-123")
        .await;
    let (other_cookie, other_csrf, _) = harness
        .login("review-other@example.test", "ordinary-user-password-123")
        .await;
    let (admin_cookie, admin_csrf, admin) = harness
        .login("admin@example.test", "test-admin-password-123")
        .await;
    let key = Uuid::new_v4();
    sqlx::query("INSERT INTO api_keys(id,user_id,name,key_hash,prefix,tail) VALUES($1,$2,'fixture','not-a-key','test','test')")
        .bind(key).bind(user).execute(&harness.state.pool).await.unwrap();
    let id = reserve(&harness, user, Some(key), json!({"stream":true})).await;
    settle(
        &harness,
        id,
        "uncertain",
        74,
        json!({"source":"delivered_estimate","estimated_tokens":{"input_tokens":40,"output_tokens":34}}),
    )
    .await;
    let before = books(&harness, id).await;
    assert_eq!(before["balance"], 926);
    assert_eq!(before["key_used"], 74);
    assert_eq!(before["key_hold"], 0);
    assert_eq!(before["hold"], 0);
    assert_eq!(before["ledger"].as_array().unwrap().len(), 1);
    assert_eq!(before["ledger"][0]["amount_micros"], -74);

    let list = "/api/settlement-reviews";
    for (cookie, csrf, expected) in [
        (None, None, StatusCode::UNAUTHORIZED),
        (
            Some(owner_cookie.as_str()),
            Some(owner_csrf.as_str()),
            StatusCode::FORBIDDEN,
        ),
        (
            Some(other_cookie.as_str()),
            Some(other_csrf.as_str()),
            StatusCode::FORBIDDEN,
        ),
    ] {
        assert_eq!(
            harness
                .request("GET", list, Value::Null, cookie, None)
                .await
                .0,
            expected
        );
        assert_eq!(
            confirm(&harness, id, "evidence", cookie, csrf).await.0,
            expected
        );
    }
    let cookie = Some(admin_cookie.as_str());
    let csrf = Some(admin_csrf.as_str());
    assert_eq!(
        confirm(&harness, id, "evidence", cookie, None).await.0,
        StatusCode::FORBIDDEN
    );
    for bad_note in [" ", &"用".repeat(334), "bad\0note"] {
        assert_eq!(
            confirm(&harness, id, bad_note, cookie, csrf).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        harness
            .request(
                "POST",
                &format!("{list}/{id}"),
                json!({"action":"set_amount","note":"unused"}),
                cookie,
                csrf
            )
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        confirm(&harness, Uuid::new_v4(), "evidence", cookie, csrf)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let (status, pending, _) = harness
        .request("GET", list, Value::Null, cookie, None)
        .await;
    assert_eq!(status, StatusCode::OK, "{pending}");
    assert_eq!(pending["total"], 1);
    assert_eq!(
        pending["items"][0]["review_reason"],
        "missing_or_invalid_final_usage"
    );
    assert_eq!(pending["items"][0]["review_status"], "pending");
    assert_eq!(pending["items"][0]["stream"], true);
    assert!(pending["items"][0]["review"].is_null());

    let (first, replay, ()) = tokio::join!(
        confirm(&harness, id, " evidence ", cookie, csrf),
        confirm(&harness, id, "evidence", cookie, csrf),
        settle(&harness, id, "succeeded", 198, json!({"source":"upstream"})),
    );
    assert_eq!(first.0, StatusCode::OK, "{}", first.1);
    assert_eq!(first, replay);
    let review = &replay.1["review"];
    assert_eq!(review["actor_id"], admin.to_string());
    assert_eq!(review["note"], "evidence");
    assert_eq!(review["evidence"]["ledger_id"], before["ledger"][0]["id"]);
    assert_eq!(review["evidence"]["usage"], before["request"]["usage"]);
    assert!(review["evidence"]["usage"].get("tokens").is_none());
    assert_eq!(review["evidence"]["ledger_amount_micros"], -74);
    assert_eq!(
        confirm(&harness, id, "another note", cookie, csrf).await.0,
        StatusCode::CONFLICT
    );
    sqlx::query("UPDATE users SET role='admin' WHERE id=$1")
        .bind(other)
        .execute(&harness.state.pool)
        .await
        .unwrap();
    assert_eq!(
        confirm(
            &harness,
            id,
            "evidence",
            Some(&other_cookie),
            Some(&other_csrf)
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(books(&harness, id).await, before);
    let pending = harness
        .request("GET", list, Value::Null, cookie, None)
        .await
        .1;
    assert_eq!(pending["total"], 0);
    let confirmed = harness
        .request(
            "GET",
            "/api/settlement-reviews?status=confirmed",
            Value::Null,
            cookie,
            None,
        )
        .await
        .1;
    assert_eq!(confirmed["total"], 1);
    assert_eq!(confirmed["items"][0]["status"], "uncertain");
    let mut listed_review = confirmed["items"][0]["review"].clone();
    // PostgreSQL JSON uses +00:00; chrono serializes the same UTC instant as Z.
    assert_eq!(
        chrono::DateTime::parse_from_rfc3339(listed_review["reviewed_at"].as_str().unwrap())
            .unwrap(),
        chrono::DateTime::parse_from_rfc3339(review["reviewed_at"].as_str().unwrap()).unwrap(),
    );
    listed_review["reviewed_at"] = review["reviewed_at"].clone();
    assert_eq!(listed_review, *review);
    let events: Vec<Value> = sqlx::query_scalar("SELECT to_jsonb(a) FROM audit_events a WHERE action='settlement.confirm_estimate' AND target=$1")
        .bind(id.to_string()).fetch_all(&harness.state.pool).await.unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["actor_id"], admin.to_string());
    assert_eq!(events[0]["details"]["ledger_id"], before["ledger"][0]["id"]);
    for statement in [
        "UPDATE settlement_reviews SET note='replaced' WHERE request_id=$1",
        "DELETE FROM settlement_reviews WHERE request_id=$1",
    ] {
        assert!(
            sqlx::query(statement)
                .bind(id)
                .execute(&harness.state.pool)
                .await
                .is_err()
        );
    }
    harness.finish().await;
}

#[tokio::test]
async fn archival_preserves_overage_and_one_atomic_audit_without_retaining_private_metadata() {
    let harness = Harness::new().await;
    let user = harness.user("review-cap", 1000).await;
    let (admin_cookie, admin_csrf, _) = harness
        .login("admin@example.test", "test-admin-password-123")
        .await;
    let cookie = Some(admin_cookie.as_str());
    let csrf = Some(admin_csrf.as_str());
    let id = reserve(
        &harness,
        user,
        None,
        json!({
            "stream":false,"sent_to_upstream":true,"missing_usage_policy":"delivered",
            "ip":"192.0.2.1","client":"private-client","request_body":{"data":"private-content"}
        }),
    )
    .await;
    assert_eq!(
        confirm(&harness, id, "in progress", cookie, csrf).await.0,
        StatusCode::CONFLICT
    );
    let tokens = json!({"input_tokens":100,"output_tokens":171,"cache_read_tokens":0,"cache_write_tokens":0});
    settle(
        &harness,
        id,
        "succeeded",
        271,
        json!({"source":"upstream","tokens":tokens}),
    )
    .await;
    let historical = reserve(&harness, user, None, json!({})).await;
    settle(
        &harness,
        historical,
        "succeeded",
        0,
        json!({"source":"not_sent"}),
    )
    .await;
    assert_eq!(
        confirm(&harness, historical, "already exact", cookie, csrf)
            .await
            .0,
        StatusCode::CONFLICT
    );
    sqlx::query("UPDATE requests SET created_at=now()-interval '3651 days' WHERE user_id=$1")
        .bind(user)
        .execute(&harness.state.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO request_attempts(request_id,attempt,status_code,error_code,created_at,finished_at) VALUES($1,1,503,'upstream_rejected',now()-interval '3651 days',now()-interval '3651 days')")
        .bind(id).execute(&harness.state.pool).await.unwrap();
    jobs::seed(&harness.state).await.unwrap();
    assert_eq!(
        jobs::run(&harness.state, "log_cleanup").await.unwrap()["status"],
        "succeeded"
    );
    let before = books(&harness, id).await;
    assert_eq!(before["balance"], 800);
    assert_eq!(
        before["request"]["metadata"],
        json!({"archived":true,"stream":false,"sent_to_upstream":true,
        "unbilled_micros":71,"missing_usage_policy":"delivered"})
    );
    assert_eq!(before["request"]["review_reason"], "reservation_exceeded");
    assert!(
        books(&harness, historical).await["request"]["metadata"]
            .get("stream")
            .is_none()
    );

    sqlx::query("ALTER TABLE audit_events ADD CONSTRAINT test_audit_failure CHECK (action <> 'settlement.confirm_estimate')")
        .execute(&harness.state.pool).await.unwrap();
    assert!(
        !confirm(&harness, id, "original cap", cookie, csrf)
            .await
            .0
            .is_success()
    );
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM settlement_reviews")
        .fetch_one(&harness.state.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    sqlx::query("ALTER TABLE audit_events DROP CONSTRAINT test_audit_failure")
        .execute(&harness.state.pool)
        .await
        .unwrap();
    let (first, second) = tokio::join!(
        confirm(&harness, id, "cap verified", cookie, csrf),
        confirm(&harness, id, "retain original", cookie, csrf),
    );
    let (winner, loser) = if first.0 == StatusCode::OK {
        (first, second)
    } else {
        (second, first)
    };
    assert_eq!(winner.0, StatusCode::OK, "{}", winner.1);
    assert_eq!(loser.0, StatusCode::CONFLICT);
    let evidence = &winner.1["review"]["evidence"];
    assert_eq!(evidence["unbilled_micros"], 71);
    assert_eq!(evidence["usage"]["source"], "upstream");
    assert_eq!(evidence["usage"]["tokens"], tokens);
    assert_eq!(evidence["review_reason"], "reservation_exceeded");
    assert_eq!(evidence["attempts"][0]["error_code"], "upstream_rejected");
    assert_eq!(evidence["stream"], false);
    assert_eq!(evidence["ledger_amount_micros"], -200);
    assert!(!evidence.to_string().contains("private-content"));
    assert_eq!(before, books(&harness, id).await);

    let broken = Uuid::new_v4();
    sqlx::query("INSERT INTO requests(id,user_id,model,protocol,status,request_hash,billed_micros,finished_at) VALUES($1,$2,'historic','chat','uncertain','n/a',30,now())")
        .bind(broken).bind(user).execute(&harness.state.pool).await.unwrap();
    assert_eq!(
        confirm(&harness, broken, "no ledger", cookie, csrf).await.0,
        StatusCode::CONFLICT
    );
    sqlx::query("INSERT INTO ledger(user_id,request_id,operation_id,kind,amount_micros,balance_after_micros,note) VALUES($1,$2,$2,'usage',-20,800,'inconsistent fixture')")
        .bind(user).bind(broken).execute(&harness.state.pool).await.unwrap();
    assert_eq!(
        confirm(&harness, broken, "wrong amount", cookie, csrf)
            .await
            .0,
        StatusCode::CONFLICT
    );
    let counts: (i64, i64) = sqlx::query_as("SELECT (SELECT count(*) FROM settlement_reviews),(SELECT count(*) FROM audit_events WHERE action='settlement.confirm_estimate')")
        .fetch_one(&harness.state.pool).await.unwrap();
    assert_eq!(counts, (1, 1));
    harness.finish().await;
}

#[tokio::test]
async fn startup_recovery_uses_the_admitted_policy_and_keeps_zero_charge_uncertain() {
    let harness = Harness::new().await;
    let user = harness.user("review-recovery", 1000).await;
    let legacy = reserve(
        &harness,
        user,
        None,
        json!({"stream":false,"sent_to_upstream":true}),
    )
    .await;
    let delivered = reserve(
        &harness,
        user,
        None,
        json!({"stream":true,"sent_to_upstream":true,"missing_usage_policy":"delivered"}),
    )
    .await;
    sqlx::query("INSERT INTO settings(key,value) VALUES('routing','{\"missing_usage\":\"reservation\"}') ON CONFLICT(key) DO UPDATE SET value=settings.value||excluded.value")
        .execute(&harness.state.pool).await.unwrap();
    assert_eq!(jobs::recover(&harness.state).await.unwrap(), 2);
    assert_eq!(jobs::recover(&harness.state).await.unwrap(), 0);
    for (id, amount, source) in [
        (legacy, 200, "recovery_reservation_estimate"),
        (delivered, 0, "undelivered"),
    ] {
        let booked = books(&harness, id).await;
        assert_eq!(booked["request"]["status"], "uncertain");
        assert_eq!(booked["request"]["review_reason"], "process_restarted");
        assert_eq!(booked["request"]["usage"]["source"], source);
        assert!(booked["request"]["usage"].get("tokens").is_none());
        assert_eq!(booked["request"]["billed_micros"], amount);
        assert_eq!(booked["balance"], 800);
        assert_eq!(booked["hold"], 0);
        assert_eq!(booked["ledger"].as_array().unwrap().len(), 2);
    }
    harness.finish().await;
}

async fn compatible_chat(
    State(seen): State<Arc<Mutex<Vec<Value>>>>,
    Json(body): Json<Value>,
) -> Response {
    seen.lock().await.push(body.clone());
    let mode = body["messages"][0]["content"].as_str().unwrap_or("");
    if mode == "wrong-content-type" {
        return Json(json!({"choices":[]})).into_response();
    }
    let content = json!({"choices":[{"index":0,"delta":{"content":"ok"},"finish_reason":null}],
                         "usage":{"prompt_tokens":1,"completion_tokens":1}});
    let finish = json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}],"usage":null});
    let mut events = format!("data: {content}\n\ndata: {finish}\n\n");
    if body["stream_options"]["include_usage"] == true && mode != "no-tail" {
        let output = match mode {
            "invalid-tail" => json!(-2),
            "overflow" => json!(u64::MAX),
            _ => json!(2),
        };
        let tail = json!({"choices":[],"usage":{"prompt_tokens":7,"completion_tokens":output}});
        events.push_str(&format!("data: {tail}\n\n"));
    }
    events.push_str("data: [DONE]\n\n");
    ([("content-type", "text/event-stream")], events).into_response()
}

#[tokio::test]
async fn compatible_chat_requests_final_usage_and_never_upgrades_an_estimate_to_exact() {
    let harness = Harness::new().await;
    let user = harness.user("review-stream", 10000).await;
    let (cookie, csrf, _) = harness
        .login("review-stream@example.test", "ordinary-user-password-123")
        .await;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let mock = Router::new()
        .route("/v1/chat/completions", post(compatible_chat))
        .with_state(seen.clone());
    let server = tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });
    let channel = Uuid::new_v4();
    let key = Uuid::new_v4();
    let cipher = harness
        .state
        .crypto
        .seal("local-fixture", &format!("channel-key:{key}"))
        .unwrap();
    sqlx::query("INSERT INTO channels(id,name,protocol,base_url,config,status) VALUES($1,'fixture','openai',$2,'{\"guard\":false,\"limit_guard\":false}','ok')")
        .bind(channel).bind(endpoint).execute(&harness.state.pool).await.unwrap();
    sqlx::query(
        "INSERT INTO channel_keys(id,channel_id,secret_cipher,tail) VALUES($1,$2,$3,'test')",
    )
    .bind(key)
    .bind(channel)
    .bind(cipher)
    .execute(&harness.state.pool)
    .await
    .unwrap();
    let group = Uuid::new_v4();
    sqlx::query("INSERT INTO model_groups(id,name,rate_ppm) VALUES($1,'fixture',1000000)")
        .bind(group)
        .execute(&harness.state.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO models(name,group_id,prices,capabilities,routes) VALUES('review-stream',$1,$2,'[\"stream\"]',$3)")
        .bind(group).bind(json!({"input":1000000,"output":1000000,"cache_read":0,"cache_write":0}))
        .bind(json!([[{"channel_id":channel,"weight":100,"upstream_model":"chat-fixture"}]]))
        .execute(&harness.state.pool).await.unwrap();
    let calls = [
        ("chat", "exact-default", None),
        (
            "chat",
            "exact-with-options",
            Some(json!({"include_usage":false,"include_obfuscation":true})),
        ),
        ("messages", "exact-converted", None),
        ("chat", "no-tail", Some(Value::Null)),
        ("chat", "invalid-tail", None),
        ("chat", "overflow", None),
        ("chat", "wrong-content-type", None),
    ];
    for (index, (protocol, mode, options)) in calls.into_iter().enumerate() {
        let mut body = json!({"protocol":protocol,"model":"review-stream","messages":[{"role":"user","content":mode}],"stream":true,"max_tokens":8});
        if let Some(options) = options {
            body["stream_options"] = options;
        }
        let (status, output, _) = harness
            .request("POST", "/api/play", body, Some(&cookie), Some(&csrf))
            .await;
        if mode == "wrong-content-type" {
            assert_eq!(status, StatusCode::BAD_GATEWAY, "{output}");
        } else {
            assert_eq!(status, StatusCode::OK, "{mode}: {output}");
        }
        let (id, state, billed, usage, reason): (Uuid, String, i64, Value, Option<String>) =
            sqlx::query_as("SELECT id,status,billed_micros,usage,review_reason FROM requests WHERE user_id=$1 ORDER BY created_at DESC LIMIT 1")
                .bind(user).fetch_one(&harness.state.pool).await.unwrap();
        let book = books(&harness, id).await;
        assert_eq!(book["ledger"].as_array().unwrap().len(), index + 1);
        assert_eq!(book["hold"], 0);
        if mode.starts_with("exact") {
            assert_eq!(state, "succeeded", "{mode}: {usage}");
            assert!(reason.is_none());
            assert_eq!(usage["source"], "upstream");
            assert_eq!(usage["tokens"]["input_tokens"], 7);
            assert_eq!(usage["tokens"]["output_tokens"], 2);
            assert_eq!(billed, 9);
        } else {
            assert_eq!(state, "uncertain", "{mode}");
            assert_eq!(usage["requires_review"], true);
            if mode == "overflow" {
                assert_eq!(reason.as_deref(), Some("unpriceable_usage"));
                assert_eq!(usage["tokens"]["output_tokens"].as_u64(), Some(u64::MAX));
                assert_eq!(usage["pricing_error"]["user"], true);
                assert!(book["request"]["metadata"]["unbilled_micros"].is_null());
            } else if mode == "wrong-content-type" {
                assert_eq!(reason.as_deref(), Some("invalid_upstream_response"));
                let recorded: Option<i32> = sqlx::query_scalar(
                    "SELECT status_code FROM request_attempts WHERE request_id=$1",
                )
                .bind(id)
                .fetch_one(&harness.state.pool)
                .await
                .unwrap();
                assert_eq!(recorded, Some(200));
            } else {
                assert_eq!(reason.as_deref(), Some("missing_or_invalid_final_usage"));
                assert!(usage.get("tokens").is_none());
            }
        }
    }
    for invalid in [json!("yes"), json!({"include_usage":"true"})] {
        let bad = json!({"protocol":"chat","model":"review-stream","messages":[],"stream":true,"max_tokens":8,"stream_options":invalid});
        assert_eq!(
            harness
                .request("POST", "/api/play", bad, Some(&cookie), Some(&csrf))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    let requests: i64 = sqlx::query_scalar("SELECT count(*) FROM requests WHERE user_id=$1")
        .bind(user)
        .fetch_one(&harness.state.pool)
        .await
        .unwrap();
    let upstream = seen.lock().await;
    assert_eq!(requests, 7);
    assert_eq!(upstream.len(), 7);
    assert!(
        upstream
            .iter()
            .all(|body| body["stream_options"]["include_usage"] == true)
    );
    assert_eq!(upstream[1]["stream_options"]["include_obfuscation"], true);
    drop(upstream);
    server.abort();
    let _ = server.await;
    harness.finish().await;
}
