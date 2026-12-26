pub use super::error_rules::rewrite_error;
use crate::{
    api::audit,
    auth, billing, crypto,
    error::{AppError, Result},
    state::AppState,
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/wallet", get(wallet))
        .route("/api/wallet/adjust", post(adjust))
        .route("/api/wallet/topup-all", post(topup_all))
        .route("/api/wallet/redeem", post(redeem))
        .route("/api/wallet/preferences", post(wallet_preferences))
        .route("/api/codes", get(codes).post(create_codes))
        .route("/api/codes/{id}", axum::routing::delete(revoke_code))
        .route("/api/logs", get(logs))
        .route("/api/logs/{id}", get(log_detail))
        .route("/api/stats", get(stats))
        .route(
            "/api/announcements",
            get(announcements).post(save_announcement),
        )
        .route(
            "/api/announcements/{id}",
            post(edit_announcement).delete(delete_announcement),
        )
        .route("/api/settings", get(settings))
        .route("/api/settings/{key}", post(save_settings))
        .route("/api/preferences", get(preferences).post(save_preferences))
        .route("/api/rules", get(rules).post(create_rule))
        .route("/api/rules/{id}", post(edit_rule).delete(delete_rule))
        .route("/api/rules/test", post(test_rule))
        .route("/api/payments", post(create_payment))
        .route("/api/notifications", get(notifications))
        .route("/api/notifications/{id}/seen", post(notification_seen))
        .route("/api/limits/events", get(limit_events))
}

#[derive(Deserialize, Default)]
struct Page {
    page: Option<i64>,
    limit: Option<i64>,
    user_id: Option<Uuid>,
    query: Option<String>,
    model: Option<String>,
    status: Option<String>,
    days: Option<i32>,
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
    channel_id: Option<Uuid>,
    api_key_id: Option<Uuid>,
    filter: Option<String>,
    mode: Option<LogMode>,
    stream: Option<bool>,
}
impl Page {
    fn window(&self) -> (i64, i64) {
        let limit = self.limit.unwrap_or(30).clamp(1, 200);
        let offset = (self.page.unwrap_or(1).clamp(1, 1_000_000) - 1) * limit;
        (limit, offset)
    }
}

