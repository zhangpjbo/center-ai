mod common;

use axum::http::StatusCode;
use center_ai::billing;
use common::Harness;
use serde_json::json;
use uuid::Uuid;

const PATH: &str = "/api/wallet/topup-all";

#[tokio::test]
async fn credits_all_accounts_beyond_the_user_list_page_limit() {
    let harness = Harness::new().await;
    let (cookie, csrf, _) = harness
        .login("admin@example.test", "test-admin-password-123")
        .await;
    sqlx::query(
        "INSERT INTO users(id,email,name,password_hash,role)
         SELECT gen_random_uuid(),'bulk-'||number||'@example.test','分页用户','unused','user'
         FROM generate_series(1,203) AS number",
    )
    .execute(&harness.state.pool)
    .await
    .unwrap();
    let (status, page, _) = harness
        .request(
            "GET",
            "/api/users?limit=10",
            json!(null),
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page["items"].as_array().unwrap().len(), 10);
    assert_eq!(page["total"], 204);
    let batch = Uuid::new_v4();
    let (status, receipt, _) = harness.request("POST", PATH,
        json!({"operation_id":batch,"amount_micros":1,"expected_count":page["total"],"note":"全部账号"}),
        Some(&cookie), Some(&csrf)).await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    assert_eq!(receipt["recipient_count"], 204);
    let credited: (i64, i64) = sqlx::query_as(
        "SELECT count(*),count(*) FILTER(WHERE u.balance_micros=1 AND l.amount_micros=1 AND l.balance_after_micros=1)
         FROM users u JOIN ledger l ON l.user_id=u.id WHERE l.topup_batch_id=$1",
    ).bind(batch).fetch_one(&harness.state.pool).await.unwrap();
    assert_eq!(credited, (204, 204));
    harness.finish().await;
}

