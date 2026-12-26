mod common;

use center_ai::{
    billing::{self, Reservation, Settlement},
    gateway::routing::{self, AttemptAdmission},
};
use common::Harness;
use serde_json::{Value, json};
use uuid::Uuid;

async fn request(h: &Harness, user: Uuid) -> Uuid {
    billing::reserve(
        &h.state.pool,
        Reservation {
            user_id: user,
            api_key_id: None,
            model: "limits",
            protocol: "chat",
            request_hash: "boundary-fixture",
            idempotency_key: None,
            amount_micros: 0,
            price_snapshot: json!({}),
            metadata: json!({}),
            model_concurrency: 100,
        },
    )
    .await
    .unwrap()
}

async fn close(h: &Harness, id: Uuid) {
    billing::settle(
        &h.state.pool,
        id,
        Settlement {
            status: "failed",
            billed_micros: 0,
            cost_micros: 0,
            usage: json!({}),
            error_code: None,
            error_message: None,
            ttfb_ms: None,
            elapsed_ms: 0,
        },
    )
    .await
    .unwrap();
}

async fn admission(
    h: &Harness,
    user: Uuid,
    channel: Uuid,
    session: Option<&str>,
    expected: Option<&str>,
) {
    let id = request(h, user).await;
    let result = routing::admit_attempt(
        &h.state,
        AttemptAdmission {
            channel_id: channel,
            request_id: id,
            attempt: 1,
            reserved_cost: 1,
            sticky_key: None,
            session_hash: session,
            sticky_minutes: 30,
            fixed_key: false,
        },
    )
    .await;
    match (result, expected) {
        (Ok((_, _, attempt)), None) => {
            routing::finish_attempt(&h.state.pool, attempt, None, None, 0, 0)
                .await
                .unwrap()
        }
        (Err(error), Some(code)) => assert_eq!(error.code, code),
        (Ok(_), Some(code)) => panic!("admission should reject with {code}"),
        (Err(error), None) => panic!("admission unexpectedly rejected: {}", error.code),
    }
    close(h, id).await;
}

#[tokio::test]
async fn channel_windows_midnight_cooldown_and_expired_sessions_restore_admission() {
    let h = Harness::new().await;
    let user = h.user("channel-boundaries", 0).await;
    let channel = Uuid::new_v4();
    let key = Uuid::new_v4();
    let cipher = h
        .state
        .crypto
        .seal("fixture-key", &format!("channel-key:{key}"))
        .unwrap();
    sqlx::query("INSERT INTO channels(id,name,protocol,base_url,config) VALUES($1,'boundary fixture','openai','http://127.0.0.1:1',$2)")
        .bind(channel).bind(json!({"limit_guard":false,"window_limit_micros":100})).execute(&h.state.pool).await.unwrap();
    sqlx::query(
        "INSERT INTO channel_keys(id,channel_id,secret_cipher,tail) VALUES($1,$2,$3,'-key')",
    )
    .bind(key)
    .bind(channel)
    .bind(cipher)
    .execute(&h.state.pool)
    .await
    .unwrap();
    let history = request(&h, user).await;
    close(&h, history).await;
    let historic_attempt: i64 = sqlx::query_scalar("INSERT INTO request_attempts(request_id,channel_id,channel_key_id,attempt,cost_micros,finished_at) VALUES($1,$2,$3,1,100,now()) RETURNING id")
        .bind(history).bind(channel).bind(key).fetch_one(&h.state.pool).await.unwrap();
    admission(&h, user, channel, None, Some("channel_limit")).await;
    sqlx::query(
        "UPDATE request_attempts SET created_at=now()-interval '5 hours 1 second' WHERE id=$1",
    )
    .bind(historic_attempt)
    .execute(&h.state.pool)
    .await
    .unwrap();
    admission(&h, user, channel, None, None).await;

    sqlx::query("UPDATE channels SET config=$1 WHERE id=$2")
        .bind(json!({"limit_guard":false,"daily_limit_micros":100}))
        .bind(channel)
        .execute(&h.state.pool)
        .await
        .unwrap();
    // Shanghai midnight is 16:00 UTC on the previous date, regardless of the DB session timezone.
    sqlx::query("UPDATE request_attempts SET created_at=date_trunc('day',now() AT TIME ZONE 'Asia/Shanghai') AT TIME ZONE 'Asia/Shanghai' WHERE id=$1")
        .bind(historic_attempt).execute(&h.state.pool).await.unwrap();
    admission(&h, user, channel, None, Some("channel_limit")).await;
    sqlx::query(
        "UPDATE request_attempts SET created_at=created_at-interval '1 second' WHERE id=$1",
    )
    .bind(historic_attempt)
    .execute(&h.state.pool)
    .await
    .unwrap();
    admission(&h, user, channel, None, None).await;

    sqlx::query("UPDATE channels SET config=$1,cooldown_until=now()+interval '1 hour' WHERE id=$2")
        .bind(json!({"limit_guard":false,"max_sessions":1}))
        .bind(channel)
        .execute(&h.state.pool)
        .await
        .unwrap();
    admission(&h, user, channel, None, Some("channel_unavailable")).await;
    sqlx::query("UPDATE channels SET cooldown_until=now()-interval '1 second' WHERE id=$1")
        .bind(channel)
        .execute(&h.state.pool)
        .await
        .unwrap();
    admission(&h, user, channel, Some("first-session"), None).await;
    admission(
        &h,
        user,
        channel,
        Some("second-session"),
        Some("channel_sessions_exceeded"),
    )
    .await;
    admission(&h, user, channel, Some("first-session"), None).await;
    sqlx::query(
        "UPDATE sticky_routes SET expires_at=now()-interval '1 second' WHERE channel_id=$1",
    )
    .bind(channel)
    .execute(&h.state.pool)
    .await
    .unwrap();
    admission(&h, user, channel, Some("second-session"), None).await;
    sqlx::query("UPDATE channels SET enabled=false WHERE id=$1")
        .bind(channel)
        .execute(&h.state.pool)
        .await
        .unwrap();
    admission(
        &h,
        user,
        channel,
        Some("second-session"),
        Some("channel_unavailable"),
    )
    .await;
    let unsettled: i64 =
        sqlx::query_scalar("SELECT count(*) FROM request_attempts WHERE finished_at IS NULL")
            .fetch_one(&h.state.pool)
            .await
            .unwrap();
    assert_eq!(unsettled, 0);
    let cost: Value = sqlx::query_scalar(
        "SELECT jsonb_build_object('cost',sum(cost_micros)) FROM request_attempts",
    )
    .fetch_one(&h.state.pool)
    .await
    .unwrap();
    assert_eq!(cost["cost"], 100);
    h.finish().await;
}