fn user_scope(p: &auth::Principal, requested: Option<Uuid>) -> Result<Uuid> {
    let id = requested.unwrap_or(p.user.id);
    if p.user.role != "admin" && id != p.user.id {
        return Err(AppError::forbidden());
    }
    Ok(id)
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum LogMode {
    Default,
    Mine,
}

pub(super) struct LogAccess {
    pub owner: Option<Uuid>,
    pub admin: bool,
}

pub(super) fn log_access(
    principal: &auth::Principal,
    requested: Option<Uuid>,
    mode: Option<LogMode>,
) -> Result<LogAccess> {
    let admin = principal.user.role == "admin" && !matches!(mode, Some(LogMode::Mine));
    if !admin && requested.is_some_and(|id| id != principal.user.id) {
        return Err(AppError::forbidden());
    }
    Ok(LogAccess {
        owner: if admin {
            requested
        } else {
            Some(principal.user.id)
        },
        admin,
    })
}

pub(super) const LOG_WHERE: &str = "($1::uuid IS NULL OR r.user_id=$1) AND r.created_at>=$2 AND r.created_at<$3
    AND ($4::text IS NULL OR r.model=$4) AND ($5::text IS NULL OR r.status=$5)
    AND ($6::text IS NULL OR r.id::text ILIKE '%'||$6||'%' OR r.model ILIKE '%'||$6||'%'
        OR ($9 AND EXISTS(SELECT 1 FROM users u WHERE u.id=r.user_id AND (u.name ILIKE '%'||$6||'%' OR u.email ILIKE '%'||$6||'%')))
        OR EXISTS(SELECT 1 FROM api_keys k WHERE k.id=r.api_key_id AND k.name ILIKE '%'||$6||'%')
        OR r.metadata->>'ip' ILIKE '%'||$6||'%' OR r.metadata->>'region' ILIKE '%'||$6||'%'
        OR r.metadata->>'client' ILIKE '%'||$6||'%' OR r.metadata->>'user_agent' ILIKE '%'||$6||'%'
        OR r.metadata->>'reasoning_effort' ILIKE '%'||$6||'%'
        OR (r.api_key_id IS NULL AND '会话调试' ILIKE '%'||$6||'%')
        OR ($9 AND EXISTS(SELECT 1 FROM request_attempts a JOIN channels c ON c.id=a.channel_id WHERE a.request_id=r.id AND c.name ILIKE '%'||$6||'%')))
    AND ($7::uuid IS NULL OR r.api_key_id=$7) AND ($8::uuid IS NULL OR EXISTS(SELECT 1 FROM request_attempts a WHERE a.request_id=r.id AND a.channel_id=$8))
    AND ($10::boolean IS NULL OR r.metadata->'stream'=to_jsonb($10::boolean))";

const REASONING_EFFORT_FALLBACK_SQL: &str = "CASE
    WHEN r.metadata ? 'reasoning_effort' THEN '{}'::jsonb
    WHEN coalesce(
        nullif(r.metadata->'request_body'->'reasoning'->>'effort', ''),
        nullif(r.metadata->'request_body'->>'reasoning_effort', ''),
        nullif(r.metadata->'request_body'->'output_config'->>'effort', ''),
        nullif(r.metadata->'request_body'->'generationConfig'->'thinkingConfig'->>'thinkingLevel', ''),
        nullif(r.metadata->'request_body'->'generationConfig'->'thinkingConfig'->>'thinking_level', ''),
        CASE
            WHEN r.metadata->'request_body'->'thinking'->>'type' = 'enabled'
                 AND nullif(r.metadata->'request_body'->'thinking'->>'budget_tokens', '') IS NOT NULL
              THEN 'budget:' || (r.metadata->'request_body'->'thinking'->>'budget_tokens')
            ELSE nullif(r.metadata->'request_body'->'thinking'->>'type', '')
        END
    ) IS NOT NULL THEN jsonb_build_object(
        'reasoning_effort',
        lower(coalesce(
            nullif(r.metadata->'request_body'->'reasoning'->>'effort', ''),
            nullif(r.metadata->'request_body'->>'reasoning_effort', ''),
            nullif(r.metadata->'request_body'->'output_config'->>'effort', ''),
            nullif(r.metadata->'request_body'->'generationConfig'->'thinkingConfig'->>'thinkingLevel', ''),
            nullif(r.metadata->'request_body'->'generationConfig'->'thinkingConfig'->>'thinking_level', ''),
            CASE
                WHEN r.metadata->'request_body'->'thinking'->>'type' = 'enabled'
                     AND nullif(r.metadata->'request_body'->'thinking'->>'budget_tokens', '') IS NOT NULL
                  THEN 'budget:' || (r.metadata->'request_body'->'thinking'->>'budget_tokens')
                ELSE nullif(r.metadata->'request_body'->'thinking'->>'type', '')
            END
        ))
    )
    ELSE '{}'::jsonb
END";

async fn wallet(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(page): Query<Page>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, false).await?;
    let user_id = user_scope(&p, page.user_id)?;
    let (limit, offset) = page.window();
    let balance:Value=sqlx::query_scalar("SELECT jsonb_build_object('balance_micros',balance_micros,'reserved_micros',reserved_micros,'budget_micros',budget_micros,'notify_below_micros',notify_below_micros) FROM users WHERE id=$1").bind(user_id).fetch_one(&state.pool).await?;
    let items: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(l) FROM ledger l WHERE user_id=$1 ORDER BY id DESC LIMIT $2 OFFSET $3",
    )
    .bind(user_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(&state.pool)
    .await?;
    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM ledger WHERE user_id=$1")
        .bind(user_id)
        .fetch_one(&state.pool)
        .await?;
    let orders:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(o) FROM payment_orders o WHERE user_id=$1 ORDER BY created_at DESC LIMIT 100").bind(user_id).fetch_all(&state.pool).await?;
    Ok(Json(
        json!({"wallet":balance,"items":items,"total":total,"orders":orders,"payment_methods":[]}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Adjustment {
    user_id: Uuid,
    operation_id: Uuid,
    amount_micros: i64,
    note: String,
}
async fn adjust(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<Adjustment>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    let balance = billing::adjust(
        &state.pool,
        input.user_id,
        p.user.id,
        input.operation_id,
        input.amount_micros,
        &input.note,
    )
    .await?;
    Ok(Json(json!({"balance_micros":balance})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BulkTopup {
    operation_id: Uuid,
    amount_micros: i64,
    note: String,
    expected_count: i64,
}

async fn topup_all(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<BulkTopup>,
) -> Result<Json<Value>> {
    let principal = auth::session(&state, &headers, true).await?;
    principal.require_admin()?;
    let count = billing::topup_all(
        &state.pool,
        principal.user.id,
        input.operation_id,
        input.amount_micros,
        &input.note,
        input.expected_count,
    )
    .await?;
    Ok(Json(
        json!({"operation_id": input.operation_id, "recipient_count": count}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Redeem {
    code: String,
}
async fn redeem(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<Redeem>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    if input.code.len() > 128 {
        return Err(AppError::bad_request("兑换码无效"));
    }
    let balance = billing::redeem(
        &state.pool,
        p.user.id,
        &crypto::digest(&input.code.trim().to_ascii_uppercase()),
    )
    .await?;
    Ok(Json(json!({"balance_micros":balance})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WalletPreferences {
    budget_micros: i64,
    notify_below_micros: i64,
}
async fn wallet_preferences(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<WalletPreferences>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    if input.budget_micros < 0 || input.notify_below_micros < 0 {
        return Err(AppError::bad_request("提醒金额不得为负数"));
    }
    sqlx::query(
        "UPDATE users SET budget_micros=$1,notify_below_micros=$2,updated_at=now() WHERE id=$3",
    )
    .bind(input.budget_micros)
    .bind(input.notify_below_micros)
    .bind(p.user.id)
    .execute(&state.pool)
    .await?;
    Ok(Json(json!({"ok":true})))
}

async fn codes(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(page): Query<Page>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, false)
        .await?
        .require_admin()?;
    let (limit, offset) = page.window();
    let rows:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(c)-'code_hash'-'code_cipher' || jsonb_build_object('cipher',code_cipher) FROM redemption_codes c ORDER BY created_at DESC LIMIT $1 OFFSET $2").bind(limit).bind(offset).fetch_all(&state.pool).await?;
    let mut items = Vec::new();
    for mut row in rows {
        let id = row["id"].as_str().ok_or_else(AppError::internal)?;
        let plain = state.crypto.open(
            row["cipher"].as_str().ok_or_else(AppError::internal)?,
            &format!("redeem/{id}"),
        )?;
        if let Some(map) = row.as_object_mut() {
            map.remove("cipher");
            map.insert("code".into(), plain.into());
        }
        items.push(row);
    }
    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM redemption_codes")
        .fetch_one(&state.pool)
        .await?;
    Ok(Json(json!({"items":items,"total":total})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewCodes {
    amount_micros: i64,
    count: u32,
    expires_days: u32,
}
async fn create_codes(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<NewCodes>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    if input.amount_micros <= 0
        || input.amount_micros > 1_000_000_000_000
        || !(1..=20).contains(&input.count)
        || !(1..=3650).contains(&input.expires_days)
    {
        return Err(AppError::bad_request("面额/数量/有效期超出允许范围"));
    }
    let mut tx = state.pool.begin().await?;
    let mut items = Vec::new();
    let expires = Utc::now() + Duration::days(i64::from(input.expires_days));
    for _ in 0..input.count {
        let id = Uuid::new_v4();
        let code = crypto::token("RL-").to_ascii_uppercase();
        let cipher = state.crypto.seal(&code, &format!("redeem/{id}"))?;
        sqlx::query("INSERT INTO redemption_codes(id,code_hash,code_cipher,amount_micros,expires_at) VALUES($1,$2,$3,$4,$5)").bind(id).bind(crypto::digest(&code)).bind(cipher).bind(input.amount_micros).bind(expires).execute(&mut *tx).await?;
        items.push(
            json!({"id":id,"code":code,"amount_micros":input.amount_micros,"expires_at":expires}),
        );
    }
    tx.commit().await?;
    audit(
        &state.pool,
        p.user.id,
        "codes.create",
        "batch",
        json!({"count":input.count,"amount_micros":input.amount_micros}),
    )
    .await?;
    Ok(Json(json!({"items":items})))
}

async fn logs(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(page): Query<Page>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, false).await?;
    let access = log_access(&p, page.user_id, page.mode)?;
    if !access.admin && page.channel_id.is_some() {
        return Err(AppError::forbidden());
    }
    let (limit, offset) = page.window();
    let since = page.from.unwrap_or_else(|| {
        Utc::now() - Duration::days(i64::from(page.days.unwrap_or(30).clamp(1, 3650)))
    });
    let until = page.to.unwrap_or_else(Utc::now);
    if since > until || page.query.as_ref().is_some_and(|q| q.len() > 200) {
        return Err(AppError::bad_request("日志日期范围或搜索条件无效"));
    }
    let extra = log_filter_sql(page.filter.as_deref())?;
    let filters = format!("({LOG_WHERE}) AND ({extra})");
    let query = format!(
        "WITH page AS (
            SELECT r.id
            FROM requests r
            WHERE {filters}
            ORDER BY r.created_at DESC, r.id DESC
            LIMIT $11 OFFSET $12
         ),
         att AS (
            SELECT a.request_id, count(*) AS cnt,
                   CASE WHEN $9 THEN jsonb_agg(to_jsonb(a) ORDER BY a.attempt) END AS items
            FROM request_attempts a
            WHERE a.request_id IN (SELECT id FROM page)
            GROUP BY a.request_id
         )
         SELECT jsonb_set(
                  to_jsonb(r) - 'request_hash' - 'idempotency_key',
                  '{{metadata}}',
                  (coalesce(r.metadata, '{{}}'::jsonb) - 'request_body' - 'response_body') || ({REASONING_EFFORT_FALLBACK_SQL})
                ) || jsonb_build_object(
                  'reviewed_at', sr.reviewed_at,
                  'attempts', CASE WHEN $9 THEN coalesce(att.items, '[]'::jsonb) END,
                  'attempt_count', coalesce(att.cnt, 0)
                )
         FROM page p
         JOIN requests r ON r.id = p.id
         LEFT JOIN settlement_reviews sr ON sr.request_id = r.id
         LEFT JOIN att ON att.request_id = r.id
         ORDER BY r.created_at DESC, r.id DESC"
    );
    let items: Vec<Value> = sqlx::query_scalar(&query)
        .bind(access.owner)
        .bind(since)
        .bind(until)
        .bind(&page.model)
        .bind(&page.status)
        .bind(&page.query)
        .bind(page.api_key_id)
        .bind(page.channel_id)
        .bind(access.admin)
        .bind(page.stream)
        .bind(limit)
        .bind(offset)
        .fetch_all(&state.pool)
        .await?;
    let total: i64 =
        sqlx::query_scalar(&format!("SELECT count(*) FROM requests r WHERE {filters}"))
            .bind(access.owner)
            .bind(since)
            .bind(until)
            .bind(page.model)
            .bind(page.status)
            .bind(page.query)
            .bind(page.api_key_id)
            .bind(page.channel_id)
            .bind(access.admin)
            .bind(page.stream)
            .fetch_one(&state.pool)
            .await?;
    let mut items = items
        .into_iter()
        .map(|v| visible_request(v, access.admin))
        .collect::<Vec<_>>();
    let geo_enabled = sqlx::query_scalar::<_, Option<bool>>(
        "SELECT (value->>'geo')::boolean FROM settings WHERE key='site'",
    )
    .fetch_optional(&state.pool)
    .await?
    .flatten()
    .unwrap_or(true);
    if geo_enabled {
        crate::geo::enrich_log_items(&state, &mut items).await;
    }
    Ok(Json(json!({"items":items,"total":total})))
}
pub fn log_filter_sql(filter: Option<&str>) -> Result<&'static str> {
    match filter.unwrap_or("all") {
        "all" => Ok("true"),
        "ok" => Ok("r.status='succeeded'"),
        "review_pending" => Ok(
            "r.status='uncertain' AND NOT EXISTS(SELECT 1 FROM settlement_reviews sr WHERE sr.request_id=r.id)",
        ),
        "review_confirmed" => Ok(
            "r.status='uncertain' AND EXISTS(SELECT 1 FROM settlement_reviews sr WHERE sr.request_id=r.id)",
        ),
        "fail" => Ok(
            "r.status IN ('failed','cancelled') OR (r.status='uncertain' AND r.error_code IS NOT NULL)",
        ),
        "retried" => Ok(
            "r.status='succeeded' AND (SELECT count(*) FROM request_attempts x WHERE x.request_id=r.id)>1",
        ),
        "slow" => Ok(
            "coalesce((r.usage->'tokens'->>'output_tokens')::numeric,(r.usage->>'output_tokens')::numeric,0)>0 AND coalesce((r.usage->'tokens'->>'output_tokens')::numeric,(r.usage->>'output_tokens')::numeric,0)*1000/nullif(r.elapsed_ms-coalesce(r.ttfb_ms,0),0) BETWEEN 0.000001 AND 19.999999",
        ),
        "cache" => Ok(
            "coalesce((r.usage->'tokens'->>'cache_read_tokens')::bigint,(r.usage->>'cache_read_tokens')::bigint,0)>0",
        ),
        "guard" => Ok(
            "r.error_code IN ('content_blocked','content_rule_blocked') OR r.metadata ? 'guard_hits'",
        ),
        _ => Err(AppError::bad_request("未知日志筛选条件")),
    }
}
fn visible_request(mut value: Value, admin: bool) -> Value {
    if !admin && let Some(map) = value.as_object_mut() {
        for field in ["cost_micros", "attempts"] {
            map.remove(field);
        }
        if let Some(metadata) = map.get_mut("metadata").and_then(Value::as_object_mut) {
            metadata.retain(|key, _| {
                matches!(
                    key.as_str(),
                    "ip" | "region"
                        | "client"
                        | "user_agent"
                        | "stream"
                        | "reasoning_effort"
                        | "requested_model"
                        | "guard_hits"
                )
            });
            if let Some(hits) = metadata.get_mut("guard_hits").and_then(Value::as_array_mut) {
                for hit in hits {
                    if let Some(fields) = hit.as_object_mut() {
                        fields.retain(|key, _| key == "name" || key == "action");
                    }
                }
            }
        }
        if let Some(snapshot) = map.get_mut("price_snapshot").and_then(Value::as_object_mut) {
            snapshot.retain(|key, _| {
                matches!(
                    key.as_str(),
                    "prices" | "rate_ppm" | "group_id" | "billing_mode" | "image"
                )
            });
        }
    }
    value
}

async fn log_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Query(page): Query<Page>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, false).await?;
    let access = log_access(&p, page.user_id, page.mode)?;
    let detail_sql = format!(
        "SELECT jsonb_set(
                  to_jsonb(r)-'request_hash'-'idempotency_key',
                  '{{metadata}}',
                  coalesce(r.metadata,'{{}}'::jsonb) || ({REASONING_EFFORT_FALLBACK_SQL})
                )
                || jsonb_build_object('reviewed_at',sr.reviewed_at,'attempt_count',(SELECT count(*) FROM request_attempts a WHERE a.request_id=r.id))
                || CASE WHEN $3 THEN jsonb_build_object('review',to_jsonb(sr)) ELSE '{{}}'::jsonb END
         FROM requests r
         LEFT JOIN settlement_reviews sr ON sr.request_id=r.id
         WHERE r.id=$1 AND ($2::uuid IS NULL OR r.user_id=$2)"
    );
    let row: Value = sqlx::query_scalar(&detail_sql)
        .bind(id)
        .bind(access.owner)
        .bind(access.admin)
        .fetch_one(&state.pool)
        .await?;
    let attempts = if access.admin {
        sqlx::query_scalar::<_, Value>(
            "SELECT to_jsonb(a) FROM request_attempts a WHERE request_id=$1 ORDER BY attempt",
        )
        .bind(id)
        .fetch_all(&state.pool)
        .await?
    } else {
        Vec::new()
    };
    let mut visible = vec![visible_request(row, access.admin)];
    let geo_enabled = sqlx::query_scalar::<_, Option<bool>>(
        "SELECT (value->>'geo')::boolean FROM settings WHERE key='site'",
    )
    .fetch_optional(&state.pool)
    .await?
    .flatten()
    .unwrap_or(true);
    if geo_enabled {
        crate::geo::enrich_log_items(&state, &mut visible).await;
    }
    let item = visible.pop().ok_or_else(AppError::internal)?;
    Ok(Json(json!({"item":item,"attempts":attempts})))
}
async fn stats(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(page): Query<Page>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, false).await?;
    let access = log_access(&p, page.user_id, page.mode)?;
    if !access.admin && page.channel_id.is_some() {
        return Err(AppError::forbidden());
    }
    let since = page.from.unwrap_or_else(|| {
        Utc::now() - Duration::days(i64::from(page.days.unwrap_or(30).clamp(1, 3650)))
    });
    let until = page.to.unwrap_or_else(Utc::now);
    if since > until {
        return Err(AppError::bad_request("统计日期范围无效"));
    }
    let timezone: Option<String> =
        sqlx::query_scalar("SELECT value->>'timezone' FROM settings WHERE key='site'")
            .fetch_optional(&state.pool)
            .await?
            .flatten();
    let timezone = timezone.unwrap_or_else(|| "Asia/Shanghai".into());
    let mut result: Value = sqlx::query_scalar(include_str!("stats.sql"))
        .bind(access.owner)
        .bind(since)
        .bind(until)
        .bind(&page.model)
        .bind(&page.status)
        .bind(page.api_key_id)
        .bind(page.channel_id)
        .bind(&timezone)
        .fetch_one(&state.pool)
        .await?;
    if !access.admin
        && let Some(map) = result.as_object_mut()
    {
        map.remove("users");
        map.remove("channels");
        map.remove("health");
        map.remove("health_hourly");
        if let Some(items) = map
            .get_mut("model_health_hourly")
            .and_then(Value::as_array_mut)
        {
            let visible: std::collections::HashSet<String> = sqlx::query_scalar(
                "SELECT name FROM models WHERE enabled AND coalesce((config->>'listed')::boolean,true)",
            )
            .fetch_all(&state.pool)
            .await?
            .into_iter()
            .collect();
            items.retain(|row| {
                row.get("model")
                    .and_then(Value::as_str)
                    .is_some_and(|name| visible.contains(name))
            });
        }
        if let Some(summary) = map.get_mut("summary").and_then(Value::as_object_mut) {
            summary.remove("cost_micros");
        }
        for field in ["daily", "models"] {
            if let Some(items) = map.get_mut(field).and_then(Value::as_array_mut) {
                for item in items {
                    if let Some(row) = item.as_object_mut() {
                        row.remove("cost_micros");
                    }
                }
            }
        }
    }

    Ok(Json(result))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Announcement {
    title: String,
    body: String,
    #[serde(default = "info")]
    level: String,
    #[serde(default = "all")]
    audience: String,
    #[serde(default)]
    pinned: bool,
    #[serde(default = "yes")]
    enabled: bool,
}
fn info() -> String {
    "info".into()
}
fn all() -> String {
    "all".into()
}
fn yes() -> bool {
    true
}
fn check_announcement(a: &Announcement) -> Result<()> {
    if a.title.trim().is_empty()
        || a.title.len() > 200
        || a.body.trim().is_empty()
        || a.body.len() > 20_000
        || !matches!(a.level.as_str(), "info" | "warning")
        || !matches!(a.audience.as_str(), "all" | "admin")
    {
        return Err(AppError::bad_request("公告字段无效"));
    }
    Ok(())
}
async fn announcements(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, false).await?;
    let items:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(a) FROM announcements a WHERE $1 OR (enabled AND audience='all') ORDER BY pinned DESC,created_at DESC LIMIT 200").bind(p.user.role=="admin").fetch_all(&state.pool).await?;
    Ok(Json(json!({"items":items,"total":items.len()})))
}
async fn save_announcement(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(a): Json<Announcement>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    check_announcement(&a)?;
    let mut tx = state.pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(924717)")
        .execute(&mut *tx)
        .await?;
    if a.pinned {
        sqlx::query("UPDATE announcements SET pinned=false WHERE pinned")
            .execute(&mut *tx)
            .await?;
    }
    let row:Value=sqlx::query_scalar("INSERT INTO announcements(id,title,body,level,audience,pinned,enabled,author_id) VALUES($1,$2,$3,$4,$5,$6,$7,$8) RETURNING to_jsonb(announcements)").bind(Uuid::new_v4()).bind(a.title.trim()).bind(a.body).bind(a.level).bind(a.audience).bind(a.pinned).bind(a.enabled).bind(p.user.id).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(json!({"item":row})))
}
async fn edit_announcement(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(a): Json<Announcement>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, true)
        .await?
        .require_admin()?;
    check_announcement(&a)?;
    let mut tx = state.pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(924717)")
        .execute(&mut *tx)
        .await?;
    if a.pinned {
        sqlx::query("UPDATE announcements SET pinned=false WHERE pinned")
            .execute(&mut *tx)
            .await?;
    }
    let row:Value=sqlx::query_scalar("UPDATE announcements SET title=$1,body=$2,level=$3,audience=$4,pinned=$5,enabled=$6,updated_at=now() WHERE id=$7 RETURNING to_jsonb(announcements)").bind(a.title.trim()).bind(a.body).bind(a.level).bind(a.audience).bind(a.pinned).bind(a.enabled).bind(id).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(json!({"item":row})))
}
async fn delete_announcement(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, true)
        .await?
        .require_admin()?;
    sqlx::query("DELETE FROM announcements WHERE id=$1")
        .bind(id)
        .execute(&state.pool)
        .await?;
    Ok(Json(json!({"ok":true})))
}

async fn settings(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, false).await?;
    let rows: Vec<(String, Value)> = sqlx::query_as("SELECT key,value FROM settings ORDER BY key")
        .fetch_all(&state.pool)
        .await?;
    let mut result = serde_json::Map::new();
    for (key, mut value) in rows {
        if p.user.role != "admin" {
            if key != "site" && key != "appearance" && key != "statistics" {
                continue;
            }
            if key == "site" {
                let mut public = serde_json::Map::new();
                for field in [
                    "name",
                    "public_base_url",
                    "timezone",
                    "default_rpm",
                    "default_allowed_ips",
                    "user_appearance",
                ] {
                    if let Some(v) = value.get(field) {
                        public.insert(field.into(), v.clone());
                    }
                }
                value = Value::Object(public);
            }
        }
        result.insert(key, value);
    }
    Ok(Json(Value::Object(result)))
}
async fn save_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(key): Path<String>,
    Json(value): Json<Value>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    validate_settings(&key, &value)?;
    if key == "routing"
        && let Some(models) = value.get("degrade").and_then(Value::as_object)
    {
        for name in models
            .values()
            .filter_map(Value::as_str)
            .filter(|name| !name.is_empty())
        {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM models WHERE name=$1 AND enabled)")
                    .bind(name)
                    .fetch_one(&state.pool)
                    .await?;
            if !exists {
                return Err(AppError::bad_request("降级模型必须存在且启用"));
            }
        }
    }
    sqlx::query("INSERT INTO settings(key,value) VALUES($1,$2) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=now()").bind(&key).bind(&value).execute(&state.pool).await?;
    audit(&state.pool, p.user.id, "settings.update", &key, json!({})).await?;
    Ok(Json(json!({"item":value})))
}
fn validate_statistics(value: &Value) -> Result<()> {
    let categories = value["trend_categories"]
        .as_array()
        .filter(|items| items.len() <= 20)
        .ok_or_else(|| AppError::bad_request("趋势分类须为数组，最多 20 个"))?;
    let color_ok = |v: &Value| {
        v.as_str().is_some_and(|s| {
            s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|c| c.is_ascii_hexdigit())
        })
    };
    let label_ok = |v: &Value| {
        v.as_str().is_some_and(|s| {
            !s.trim().is_empty() && s.chars().count() <= 40 && !s.chars().any(char::is_control)
        })
    };
    if !label_ok(&value["other_label"]) || !color_ok(&value["other_color"]) {
        return Err(AppError::bad_request(
            "未匹配分类需要 1–40 字名称与 #RRGGBB 颜色",
        ));
    }
    let mut ids = std::collections::HashSet::new();
    let mut labels = std::collections::HashSet::from([value["other_label"].as_str().unwrap_or("")]);
    for category in categories {
        if category.as_object().is_none_or(|o| {
            o.keys()
                .any(|k| !["id", "name", "patterns", "color"].contains(&k.as_str()))
        }) {
            return Err(AppError::bad_request("趋势分类含未知字段"));
        }
        let id = category["id"].as_str().unwrap_or("");
        if id.is_empty()
            || id.len() > 64
            || id == "other"
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
            || !ids.insert(id)
        {
            return Err(AppError::bad_request(
                "趋势分类 ID 须唯一，使用字母、数字、下划线或短横线；other 为保留 ID",
            ));
        }
        if !label_ok(&category["name"])
            || !labels.insert(category["name"].as_str().unwrap_or(""))
            || !color_ok(&category["color"])
        {
            return Err(AppError::bad_request(
                "分类名称须唯一且为 1–40 字；颜色使用 #RRGGBB",
            ));
        }
        let patterns = category["patterns"]
            .as_array()
            .filter(|a| !a.is_empty() && a.len() <= 50)
            .ok_or_else(|| AppError::bad_request("每个分类需要 1–50 条模型匹配规则"))?;
        if patterns.iter().any(|v| {
            v.as_str().is_none_or(|s| {
                s.trim().is_empty() || s.len() > 200 || s.chars().any(char::is_control)
            })
        }) {
            return Err(AppError::bad_request(
                "模型匹配规则须为 1–200 字节文本，支持 * 和 ? 通配符",
            ));
        }
    }
    Ok(())
}

pub fn validate_settings(key: &str, value: &Value) -> Result<()> {
    let allowed: &[&str] = match key {
        "site" => &[
            "name",
            "registration",
            "email_domains",
            "timezone",
            "public_base_url",
            "log_bodies",
            "log_ip",
            "log_client",
            "geo",
            "retention_days",
            "payments",
            "mail",
            "webhook",
            "user_appearance",
            "default_balance_micros",
            "default_notify_below_micros",
            "default_window_limit_micros",
            "channel_balance_alert_micros",
            "default_concurrency",
            "default_rpm",
            "default_allowed_ips",
            "default_model_capabilities",
            "alert_down",
            "alert_balance",
            "model_refresh_prune",
            "model_refresh_disable_empty",
        ],
        "routing" => &[
            "sticky",
            "sticky_minutes",
            "no_session",
            "cache_swap",
            "pick",
            "failure_threshold",
            "ttfb_seconds",
            "total_seconds",
            "idle_seconds",
            "cooldown_seconds",
            "fallback",
            "degrade",
            "max_attempts",
            "auto_disable",
            "stream_guard",
            "failover",
            "missing_usage",
        ],
        "guard" => &[
            "enabled",
            "action",
            "level",
            "notify",
            "ban_after",
            "message",
            "whitelist",
        ],
        "limits" => &[
            "enabled",
            "reserve_percent",
            "on_hit",
            "cooldown_seconds",
            "window",
            "rpm",
            "concurrency",
            "daily",
        ],
        "errors" => &["enabled", "hide_url", "keep_raw", "suffix"],
        "statistics" => &["trend_categories", "other_label", "other_color"],
        "appearance" => &["global", "pages", "mask", "blur", "card", "side", "custom"],
        _ => return Err(AppError::bad_request("未知设置分组")),
    };
    let object = value
        .as_object()
        .ok_or_else(|| AppError::bad_request("设置必须是对象"))?;
    if value.to_string().len() > 64 * 1024 || object.keys().any(|k| !allowed.contains(&k.as_str()))
    {
        return Err(AppError::bad_request("设置含未知字段或超出长度限制"));
    }
    if key == "statistics" {
        validate_statistics(value)?;
    }
    if let Some(domains) = object.get("email_domains") {
        let values = domains
            .as_array()
            .ok_or_else(|| AppError::bad_request("邮箱域名必须为数组"))?;
        if values.len() > 100
            || values.iter().any(|v| {
                v.as_str()
                    .is_none_or(|s| s.is_empty() || s.len() > 253 || s.contains('@'))
            })
        {
            return Err(AppError::bad_request("邮箱域名无效"));
        }
    }
    for (field, v) in object {
        if matches!(
            field.as_str(),
            "enabled"
                | "registration"
                | "log_bodies"
                | "log_ip"
                | "log_client"
                | "geo"
                | "user_appearance"
                | "sticky"
                | "fallback"
                | "notify"
                | "window"
                | "rpm"
                | "concurrency"
                | "daily"
                | "hide_url"
                | "keep_raw"
                | "side"
                | "alert_down"
                | "alert_balance"
                | "model_refresh_prune"
                | "model_refresh_disable_empty"
                | "auto_disable"
                | "stream_guard"
        ) && !v.is_boolean()
        {
            return Err(AppError::bad_request(format!("{field} 必须是布尔值")));
        }
        if (field.ends_with("_seconds") || field.ends_with("_minutes") || field == "retention_days")
            && !v.as_i64().is_some_and(|n| {
                ((if field == "cooldown_seconds" { 0 } else { 1 })..=31_536_000).contains(&n)
            })
        {
            return Err(AppError::bad_request(format!("{field} 超出允许范围")));
        }
    }
    if let Some(v) = value.get("suffix")
        && !v.is_boolean()
        && !v.as_str().is_some_and(|s| s.len() <= 256)
    {
        return Err(AppError::bad_request(
            "请求 ID 后缀需要 256 字节以内模板或布尔值",
        ));
    }
    for (field, minimum, maximum) in [
        ("default_balance_micros", 0, 1_000_000_000_i64),
        ("default_notify_below_micros", 0, 1_000_000_000_000),
        ("default_window_limit_micros", 0, 1_000_000_000_000),
        ("channel_balance_alert_micros", 0, 1_000_000_000_000),
        ("default_concurrency", 1, 1000),
        ("default_rpm", 1, 100_000),
        ("max_attempts", 1, 10),
        ("failure_threshold", 1, 10),
        ("ban_after", 0, 1000),
        ("retention_days", 1, 3650),
    ] {
        if let Some(v) = value.get(field)
            && !v.as_i64().is_some_and(|n| (minimum..=maximum).contains(&n))
        {
            return Err(AppError::bad_request(format!("{field} 超出允许范围")));
        }
    }
    if let Some(v) = value.get("default_allowed_ips") {
        let ips = v
            .as_array()
            .ok_or_else(|| AppError::bad_request("默认 IP 白名单必须为数组"))?;
        if ips.len() > 100
            || ips.iter().any(|v| {
                v.as_str().is_none_or(|s| {
                    s.parse::<ipnet::IpNet>().is_err() && s.parse::<std::net::IpAddr>().is_err()
                })
            })
        {
            return Err(AppError::bad_request("默认 IP 白名单无效"));
        }
    }
    if let Some(v) = value.get("default_model_capabilities") {
        let caps = v
            .as_array()
            .ok_or_else(|| AppError::bad_request("默认模型能力必须为数组"))?;
        let allowed = ["stream", "tools", "vision", "reasoning", "cache", "audio"];
        let mut seen = std::collections::HashSet::new();
        if caps.len() > allowed.len()
            || caps.iter().any(|c| {
                c.as_str()
                    .is_none_or(|s| !allowed.contains(&s) || !seen.insert(s))
            })
        {
            return Err(AppError::bad_request("默认模型能力包含不支持或重复的选项"));
        }
    }
    for (field, choices) in [
        ("pick", &["weighted", "weight", "cost", "latency"][..]),
        (
            "no_session",
            &["user-model", "prompt-prefix", "prefix", "none", "off"][..],
        ),
        ("cache_swap", &["key-first", "channel-first", "channel"][..]),
        ("action", &["block", "log"][..]),
        ("on_hit", &["pause", "last", "fallback"][..]),
        ("failover", &["undelivered", "safe"][..]),
        ("missing_usage", &["delivered", "reservation"][..]),
        (
            "level",
            &[
                "low", "medium", "high", "loose", "normal", "strict", "standard",
            ][..],
        ),
    ] {
        if let Some(v) = value.get(field)
            && v.as_str().is_none_or(|s| !choices.contains(&s))
        {
            return Err(AppError::bad_request(format!("{field} 选项无效")));
        }
    }
    if let Some(v) = value.get("degrade") {
        let models = v
            .as_object()
            .ok_or_else(|| AppError::bad_request("降级映射必须为对象"))?;
        if models.iter().any(|(k, v)| {
            !["chat", "responses", "messages"].contains(&k.as_str())
                || v.as_str().is_none_or(|s| s.len() > 200)
        }) {
            return Err(AppError::bad_request(
                "降级映射仅支持 chat/responses/messages 和模型名称",
            ));
        }
    }
    if let Some(v) = value.get("webhook")
        && !v.is_null()
        && v.as_str() != Some("")
    {
        let parsed = url::Url::parse(v.as_str().unwrap_or(""))
            .map_err(|_| AppError::bad_request("Webhook 地址无效"))?;
        if parsed.scheme() != "https"
            || parsed.host_str().is_none()
            || !parsed.username().is_empty()
            || parsed.password().is_some()
        {
            return Err(AppError::bad_request("Webhook 需要不含凭据的 HTTPS 地址"));
        }
    }
    if let Some(v) = value.get("reserve_percent")
        && !v.as_i64().is_some_and(|n| (1..=100).contains(&n))
    {
        return Err(AppError::bad_request("安全线必须为 1–100"));
    }
    if let Some(v) = value.get("timezone")
        && v.as_str() != Some("Asia/Shanghai")
        && v.as_str() != Some("UTC")
    {
        return Err(AppError::bad_request("时区支持 Asia/Shanghai 或 UTC"));
    }
    if value.get("mail").is_some_and(|v| v != &Value::Bool(false))
        || value.get("payments").is_some_and(|v| {
            v.as_object()
                .is_none_or(|o| o.values().any(|enabled| enabled != &Value::Bool(false)))
        })
    {
        return Err(AppError::new(
            StatusCode::CONFLICT,
            "provider_not_configured",
            "外部支付或邮件服务尚未配置",
        ));
    }
    if let Some(v) = value.get("public_base_url") {
        let parsed = url::Url::parse(v.as_str().unwrap_or(""))
            .map_err(|_| AppError::bad_request("站点地址无效"))?;
        if !matches!(parsed.scheme(), "http" | "https")
            || !parsed.username().is_empty()
            || parsed.password().is_some()
        {
            return Err(AppError::bad_request("站点地址无效"));
        }
    }
    Ok(())
}
async fn preferences(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, false).await?;
    Ok(Json(json!({"item":p.user.preferences})))
}
async fn save_preferences(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(value): Json<Value>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    if !value.is_object() || value.to_string().len() > 32768 {
        return Err(AppError::bad_request("偏好设置无效或过大"));
    }
    sqlx::query("UPDATE users SET preferences=$1,updated_at=now() WHERE id=$2")
        .bind(&value)
        .bind(p.user.id)
        .execute(&state.pool)
        .await?;
    Ok(Json(json!({"item":value})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    category: String,
    name: String,
    #[serde(default = "yes")]
    enabled: bool,
    config: Value,
}
pub fn validate_rule(category: &str, config: &Value) -> Result<()> {
    if !matches!(category, "guard" | "error")
        || !config.is_object()
        || config.to_string().len() > 16384
    {
        return Err(AppError::bad_request("规则配置无效"));
    }
    let mode = config["mode"]
        .as_str()
        .ok_or_else(|| AppError::bad_request("规则需要 mode"))?;
    if !matches!(mode, "keyword" | "regex" | "status") {
        return Err(AppError::bad_request("规则匹配方式无效"));
    }
    let pattern = config["pattern"]
        .as_str()
        .ok_or_else(|| AppError::bad_request("规则需要 pattern"))?;
    if pattern.is_empty() || pattern.len() > 4096 {
        return Err(AppError::bad_request("规则内容长度无效"));
    }
    if mode == "status"
        && pattern
            .split([',', '，', ' ', '\n'])
            .filter(|s| !s.is_empty())
            .any(|s| !s.parse::<u16>().is_ok_and(|n| (100..=599).contains(&n)))
    {
        return Err(AppError::bad_request("状态码规则需要100–599的三位状态码"));
    }
    for field in ["scope", "channels"] {
        if let Some(v) = config.get(field)
            && v.as_array().is_none_or(|items| {
                items.len() > 1000
                    || items
                        .iter()
                        .any(|id| id.as_str().is_none_or(|s| Uuid::parse_str(s).is_err()))
            })
        {
            return Err(AppError::bad_request("规则渠道范围必须为UUID数组"));
        }
    }
    if mode == "regex" {
        regex::RegexBuilder::new(pattern)
            .case_insensitive(true)
            .size_limit(1_000_000)
            .build()
            .map_err(|_| AppError::bad_request("正则表达式无效或过于复杂"))?;
    }
    if category == "guard"
        && !matches!(config["action"].as_str(), Some("inherit" | "block" | "log"))
    {
        return Err(AppError::bad_request("规则处置方式无效"));
    }
    if category == "error"
        && config["reply"]
            .as_str()
            .is_none_or(|s| s.is_empty() || s.len() > 2000)
    {
        return Err(AppError::bad_request("错误回复无效"));
    }
    Ok(())
}
pub fn normalize_guard_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\u{00AD}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{FEFF}' => {}
            '\u{3000}' => out.push(' '),
            '\u{FF01}'..='\u{FF5E}' => {
                if let Some(ascii) = char::from_u32(ch as u32 - 0xFEE0) {
                    out.push(ascii);
                }
            }
            _ => out.push(ch),
        }
    }
    out
}