#[tokio::test]
async fn concurrent_replays_credit_each_account_once_and_keep_the_original_recipients() {
    let harness = Harness::new().await;
    let (cookie, csrf, admin) = harness
        .login("admin@example.test", "test-admin-password-123")
        .await;
    let member = harness.user("member", 200).await;
    let disabled = harness.user("disabled", 321).await;
    sqlx::query("UPDATE users SET reserved_micros=100 WHERE id=$1")
        .bind(member)
        .execute(&harness.state.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET enabled=false WHERE id=$1")
        .bind(disabled)
        .execute(&harness.state.pool)
        .await
        .unwrap();
    let batch = Uuid::new_v4();
    let amount = 1_000_001;
    let body = json!({"operation_id":batch,"amount_micros":amount,"note":"  活动赠金  ","expected_count":3});
    let post = |body| harness.request("POST", PATH, body, Some(&cookie), Some(&csrf));
    let (first, duplicate) = tokio::join!(post(body.clone()), post(body.clone()));
    let later = harness.user("later", 42).await;
    let replay = post(body.clone()).await;
    for (status, receipt, _) in [first, duplicate, replay] {
        assert_eq!(status, StatusCode::OK, "{receipt}");
        assert_eq!(receipt, json!({"operation_id":batch,"recipient_count":3}));
    }
    for (field, changed) in [
        ("amount_micros", json!(2)),
        ("note", json!("不同备注")),
        ("expected_count", json!(4)),
    ] {
        let mut changed_body = body.clone();
        changed_body[field] = changed;
        assert_eq!(post(changed_body).await.0, StatusCode::CONFLICT);
    }
    for (user, initial, reserved) in [
        (admin, 0, 0),
        (member, 200, 100),
        (disabled, 321, 0),
        (later, 42, 0),
    ] {
        let (status, wallet, _) = harness
            .request(
                "GET",
                &format!("/api/wallet?user_id={user}"),
                json!(null),
                Some(&cookie),
                None,
            )
            .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(wallet["wallet"]["reserved_micros"], reserved);
        if user == later {
            assert_eq!(wallet["wallet"]["balance_micros"], initial);
            assert_eq!(wallet["total"], 0);
        } else {
            assert_eq!(wallet["wallet"]["balance_micros"], initial + amount);
            assert_eq!(wallet["total"], 1);
            let entry = &wallet["items"][0];
            assert_eq!(entry["topup_batch_id"], json!(batch));
            assert_eq!(entry["actor_id"], json!(admin));
            assert_eq!(entry["kind"], "adjustment");
            assert_eq!(entry["note"], "活动赠金");
            assert_eq!(entry["amount_micros"], amount);
            assert_eq!(entry["balance_after_micros"], initial + amount);
        }
    }
    harness.finish().await;
}

#[tokio::test]
async fn unauthorized_invalid_stale_or_overflowing_batches_change_nothing() {
    let harness = Harness::new().await;
    let (cookie, csrf, admin) = harness
        .login("admin@example.test", "test-admin-password-123")
        .await;
    let member = harness.user("member", i64::MAX).await;
    let (user_cookie, user_csrf, _) = harness
        .login("member@example.test", "ordinary-user-password-123")
        .await;
    let body = json!({"operation_id":Uuid::new_v4(),"expected_count":2,"amount_micros":1,"note":"活动赠金"});
    for (session, token, expected) in [
        (None, None, StatusCode::UNAUTHORIZED),
        (Some(&cookie), None, StatusCode::FORBIDDEN),
        (Some(&user_cookie), Some(&user_csrf), StatusCode::FORBIDDEN),
    ] {
        assert_eq!(
            harness
                .request(
                    "POST",
                    PATH,
                    body.clone(),
                    session.map(String::as_str),
                    token.map(String::as_str)
                )
                .await
                .0,
            expected
        );
    }
    let post = |body| harness.request("POST", PATH, body, Some(&cookie), Some(&csrf));
    for (field, invalid) in [
        ("amount_micros", json!(0)),
        ("amount_micros", json!(-1)),
        ("expected_count", json!(0)),
        ("note", json!("  ")),
        ("note", json!("中".repeat(334))),
        ("note", json!("a\0b")),
    ] {
        let mut bad_body = body.clone();
        bad_body[field] = invalid;
        assert_eq!(post(bad_body).await.0, StatusCode::BAD_REQUEST);
    }
    let mut stale = body.clone();
    stale["expected_count"] = json!(1);
    let (status, error, _) = post(stale).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["error"]["code"], "recipient_count_changed");
    let (status, error, _) = post(body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert!(error["error"]["message"].as_str().unwrap().contains("余额"));
    let untouched: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM wallet_topup_batches),(SELECT count(*) FROM ledger),
                (SELECT balance_micros FROM users WHERE id=$1),(SELECT balance_micros FROM users WHERE id=$2)",
    ).bind(admin).bind(member).fetch_one(&harness.state.pool).await.unwrap();
    assert_eq!(untouched, (0, 0, 0, i64::MAX));
    harness.finish().await;
}

#[tokio::test]
async fn simultaneous_batches_and_individual_adjustment_preserve_running_balances() {
    let harness = Harness::new().await;
    let (_, _, admin) = harness
        .login("admin@example.test", "test-admin-password-123")
        .await;
    let member = harness.user("member", 1000).await;
    let pool = &harness.state.pool;
    let (first, second, adjustment) = tokio::join!(
        billing::topup_all(pool, admin, Uuid::new_v4(), 10, "第一批", 2),
        billing::topup_all(pool, admin, Uuid::new_v4(), 20, "第二批", 2),
        billing::adjust(pool, member, admin, Uuid::new_v4(), -60, "单人调账")
    );
    assert_eq!(first.unwrap(), 2);
    assert_eq!(second.unwrap(), 2);
    adjustment.unwrap();
    for (user, mut balance, final_balance) in [(admin, 0, 30), (member, 1000, 970)] {
        let entries: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT amount_micros,balance_after_micros FROM ledger WHERE user_id=$1 ORDER BY id",
        )
        .bind(user)
        .fetch_all(pool)
        .await
        .unwrap();
        for (amount, after) in entries {
            balance += amount;
            assert_eq!(balance, after);
        }
        assert_eq!(balance, final_balance);
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT balance_micros FROM users WHERE id=$1")
                .bind(user)
                .fetch_one(pool)
                .await
                .unwrap(),
            final_balance
        );
    }
    harness.finish().await;
}