pub fn rule_matches(config: &Value, text: &str, status: u16) -> bool {
    let pattern = config["pattern"].as_str().unwrap_or("");
    match config["mode"].as_str() {
        Some("keyword") => {
            let normalized = normalize_guard_text(text).to_lowercase();
            pattern
                .split([',', '，', '\n'])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .any(|word| normalized.contains(&normalize_guard_text(word).to_lowercase()))
        }
        Some("regex") => {
            let normalized = normalize_guard_text(text);
            regex::RegexBuilder::new(pattern)
                .case_insensitive(true)
                .size_limit(1_000_000)
                .build()
                .is_ok_and(|re| re.is_match(&normalized))
        }
        Some("status") => pattern
            .split([',', '，', ' '])
            .any(|v| v.trim().parse::<u16>().ok() == Some(status)),
        _ => false,
    }
}
async fn rules(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Value>> {
    auth::session(&state, &headers, false)
        .await?
        .require_admin()?;
    let items: Vec<Value> =
        sqlx::query_scalar("SELECT to_jsonb(r) FROM rules r ORDER BY created_at,id")
            .fetch_all(&state.pool)
            .await?;
    Ok(Json(json!({"items":items,"total":items.len()})))
}
async fn create_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(rule): Json<Rule>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, true)
        .await?
        .require_admin()?;
    validate_rule(&rule.category, &rule.config)?;
    if rule.name.trim().is_empty() || rule.name.len() > 200 {
        return Err(AppError::bad_request("规则名称无效"));
    }
    let row:Value=sqlx::query_scalar("INSERT INTO rules(id,category,name,enabled,config) VALUES($1,$2,$3,$4,$5) RETURNING to_jsonb(rules)").bind(Uuid::new_v4()).bind(rule.category).bind(rule.name).bind(rule.enabled).bind(rule.config).fetch_one(&state.pool).await?;
    Ok(Json(json!({"item":row})))
}
async fn edit_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(rule): Json<Rule>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, true)
        .await?
        .require_admin()?;
    validate_rule(&rule.category, &rule.config)?;
    if rule.name.trim().is_empty() || rule.name.len() > 200 {
        return Err(AppError::bad_request("规则名称无效"));
    }
    let row:Value=sqlx::query_scalar("UPDATE rules SET category=$1,name=$2,enabled=$3,config=$4 WHERE id=$5 RETURNING to_jsonb(rules)").bind(rule.category).bind(rule.name).bind(rule.enabled).bind(rule.config).bind(id).fetch_one(&state.pool).await?;
    Ok(Json(json!({"item":row})))
}
async fn delete_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, true)
        .await?
        .require_admin()?;
    sqlx::query("DELETE FROM rules WHERE id=$1")
        .bind(id)
        .execute(&state.pool)
        .await?;
    Ok(Json(json!({"ok":true})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleTest {
    category: String,
    config: Value,
    sample: String,
    #[serde(default)]
    status: u16,
}
async fn test_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<RuleTest>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, true)
        .await?
        .require_admin()?;
    validate_rule(&input.category, &input.config)?;
    if input.sample.len() > 65536 {
        return Err(AppError::bad_request("测试文本过长"));
    }
    Ok(Json(
        json!({"matched":rule_matches(&input.config,&input.sample,input.status)}),
    ))
}
async fn create_payment(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Value>> {
    auth::session(&state, &headers, true).await?;
    Err(AppError::new(
        StatusCode::CONFLICT,
        "provider_not_configured",
        "在线支付尚未配置，可使用兑换码或联系管理员充值",
    ))
}

async fn notifications(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(page): Query<Page>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, false).await?;
    let (limit, offset) = page.window();
    let items:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(n) FROM notification_events n WHERE user_id=$1 OR (user_id IS NULL AND $2) ORDER BY created_at DESC,id LIMIT $3 OFFSET $4")
        .bind(p.user.id).bind(p.user.role=="admin").bind(limit).bind(offset).fetch_all(&state.pool).await?;
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notification_events WHERE user_id=$1 OR (user_id IS NULL AND $2)",
    )
    .bind(p.user.id)
    .bind(p.user.role == "admin")
    .fetch_one(&state.pool)
    .await?;
    let unread:i64=sqlx::query_scalar("SELECT count(*) FROM notification_events WHERE seen_at IS NULL AND (user_id=$1 OR (user_id IS NULL AND $2))").bind(p.user.id).bind(p.user.role=="admin").fetch_one(&state.pool).await?;
    Ok(Json(json!({"items":items,"total":total,"unread":unread})))
}

pub async fn record_limit_event(
    state: &AppState,
    channel_id: Uuid,
    kind: &str,
    detail: &str,
) -> Result<()> {
    // A busy rejected channel should create an event, not one notification per caller.
    let mut tx = state.pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,955))")
        .bind(channel_id.to_string())
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO limit_events(channel_id,kind,detail) SELECT $1,$2,$3 WHERE NOT EXISTS(SELECT 1 FROM limit_events WHERE channel_id=$1 AND kind=$2 AND created_at>now()-interval '1 minute')")
        .bind(channel_id).bind(kind).bind(detail).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

async fn limit_events(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(page): Query<Page>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, false)
        .await?
        .require_admin()?;
    let (limit, offset) = page.window();
    let rows:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(e) FROM limit_events e WHERE ($1::uuid IS NULL OR channel_id=$1) ORDER BY created_at DESC,id DESC LIMIT $2 OFFSET $3").bind(page.channel_id).bind(limit).bind(offset).fetch_all(&state.pool).await?;
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM limit_events WHERE $1::uuid IS NULL OR channel_id=$1",
    )
    .bind(page.channel_id)
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(json!({"items":rows,"total":total})))
}

async fn notification_seen(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    let row:Value=sqlx::query_scalar("UPDATE notification_events SET seen_at=coalesce(seen_at,now()) WHERE id=$1 AND (user_id=$2 OR (user_id IS NULL AND $3)) RETURNING to_jsonb(notification_events)")
        .bind(id).bind(p.user.id).bind(p.user.role=="admin").fetch_one(&state.pool).await?;
    Ok(Json(json!({"item":row})))
}

async fn revoke_code(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    let changed=sqlx::query("UPDATE redemption_codes SET revoked_at=now() WHERE id=$1 AND used_by IS NULL AND revoked_at IS NULL").bind(id).execute(&state.pool).await?;
    if changed.rows_affected() == 0 {
        return Err(AppError::conflict("兑换码不存在、已使用或已作废"));
    }
    audit(
        &state.pool,
        p.user.id,
        "codes.revoke",
        &id.to_string(),
        json!({}),
    )
    .await?;
    Ok(Json(json!({"ok":true})))
}
