//! Session-authenticated resource APIs. Mutations validate DTOs and persist their
//! audit record in the same transaction; secrets never appear in read models.
use crate::{
    auth, crypto,
    error::{AppError, Result},
    models::{ApiKey, Channel, Model, Prices, RouteTarget, Routes, User},
    state::AppState,
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use chrono::{DateTime, NaiveTime, Utc};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Transaction};
use std::{
    collections::HashSet,
    net::IpAddr,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/users", get(users).post(create_user))
        .route(
            "/api/users/{id}",
            get(user).patch(update_user).delete(delete_user),
        )
        .route("/api/keys", get(keys).post(create_key))
        .route(
            "/api/keys/{id}",
            get(key).patch(update_key).delete(revoke_key),
        )
        .route("/api/keys/{id}/reset", post(reset_key))
        .route("/api/keys/{id}/secret", post(reveal_key_secret))
        .route("/api/channels", get(channels).post(create_channel))
        .route("/api/channels/discover", post(discover_draft))
        .route(
            "/api/channels/{id}",
            get(channel).patch(update_channel).delete(delete_channel),
        )
        .route("/api/channels/{id}/copy", post(copy_channel))
        .route(
            "/api/channels/{id}/keys",
            get(channel_keys).post(add_channel_keys),
        )
        .route(
            "/api/channels/{id}/keys/{key_id}",
            axum::routing::patch(update_channel_key).delete(delete_channel_key),
        )
        .route("/api/channels/{id}/models", post(discover_channel))
        .route("/api/channels/{id}/onboard", post(onboard_channel_models))
        .route("/api/channels/{id}/offboard", post(offboard_channel_models))
        .route("/api/channels/{id}/test", post(test_channel))
        .route("/api/channels/{id}/balance", post(channel_balance))
        .route("/api/groups", get(groups).post(create_group))
        .route(
            "/api/groups/{id}",
            get(group).patch(update_group).delete(delete_group),
        )
        .route("/api/models", get(models).post(create_model))
        .route("/api/models/{name}/merge-routes", post(merge_model_routes))
        .route(
            "/api/models/{name}",
            get(model).patch(update_model).delete(delete_model),
        )
        .route("/api/proxies", get(proxies).post(create_proxy))
        .route(
            "/api/proxies/{id}",
            get(proxy).patch(update_proxy).delete(delete_proxy),
        )
        .route("/api/proxies/{id}/test", post(test_proxy))
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Page {
    page: Option<i64>,
    limit: Option<i64>,
    query: Option<String>,
    user_id: Option<Uuid>,
    enabled: Option<bool>,
    protocol: Option<String>,
    category: Option<String>,
    status: Option<String>,
    group_id: Option<Uuid>,
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
    public_only: Option<bool>,
}
impl Page {
    fn window(&self) -> Result<(i64, i64)> {
        let limit = self.limit.unwrap_or(20);
        let page = self.page.unwrap_or(1);
        if ![10, 20, 50, 100].contains(&limit) || !(1..=1_000_000).contains(&page) {
            return Err(AppError::bad_request(
                "page 须为正整数，limit 须为 10/20/50/100",
            ));
        }
        if self.query.as_ref().is_some_and(|q| q.len() > 200)
            || self.from.zip(self.to).is_some_and(|(a, b)| a > b)
        {
            return Err(AppError::bad_request("搜索条件或日期范围无效"));
        }
        Ok((limit, (page - 1) * limit))
    }
    fn search(&self) -> String {
        let term = self.query.as_deref().unwrap_or("").trim();
        format!(
            "%{}%",
            term.replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        )
    }
}

fn valid_text(value: &str, max: usize, required: bool, field: &str) -> Result<()> {
    if value.len() > max || value.contains('\0') || (required && value.trim().is_empty()) {
        return Err(AppError::bad_request(format!("{field} 为空或超过允许长度")));
    }
    Ok(())
}
pub(crate) fn valid_model_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.len() > 200
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.:/".contains(&c))
    {
        return Err(AppError::bad_request(
            "模型名须为 1–200 字节的字母、数字或 -_.:/",
        ));
    }
    Ok(())
}
fn decode<T: DeserializeOwned>(value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|_| AppError::bad_request("字段名称、类型或必填字段无效"))
}
fn encode<T: Serialize>(value: &T) -> Result<Value> {
    serde_json::to_value(value).map_err(|_| AppError::internal())
}
/// PATCH is a shallow replacement of fields, except configuration objects where
/// individual keys can be updated without resetting unrelated settings.
fn patch<T: Serialize + DeserializeOwned>(current: &T, changes: Value) -> Result<T> {
    let mut value = encode(current)?;
    let dst = value.as_object_mut().ok_or_else(AppError::internal)?;
    let src = changes
        .as_object()
        .ok_or_else(|| AppError::bad_request("请求必须为 JSON 对象"))?;
    if src.is_empty() {
        return Err(AppError::bad_request("没有需要更新的字段"));
    }
    for (key, new) in src {
        if !dst.contains_key(key) {
            return Err(AppError::bad_request(format!("不支持字段 {key}")));
        }
        if key == "config"
            && let (Some(old), Some(changes)) = (
                dst.get_mut(key).and_then(Value::as_object_mut),
                new.as_object(),
            )
        {
            for (k, v) in changes {
                old.insert(k.clone(), v.clone());
            }
            continue;
        }
        dst.insert(key.clone(), new.clone());
    }
    decode(value)
}

async fn config_tx(state: &AppState) -> Result<Transaction<'_, Postgres>> {
    let mut tx = state.pool.begin().await?;
    // All resource writers use the same transaction lock so JSON route references,
    // default-group reassignment and last-admin checks cannot race one another.
    sqlx::query("SELECT pg_advisory_xact_lock(614298371)")
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}
async fn audit(
    tx: &mut PgConnection,
    actor: Uuid,
    action: &str,
    target: impl ToString,
    details: Value,
) -> Result<()> {
    sqlx::query("INSERT INTO audit_events(actor_id,action,target,details) VALUES($1,$2,$3,$4)")
        .bind(actor)
        .bind(action)
        .bind(target.to_string())
        .bind(details)
        .execute(tx)
        .await?;
    Ok(())
}
fn owner(p: &auth::Principal, requested: Option<Uuid>) -> Result<Option<Uuid>> {
    if p.user.role == "admin" {
        return Ok(requested);
    }
    if requested.is_some_and(|id| id != p.user.id) {
        return Err(AppError::forbidden());
    }
    Ok(Some(p.user.id))
}
fn can_read_key(p: &auth::Principal, key: &ApiKey) -> Result<()> {
    if p.user.role != "admin" && p.user.id != key.user_id {
        return Err(AppError::not_found());
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewUser {
    email: String,
    name: String,
    password: String,
    #[serde(default = "user_role")]
    role: String,
    #[serde(default = "yes")]
    enabled: bool,
    #[serde(default)]
    concurrency: Option<i32>,
}
fn user_role() -> String {
    "user".into()
}
fn yes() -> bool {
    true
}
fn sixty() -> i32 {
    60
}
fn one_million() -> i64 {
    1_000_000
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct UserWrite {
    email: String,
    name: String,
    role: String,
    enabled: bool,
    concurrency: i32,
    password: Option<String>,
}
impl UserWrite {
    fn validate(&mut self) -> Result<()> {
        self.email = auth::validate_email(&self.email)?;
        self.name = self.name.trim().into();
        valid_text(&self.name, 100, true, "用户名称")?;
        if !matches!(self.role.as_str(), "admin" | "user")
            || !(1..=1000).contains(&self.concurrency)
        {
            return Err(AppError::bad_request("角色或并发数无效"));
        }
        Ok(())
    }
}
async fn password_hash(state: &AppState, password: String) -> Result<String> {
    let permit = state
        .password_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| AppError::new(StatusCode::TOO_MANY_REQUESTS, "busy", "请稍后重试"))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        crypto::hash_password(&password)
    })
    .await
    .map_err(|_| AppError::internal())?
}

async fn users(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(page): Query<Page>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, false)
        .await?
        .require_admin()?;
    let (limit, offset) = page.window()?;
    let items=sqlx::query_as::<_,User>("SELECT * FROM users WHERE (name ILIKE $1 OR email ILIKE $1) AND ($2::boolean IS NULL OR enabled=$2) ORDER BY created_at DESC,id LIMIT $3 OFFSET $4")
        .bind(page.search()).bind(page.enabled).bind(limit).bind(offset).fetch_all(&state.pool).await?;
    let total:i64=sqlx::query_scalar("SELECT count(*) FROM users WHERE (name ILIKE $1 OR email ILIKE $1) AND ($2::boolean IS NULL OR enabled=$2)")
        .bind(page.search()).bind(page.enabled).fetch_one(&state.pool).await?;
    Ok(Json(json!({"items":items,"total":total})))
}
async fn user(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, false)
        .await?
        .require_admin()?;
    let item = sqlx::query_as::<_, User>("SELECT * FROM users WHERE id=$1")
        .bind(id)
        .fetch_one(&state.pool)
        .await?;
    Ok(Json(json!({"item":item})))
}
async fn create_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<NewUser>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    let settings: Value = sqlx::query_scalar("SELECT value FROM settings WHERE key='site'")
        .fetch_optional(&state.pool)
        .await?
        .unwrap_or_default();
    let concurrency = input
        .concurrency
        .unwrap_or_else(|| settings["default_concurrency"].as_i64().unwrap_or(6) as i32);
    let notify_below = settings["default_notify_below_micros"]
        .as_i64()
        .unwrap_or(5_000_000);
    let gift = settings["default_balance_micros"].as_i64().unwrap_or(0);
    let mut input = UserWrite {
        email: input.email,
        name: input.name,
        role: input.role,
        enabled: input.enabled,
        concurrency,
        password: Some(input.password),
    };
    input.validate()?;
    let hash = password_hash(
        &state,
        input.password.take().ok_or_else(AppError::internal)?,
    )
    .await?;
    let mut tx = config_tx(&state).await?;
    let item=sqlx::query_as::<_,User>("INSERT INTO users(id,email,name,password_hash,role,enabled,concurrency,notify_below_micros,balance_micros) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) RETURNING *")
        .bind(Uuid::new_v4()).bind(&input.email).bind(&input.name).bind(hash).bind(&input.role).bind(input.enabled).bind(input.concurrency).bind(notify_below).bind(gift).fetch_one(&mut *tx).await?;
    if gift > 0 {
        sqlx::query("INSERT INTO ledger(user_id,operation_id,kind,amount_micros,balance_after_micros,note,actor_id) VALUES($1,$2,'adjustment',$3,$3,'新用户初始余额',$4)")
            .bind(item.id).bind(Uuid::new_v4()).bind(gift).bind(p.user.id).execute(&mut *tx).await?;
    }
    audit(
        &mut tx,
        p.user.id,
        "user.create",
        item.id,
        json!({"role":item.role}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"item":item})))
}
async fn keep_admin(tx: &mut PgConnection, current: &User, desired: &UserWrite) -> Result<()> {
    if current.role == "admin" && current.enabled && (desired.role != "admin" || !desired.enabled) {
        let remaining: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM users WHERE role='admin' AND enabled AND id<>$1",
        )
        .bind(current.id)
        .fetch_one(tx)
        .await?;
        if remaining == 0 {
            return Err(AppError::conflict("不能停用或降级最后一个可用管理员"));
        }
    }
    Ok(())
}
async fn update_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(changes): Json<Value>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    // Password hashing precedes the database lock to avoid holding it during Argon2.
    let new_hash = match changes.get("password") {
        Some(Value::String(s)) => Some(password_hash(&state, s.clone()).await?),
        Some(Value::Null) | None => None,
        _ => return Err(AppError::bad_request("password 必须为字符串")),
    };
    let mut tx = config_tx(&state).await?;
    let current = sqlx::query_as::<_, User>("SELECT * FROM users WHERE id=$1 FOR UPDATE")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    let mut desired: UserWrite = patch(
        &UserWrite {
            email: current.email.clone(),
            name: current.name.clone(),
            role: current.role.clone(),
            enabled: current.enabled,
            concurrency: current.concurrency,
            password: None,
        },
        changes,
    )?;
    desired.validate()?;
    keep_admin(&mut tx, &current, &desired).await?;
    let invalidates_sessions = new_hash.is_some()
        || current.email != desired.email
        || current.role != desired.role
        || !desired.enabled;
    let item=sqlx::query_as::<_,User>("UPDATE users SET email=$2,name=$3,role=$4,enabled=$5,concurrency=$6,password_hash=COALESCE($7,password_hash),updated_at=now() WHERE id=$1 RETURNING *")
        .bind(id).bind(desired.email).bind(desired.name).bind(desired.role).bind(desired.enabled).bind(desired.concurrency).bind(new_hash).fetch_one(&mut *tx).await?;
    if invalidates_sessions {
        sqlx::query("DELETE FROM sessions WHERE user_id=$1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    audit(
        &mut tx,
        p.user.id,
        "user.update",
        id,
        json!({"role":item.role,"enabled":item.enabled}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"item":item})))
}
async fn delete_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    // Users own accounting history: deletion is an audited disable operation.
    update_user(
        State(state),
        headers,
        Path(id),
        Json(json!({"enabled":false})),
    )
    .await
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeyWrite {
    #[serde(default)]
    user_id: Option<Uuid>,
    name: String,
    #[serde(default)]
    custom_key: Option<String>,
    #[serde(default = "yes")]
    enabled: bool,
    #[serde(default)]
    expires_at: Option<DateTime<Utc>>,
    #[serde(default = "all_models")]
    model_patterns: Vec<String>,
    #[serde(default)]
    quota_micros: Option<i64>,
    #[serde(default = "sixty")]
    rpm: i32,
    #[serde(default)]
    concurrency: i32,
    #[serde(default)]
    allowed_ips: Vec<String>,
}
fn all_models() -> Vec<String> {
    vec!["*".into()]
}
fn validate_custom_key(raw: &str) -> Result<()> {
    if raw.is_empty() {
        return Err(AppError::bad_request("自定义密钥不能为空"));
    }
    if !raw.bytes().all(|b| (0x21..=0x7e).contains(&b)) {
        return Err(AppError::bad_request(
            "自定义密钥仅支持不含空格的可打印 ASCII 字符",
        ));
    }
    Ok(())
}
impl KeyWrite {
    fn validate(&mut self) -> Result<()> {
        self.name = self.name.trim().into();
        valid_text(&self.name, 100, true, "密钥名称")?;
        if let Some(raw) = self.custom_key.take() {
            let trimmed = raw.trim().to_string();
            if !trimmed.is_empty() {
                validate_custom_key(&trimmed)?;
                self.custom_key = Some(trimmed);
            }
        }
        if !(1..=100000).contains(&self.rpm)
            || !(0..=1000).contains(&self.concurrency)
            || self.quota_micros.is_some_and(|q| q < 0)
        {
            return Err(AppError::bad_request("Key 配额、RPM 或并发限制无效"));
        }
        if self.model_patterns.is_empty()
            || self.model_patterns.len() > 128
            || self.allowed_ips.len() > 128
        {
            return Err(AppError::bad_request(
                "模型范围不能为空且最多 128 项；IP 限制最多 128 项",
            ));
        }
        let mut seen = HashSet::new();
        for pattern in &self.model_patterns {
            if pattern != "*" {
                valid_model_name(pattern.strip_suffix('*').unwrap_or(pattern))?;
            }
            if !seen.insert(pattern) {
                return Err(AppError::bad_request("模型范围存在重复项"));
            }
        }
        for ip in &self.allowed_ips {
            if ip.parse::<ipnet::IpNet>().is_err() && ip.parse::<IpAddr>().is_err() {
                return Err(AppError::bad_request("IP 限制必须是 IP 地址或 CIDR 网段"));
            }
        }
        Ok(())
    }
    fn from_key(key: &ApiKey) -> Result<Self> {
        Ok(Self {
            user_id: Some(key.user_id),
            name: key.name.clone(),
            custom_key: None,
            enabled: key.enabled,
            expires_at: key.expires_at,
            model_patterns: decode(key.model_patterns.clone())?,
            quota_micros: key.quota_micros,
            rpm: key.rpm,
            concurrency: key.concurrency,
            allowed_ips: decode(key.allowed_ips.clone())?,
        })
    }
}
async fn keys(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(page): Query<Page>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, false).await?;
    let owner_id = owner(&p, page.user_id)?;
    let (limit, offset) = page.window()?;
    let items=sqlx::query_as::<_,ApiKey>("SELECT * FROM api_keys WHERE ($1::uuid IS NULL OR user_id=$1) AND name ILIKE $2 AND ($3::boolean IS NULL OR enabled=$3) AND ($4::timestamptz IS NULL OR created_at>=$4) AND ($5::timestamptz IS NULL OR created_at<$5) ORDER BY created_at DESC,id LIMIT $6 OFFSET $7")
        .bind(owner_id).bind(page.search()).bind(page.enabled).bind(page.from).bind(page.to).bind(limit).bind(offset).fetch_all(&state.pool).await?;
    let total:i64=sqlx::query_scalar("SELECT count(*) FROM api_keys WHERE ($1::uuid IS NULL OR user_id=$1) AND name ILIKE $2 AND ($3::boolean IS NULL OR enabled=$3) AND ($4::timestamptz IS NULL OR created_at>=$4) AND ($5::timestamptz IS NULL OR created_at<$5)")
        .bind(owner_id).bind(page.search()).bind(page.enabled).bind(page.from).bind(page.to).fetch_one(&state.pool).await?;
    Ok(Json(json!({"items":items,"total":total})))
}
async fn key(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, false).await?;
    let item = sqlx::query_as::<_, ApiKey>("SELECT * FROM api_keys WHERE id=$1")
        .bind(id)
        .fetch_one(&state.pool)
        .await?;
    can_read_key(&p, &item)?;
    Ok(Json(json!({"item":item})))
}
fn key_display(raw: &str) -> (String, String) {
    let chars: Vec<char> = raw.chars().collect();
    let len = chars.len();
    if len <= 2 {
        return (String::new(), String::new());
    }
    if len <= 4 {
        return (
            chars[..1].iter().collect(),
            chars[len - 1..].iter().collect(),
        );
    }
    if len <= 14 {
        let side = (len / 3).clamp(1, 4);
        return (
            chars[..side].iter().collect(),
            chars[len - side..].iter().collect(),
        );
    }
    (
        chars[..10].iter().collect(),
        chars[len - 4..].iter().collect(),
    )
}
async fn create_key(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut payload): Json<Value>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    let defaults: Value = sqlx::query_scalar("SELECT value FROM settings WHERE key='site'")
        .fetch_optional(&state.pool)
        .await?
        .unwrap_or_default();
    let object = payload
        .as_object_mut()
        .ok_or_else(|| AppError::bad_request("密钥输入必须为对象"))?;
    if !object.contains_key("rpm")
        && let Some(value) = defaults.get("default_rpm")
    {
        object.insert("rpm".into(), value.clone());
    }
    if !object.contains_key("allowed_ips")
        && let Some(value) = defaults.get("default_allowed_ips")
    {
        object.insert("allowed_ips".into(), value.clone());
    }
    let mut input: KeyWrite = decode(payload)?;
    let user_id = owner(&p, input.user_id)?.unwrap_or(p.user.id);
    input.validate()?;
    if input.expires_at.is_some_and(|at| at <= Utc::now()) {
        return Err(AppError::bad_request("有效期必须晚于当前时间"));
    }
    let key_id = Uuid::new_v4();
    let token = input
        .custom_key
        .take()
        .unwrap_or_else(|| crypto::token("sk-relay-"));
    let key_hash = crypto::digest(&token);
    let (prefix, tail) = key_display(&token);
    let cipher = state.crypto.seal(&token, &format!("api-key:{key_id}"))?;
    let mut tx = config_tx(&state).await?;
    let enabled: bool = sqlx::query_scalar("SELECT enabled FROM users WHERE id=$1 FOR SHARE")
        .bind(user_id)
        .fetch_one(&mut *tx)
        .await?;
    if !enabled {
        return Err(AppError::conflict("不能为停用用户创建密钥"));
    }
    let dup: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM api_keys WHERE key_hash=$1)")
        .bind(&key_hash)
        .fetch_one(&mut *tx)
        .await?;
    if dup {
        return Err(AppError::conflict("该自定义密钥已被使用，请更换其他密钥"));
    }
    let item=sqlx::query_as::<_,ApiKey>("INSERT INTO api_keys(id,user_id,name,key_hash,secret_cipher,prefix,tail,enabled,expires_at,model_patterns,quota_micros,rpm,concurrency,allowed_ips) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14) RETURNING *")
        .bind(key_id).bind(user_id).bind(input.name).bind(key_hash).bind(cipher).bind(prefix).bind(tail).bind(input.enabled).bind(input.expires_at).bind(json!(input.model_patterns)).bind(input.quota_micros).bind(input.rpm).bind(input.concurrency).bind(json!(input.allowed_ips)).fetch_one(&mut *tx).await?;
    audit(
        &mut tx,
        p.user.id,
        "key.create",
        item.id,
        json!({"user_id":user_id}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"item":item,"token":token})))
}
async fn update_key(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(changes): Json<Value>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    let mut tx = config_tx(&state).await?;
    let old = sqlx::query_as::<_, ApiKey>("SELECT * FROM api_keys WHERE id=$1 FOR UPDATE")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    can_read_key(&p, &old)?;
    if old.revoked_at.is_some() {
        return Err(AppError::conflict("已撤销的密钥不能修改"));
    }
    let mut input: KeyWrite = patch(&KeyWrite::from_key(&old)?, changes)?;
    input.validate()?;
    if input.user_id != Some(old.user_id) {
        return Err(AppError::bad_request("密钥创建后不能转移所属用户"));
    }
    if input.quota_micros.is_some_and(|q| {
        i128::from(q) < i128::from(old.used_micros) + i128::from(old.reserved_micros)
    }) {
        return Err(AppError::conflict("额度不能小于已使用与已预留之和"));
    }
    let item = if let Some(custom) = input.custom_key.take() {
        let key_hash = crypto::digest(&custom);
        let dup: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM api_keys WHERE key_hash=$1 AND id<>$2)",
        )
        .bind(&key_hash)
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        if dup {
            return Err(AppError::conflict("该自定义密钥已被使用，请更换其他密钥"));
        }
        let (prefix, tail) = key_display(&custom);
        let cipher = state.crypto.seal(&custom, &format!("api-key:{id}"))?;
        sqlx::query_as::<_,ApiKey>("UPDATE api_keys SET name=$2,enabled=$3,expires_at=$4,model_patterns=$5,quota_micros=$6,rpm=$7,concurrency=$8,allowed_ips=$9,key_hash=$10,secret_cipher=$11,prefix=$12,tail=$13 WHERE id=$1 RETURNING *")
            .bind(id).bind(input.name).bind(input.enabled).bind(input.expires_at).bind(json!(input.model_patterns)).bind(input.quota_micros).bind(input.rpm).bind(input.concurrency).bind(json!(input.allowed_ips)).bind(key_hash).bind(cipher).bind(prefix).bind(tail).fetch_one(&mut *tx).await?
    } else {
        sqlx::query_as::<_,ApiKey>("UPDATE api_keys SET name=$2,enabled=$3,expires_at=$4,model_patterns=$5,quota_micros=$6,rpm=$7,concurrency=$8,allowed_ips=$9 WHERE id=$1 RETURNING *")
            .bind(id).bind(input.name).bind(input.enabled).bind(input.expires_at).bind(json!(input.model_patterns)).bind(input.quota_micros).bind(input.rpm).bind(input.concurrency).bind(json!(input.allowed_ips)).fetch_one(&mut *tx).await?
    };
    audit(&mut tx, p.user.id, "key.update", id, json!({})).await?;
    tx.commit().await?;
    Ok(Json(json!({"item":item})))
}
async fn reset_key(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    let mut tx = config_tx(&state).await?;
    let old = sqlx::query_as::<_, ApiKey>("SELECT * FROM api_keys WHERE id=$1 FOR UPDATE")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    can_read_key(&p, &old)?;
    if old.revoked_at.is_some() {
        return Err(AppError::conflict("已撤销的密钥不能重置"));
    }
    let token = crypto::token("sk-relay-");
    let (prefix, tail) = key_display(&token);
    let cipher = state.crypto.seal(&token, &format!("api-key:{id}"))?;
    let item = sqlx::query_as::<_, ApiKey>(
        "UPDATE api_keys SET key_hash=$2,secret_cipher=$3,prefix=$4,tail=$5 WHERE id=$1 RETURNING *",
    )
    .bind(id)
    .bind(crypto::digest(&token))
    .bind(cipher)
    .bind(prefix)
    .bind(tail)
    .fetch_one(&mut *tx)
    .await?;
    audit(&mut tx, p.user.id, "key.reset", id, json!({})).await?;
    tx.commit().await?;
    Ok(Json(json!({"item":item,"token":token})))
}
async fn reveal_key_secret(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    let mut tx = config_tx(&state).await?;
    let item = sqlx::query_as::<_, ApiKey>("SELECT * FROM api_keys WHERE id=$1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    can_read_key(&p, &item)?;
    if item.revoked_at.is_some() {
        return Err(AppError::conflict("已撤销的密钥不能复制"));
    }
    let Some(cipher) = item.secret_cipher.as_deref() else {
        return Err(AppError::conflict(
            "该历史密钥创建时未加密保存完整内容，请点击“重置”生成可复制的新密钥",
        ));
    };
    let token = state.crypto.open(cipher, &format!("api-key:{id}"))?;
    audit(&mut tx, p.user.id, "key.copy", id, json!({})).await?;
    tx.commit().await?;
    Ok(Json(json!({"token":token})))
}
async fn revoke_key(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    let mut tx = config_tx(&state).await?;
    let old = sqlx::query_as::<_, ApiKey>("SELECT * FROM api_keys WHERE id=$1 FOR UPDATE")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    can_read_key(&p, &old)?;
    if old.revoked_at.is_none() {
        sqlx::query("UPDATE api_keys SET enabled=false,revoked_at=now(),key_hash=$2,secret_cipher=NULL WHERE id=$1")
            .bind(id)
            .bind(crypto::digest(&crypto::token("revoked-")))
            .execute(&mut *tx)
            .await?;
        audit(&mut tx, p.user.id, "key.revoke", id, json!({})).await?;
    }
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Schedule {
    pub enabled: bool,
    pub from: String,
    pub to: String,
    pub days: String,
    pub timezone: String,
}
impl Default for Schedule {
    fn default() -> Self {
        Self {
            enabled: false,
            from: "07:00".into(),
            to: "19:00".into(),
            days: "all".into(),
            timezone: "Asia/Shanghai".into(),
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ChannelConfig {
    pub concurrency: i32,
    pub load_factor: i32,
    pub max_sessions: i32,
    pub cost_rate_ppm: i64,
    pub window_limit_micros: i64,
    pub daily_limit_micros: i64,
    pub rpm_limit: i32,
    pub auto_pause: bool,
    pub guard: Option<bool>,
    pub limit_guard: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_prune_models: Option<bool>,
    pub ttfb_seconds: Option<u64>,
    pub total_seconds: Option<u64>,
    pub idle_seconds: Option<u64>,
    pub client_lock: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upstream_client: Option<String>,
    pub schedule: Schedule,
    pub available_models: Vec<String>,
    pub category: String,
    pub tags: Vec<String>,
    pub note: String,
}
impl Default for ChannelConfig {
    fn default() -> Self {
        Self {
            concurrency: 3,
            load_factor: 1,
            max_sessions: 0,
            cost_rate_ppm: 1_000_000,
            window_limit_micros: 0,
            daily_limit_micros: 0,
            rpm_limit: 0,
            auto_pause: true,
            guard: None,
            limit_guard: None,
            auto_prune_models: None,
            // None inherits the global routing timeouts; pinning numbers here
            // would silently override the settings page for every new channel.
            ttfb_seconds: None,
            total_seconds: None,
            idle_seconds: None,
            client_lock: None,
            upstream_client: None,
            schedule: Schedule::default(),
            available_models: vec![],
            category: "其他".into(),
            tags: vec![],
            note: String::new(),
        }
    }
}
fn normalize_upstream_client(field: &mut Option<String>) -> Result<()> {
    if let Some(value) = field.take() {
        if value.bytes().any(|byte| byte.is_ascii_control()) {
            return Err(AppError::bad_request("上游客户端不能包含换行或控制字符"));
        }
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            crate::upstream_clients::user_agent(trimmed)?;
            *field = Some(trimmed.into());
        }
    }
    Ok(())
}
impl ChannelConfig {
    fn validate(&mut self) -> Result<()> {
        if !(1..=1000).contains(&self.concurrency)
            || !(1..=100).contains(&self.load_factor)
            || !(0..=100000).contains(&self.max_sessions)
            || !(0..=100_000_000).contains(&self.cost_rate_ppm)
            || self.window_limit_micros < 0
            || self.daily_limit_micros < 0
            || !(0..=100000).contains(&self.rpm_limit)
        {
            return Err(AppError::bad_request("渠道并发、负载或额度配置无效"));
        }
        for timeout in [self.ttfb_seconds, self.total_seconds, self.idle_seconds]
            .into_iter()
            .flatten()
        {
            if !(1..=3600).contains(&timeout) {
                return Err(AppError::bad_request(
                    "超时须为 1–3600 秒，或 null 继承全局设置",
                ));
            }
        }
        if self.total_seconds.unwrap_or(600) < self.ttfb_seconds.unwrap_or(15) {
            return Err(AppError::bad_request("总超时不能小于首字超时"));
        }
        if self
            .client_lock
            .as_deref()
            .is_some_and(|s| !matches!(s, "claude-code" | "codex" | "openai-sdk"))
        {
            return Err(AppError::bad_request("客户端约束无效"));
        }
        normalize_upstream_client(&mut self.upstream_client)?;
        let schedule = &self.schedule;
        if !matches!(schedule.days.as_str(), "all" | "work" | "weekend")
            || !matches!(schedule.timezone.as_str(), "UTC" | "Asia/Shanghai")
            || schedule.from.len() != 5
            || schedule.to.len() != 5
            || NaiveTime::parse_from_str(&schedule.from, "%H:%M").is_err()
            || NaiveTime::parse_from_str(&schedule.to, "%H:%M").is_err()
            || (schedule.enabled && schedule.from == schedule.to)
        {
            return Err(AppError::bad_request(
                "时间表须为合法 HH:MM、all/work/weekend 和 UTC/Asia/Shanghai，启用时起止不可相同",
            ));
        }
        valid_text(&self.category, 100, true, "渠道分类")?;
        valid_text(&self.note, 4000, false, "备注")?;
        if self.tags.len() > 20 {
            return Err(AppError::bad_request("标签最多 20 个"));
        }
        for tag in &self.tags {
            valid_text(tag, 80, true, "标签")?;
        }
        if self.available_models.len() > 5000 {
            return Err(AppError::bad_request("可用模型数不得超过 5000"));
        }
        let mut available = HashSet::new();
        for model in &self.available_models {
            valid_model_name(model)?;
            if !available.insert(model.as_str()) {
                return Err(AppError::bad_request("可用模型存在重复项"));
            }
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChannelWrite {
    name: String,
    protocol: String,
    base_url: String,
    #[serde(default = "yes")]
    enabled: bool,
    #[serde(default)]
    proxy_id: Option<Uuid>,
    #[serde(default)]
    config: ChannelConfig,
    #[serde(default)]
    keys: Vec<String>,
}
impl ChannelWrite {
    fn validate(&mut self) -> Result<()> {
        self.name = self.name.trim().into();
        valid_text(&self.name, 100, true, "渠道名称")?;
        if !matches!(self.protocol.as_str(), "openai" | "anthropic" | "gemini") {
            return Err(AppError::bad_request("上游协议无效"));
        }
        self.base_url = self.base_url.trim().trim_end_matches('/').into();
        let parsed =
            url::Url::parse(&self.base_url).map_err(|_| AppError::bad_request("上游 URL 无效"))?;
        if self.base_url.len() > 2000
            || !matches!(parsed.scheme(), "http" | "https")
            || parsed.host_str().is_none()
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
        {
            return Err(AppError::bad_request(
                "上游须为 HTTP(S) 地址，不得包含认证信息、查询或片段",
            ));
        }
        if self.protocol == "gemini" {
            crate::gateway::routing::gemini_models_url(&self.base_url)?;
            for name in &mut self.config.available_models {
                *name = crate::gateway::routing::gemini_model_id(name)?.to_owned();
            }
        }
        self.config.validate()?;
        validate_secrets(&self.keys)?;
        Ok(())
    }
    fn from_channel(channel: &Channel) -> Result<Self> {
        Ok(Self {
            name: channel.name.clone(),
            protocol: channel.protocol.clone(),
            base_url: channel.base_url.clone(),
            enabled: channel.enabled,
            proxy_id: channel.proxy_id,
            config: decode(channel.config.clone())?,
            keys: vec![],
        })
    }
    fn as_channel(&self, id: Uuid) -> Result<Channel> {
        Ok(Channel {
            id,
            name: self.name.clone(),
            protocol: self.protocol.clone(),
            base_url: self.base_url.clone(),
            enabled: self.enabled,
            proxy_id: self.proxy_id,
            config: encode(&self.config)?,
            status: "unknown".into(),
            cooldown_until: None,
            last_error: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        })
    }
}
fn validate_secrets(keys: &[String]) -> Result<()> {
    if keys.len() > 100 {
        return Err(AppError::bad_request("每个渠道最多 100 个密钥"));
    }
    let mut seen = HashSet::new();
    for key in keys {
        if !(8..=8192).contains(&key.len())
            || !key.bytes().all(|b| b.is_ascii_graphic())
            || !seen.insert(key)
        {
            return Err(AppError::bad_request(
                "上游密钥须为 8–8192 字节、不含空白，且不得重复",
            ));
        }
    }
    Ok(())
}
async fn existing_channel(tx: &mut PgConnection, id: Uuid) -> Result<Channel> {
    Ok(sqlx::query_as::<_, Channel>(
        "SELECT * FROM channels WHERE id=$1 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(id)
    .fetch_one(tx)
    .await?)
}
async fn proxy_exists(tx: &mut PgConnection, id: Option<Uuid>) -> Result<()> {
    if let Some(id) = id {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM proxies WHERE id=$1)")
            .bind(id)
            .fetch_one(tx)
            .await?;
        if !exists {
            return Err(AppError::bad_request("所选代理不存在"));
        }
    }
    Ok(())
}
async fn insert_channel_keys(
    tx: &mut PgConnection,
    state: &AppState,
    channel_id: Uuid,
    keys: &[String],
) -> Result<()> {
    validate_secrets(keys)?;
    let existing: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id,secret_cipher FROM channel_keys WHERE channel_id=$1 AND revoked_at IS NULL",
    )
    .bind(channel_id)
    .fetch_all(&mut *tx)
    .await?;
    if existing.len() + keys.len() > 100 {
        return Err(AppError::bad_request("每个渠道最多 100 个密钥"));
    }
    let mut seen = HashSet::new();
    for (id, cipher) in existing {
        seen.insert(state.crypto.open(&cipher, &format!("channel-key:{id}"))?);
    }
    for raw in keys {
        if !seen.insert(raw.clone()) {
            return Err(AppError::conflict("该渠道已保存相同的上游密钥"));
        }
        let id = Uuid::new_v4();
        let cipher = state.crypto.seal(raw, &format!("channel-key:{id}"))?;
        let (_, tail) = key_display(raw);
        sqlx::query(
            "INSERT INTO channel_keys(id,channel_id,secret_cipher,tail) VALUES($1,$2,$3,$4)",
        )
        .bind(id)
        .bind(channel_id)
        .bind(cipher)
        .bind(tail)
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}
async fn channel_item(pool: &sqlx::PgPool, id: Uuid) -> Result<Value> {
    Ok(sqlx::query_scalar("SELECT (to_jsonb(c)-'deleted_at') || jsonb_build_object('keys',COALESCE((SELECT jsonb_agg(jsonb_build_object('id',k.id,'tail',k.tail,'enabled',k.enabled,'failure_count',k.failure_count,'cooldown_until',k.cooldown_until,'created_at',k.created_at) ORDER BY k.created_at,k.id) FROM channel_keys k WHERE k.channel_id=c.id AND k.revoked_at IS NULL),'[]'::jsonb)) FROM channels c WHERE c.id=$1 AND c.deleted_at IS NULL")
        .bind(id).fetch_one(pool).await?)
}
async fn channels(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(page): Query<Page>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, false)
        .await?
        .require_admin()?;
    let (limit, offset) = page.window()?;
    let items:Vec<Value>=sqlx::query_scalar("SELECT (to_jsonb(c)-'deleted_at') || jsonb_build_object('keys',COALESCE((SELECT jsonb_agg(jsonb_build_object('id',k.id,'tail',k.tail,'enabled',k.enabled,'failure_count',k.failure_count,'cooldown_until',k.cooldown_until) ORDER BY k.created_at,k.id) FROM channel_keys k WHERE k.channel_id=c.id AND k.revoked_at IS NULL),'[]'::jsonb)) FROM channels c WHERE deleted_at IS NULL AND name ILIKE $1 AND ($2::boolean IS NULL OR enabled=$2) AND ($3::text IS NULL OR protocol=$3) AND ($4::text IS NULL OR config->>'category'=$4) AND ($5::text IS NULL OR status=$5) AND ($6::timestamptz IS NULL OR created_at>=$6) AND ($7::timestamptz IS NULL OR created_at<$7) ORDER BY created_at DESC,id LIMIT $8 OFFSET $9")
        .bind(page.search()).bind(page.enabled).bind(&page.protocol).bind(&page.category).bind(&page.status).bind(page.from).bind(page.to).bind(limit).bind(offset).fetch_all(&state.pool).await?;
    let total:i64=sqlx::query_scalar("SELECT count(*) FROM channels WHERE deleted_at IS NULL AND name ILIKE $1 AND ($2::boolean IS NULL OR enabled=$2) AND ($3::text IS NULL OR protocol=$3) AND ($4::text IS NULL OR config->>'category'=$4) AND ($5::text IS NULL OR status=$5) AND ($6::timestamptz IS NULL OR created_at>=$6) AND ($7::timestamptz IS NULL OR created_at<$7)")
        .bind(page.search()).bind(page.enabled).bind(&page.protocol).bind(&page.category).bind(&page.status).bind(page.from).bind(page.to).fetch_one(&state.pool).await?;
    Ok(Json(json!({"items":items,"total":total})))
}
async fn channel(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, false)
        .await?
        .require_admin()?;
    Ok(Json(json!({"item":channel_item(&state.pool,id).await?})))
}
async fn create_channel(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut payload): Json<Value>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    let site: Value = sqlx::query_scalar("SELECT value FROM settings WHERE key='site'")
        .fetch_optional(&state.pool)
        .await?
        .unwrap_or_default();
    let object = payload
        .as_object_mut()
        .ok_or_else(|| AppError::bad_request("渠道配置必须为对象"))?;
    let config = object
        .entry("config")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| AppError::bad_request("渠道config必须为对象"))?;
    if !config.contains_key("window_limit_micros") {
        config.insert(
            "window_limit_micros".into(),
            site.get("default_window_limit_micros")
                .cloned()
                .unwrap_or(json!(80_000_000)),
        );
    }
    let mut input: ChannelWrite = decode(payload)?;
    input.validate()?;
    if input.keys.is_empty() {
        return Err(AppError::bad_request("渠道至少需要一个上游密钥"));
    }
    let id = Uuid::new_v4();
    let mut tx = config_tx(&state).await?;
    proxy_exists(&mut tx, input.proxy_id).await?;
    sqlx::query("INSERT INTO channels(id,name,protocol,base_url,enabled,proxy_id,config) VALUES($1,$2,$3,$4,$5,$6,$7)")
        .bind(id).bind(&input.name).bind(&input.protocol).bind(&input.base_url).bind(input.enabled).bind(input.proxy_id).bind(encode(&input.config)?).execute(&mut *tx).await?;
    insert_channel_keys(&mut tx, &state, id, &input.keys).await?;
    audit(
        &mut tx,
        p.user.id,
        "channel.create",
        id,
        json!({"protocol":input.protocol,"key_count":input.keys.len()}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"item":channel_item(&state.pool,id).await?})))
}
async fn prune_routes(tx: &mut PgConnection, channel_id: Uuid) -> Result<()> {
    let models =
        sqlx::query_as::<_, Model>("SELECT * FROM models WHERE routes @> $1::jsonb FOR UPDATE")
            .bind(json!([[{"channel_id":channel_id}]]))
            .fetch_all(&mut *tx)
            .await?;
    for model in models {
        let mut routes: Routes = decode(model.routes.clone())?;
        for layer in &mut routes {
            layer.retain(|r| r.channel_id != channel_id);
        }
        routes.retain(|layer| !layer.is_empty());
        if json!(routes) != model.routes {
            sqlx::query("UPDATE models SET routes=$2,updated_at=now() WHERE name=$1")
                .bind(&model.name)
                .bind(json!(routes))
                .execute(&mut *tx)
                .await?;
        }
    }
    Ok(())
}
async fn update_channel(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(changes): Json<Value>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    let mut tx = config_tx(&state).await?;
    let current = existing_channel(&mut tx, id).await?;
    let mut input: ChannelWrite = patch(&ChannelWrite::from_channel(&current)?, changes)?;
    input.validate()?;
    proxy_exists(&mut tx, input.proxy_id).await?;
    insert_channel_keys(&mut tx, &state, id, &input.keys).await?;
    let usable: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM channel_keys WHERE channel_id=$1 AND enabled AND revoked_at IS NULL",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if input.enabled && usable == 0 {
        return Err(AppError::conflict("启用渠道前至少需要一个启用的密钥"));
    }
    sqlx::query("UPDATE channels SET name=$2,protocol=$3,base_url=$4,enabled=$5,proxy_id=$6,config=$7,updated_at=now() WHERE id=$1")
        .bind(id).bind(input.name).bind(input.protocol).bind(input.base_url).bind(input.enabled).bind(input.proxy_id).bind(encode(&input.config)?).execute(&mut *tx).await?;
    audit(
        &mut tx,
        p.user.id,
        "channel.update",
        id,
        json!({"added_keys":input.keys.len()}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"item":channel_item(&state.pool,id).await?})))
}
async fn delete_channel(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    let mut tx = config_tx(&state).await?;
    existing_channel(&mut tx, id).await?;
    prune_routes(&mut tx, id).await?;
    sqlx::query("UPDATE channels SET enabled=false,deleted_at=now(),updated_at=now() WHERE id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE channel_keys SET enabled=false,revoked_at=COALESCE(revoked_at,now()) WHERE channel_id=$1").bind(id).execute(&mut *tx).await?;
    audit(&mut tx, p.user.id, "channel.delete", id, json!({})).await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CopyChannel {
    name: String,
}
async fn copy_channel(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(input): Json<CopyChannel>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    valid_text(&input.name, 100, true, "渠道名称")?;
    let mut tx = config_tx(&state).await?;
    let source = existing_channel(&mut tx, id).await?;
    let copied = Uuid::new_v4();
    sqlx::query("INSERT INTO channels(id,name,protocol,base_url,enabled,proxy_id,config) VALUES($1,$2,$3,$4,false,$5,$6)")
        .bind(copied).bind(input.name.trim()).bind(source.protocol).bind(source.base_url).bind(source.proxy_id).bind(source.config).execute(&mut *tx).await?;
    let old_keys:Vec<(Uuid,String,bool)>=sqlx::query_as("SELECT id,secret_cipher,enabled FROM channel_keys WHERE channel_id=$1 AND revoked_at IS NULL ORDER BY created_at,id")
        .bind(id).fetch_all(&mut *tx).await?;
    for (key_id, cipher, enabled) in old_keys {
        let raw = state
            .crypto
            .open(&cipher, &format!("channel-key:{key_id}"))?;
        let copied_key = Uuid::new_v4();
        let copied_cipher = state
            .crypto
            .seal(&raw, &format!("channel-key:{copied_key}"))?;
        let (_, tail) = key_display(&raw);
        sqlx::query("INSERT INTO channel_keys(id,channel_id,secret_cipher,tail,enabled) VALUES($1,$2,$3,$4,$5)")
            .bind(copied_key).bind(copied).bind(copied_cipher).bind(tail).bind(enabled).execute(&mut *tx).await?;
    }
    audit(
        &mut tx,
        p.user.id,
        "channel.copy",
        copied,
        json!({"source_id":id}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(
        json!({"item":channel_item(&state.pool,copied).await?}),
    ))
}
async fn channel_keys(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, false)
        .await?
        .require_admin()?;
    let item = channel_item(&state.pool, id).await?;
    let items = &item["keys"];
    Ok(Json(
        json!({"items":items,"total":items.as_array().map_or(0,Vec::len)}),
    ))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewChannelKeys {
    keys: Vec<String>,
}
async fn add_channel_keys(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(input): Json<NewChannelKeys>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    if input.keys.is_empty() {
        return Err(AppError::bad_request("请输入上游密钥"));
    }
    let mut tx = config_tx(&state).await?;
    existing_channel(&mut tx, id).await?;
    insert_channel_keys(&mut tx, &state, id, &input.keys).await?;
    audit(
        &mut tx,
        p.user.id,
        "channel.keys.add",
        id,
        json!({"count":input.keys.len()}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"item":channel_item(&state.pool,id).await?})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KeyEnabled {
    enabled: bool,
}
async fn change_channel_key(
    state: &AppState,
    p: &auth::Principal,
    id: Uuid,
    key_id: Uuid,
    enabled: bool,
    revoke: bool,
) -> Result<()> {
    let mut tx = config_tx(state).await?;
    let channel = existing_channel(&mut tx, id).await?;
    let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM channel_keys WHERE id=$1 AND channel_id=$2 AND revoked_at IS NULL)")
        .bind(key_id).bind(id).fetch_one(&mut *tx).await?;
    if !exists {
        return Err(AppError::not_found());
    }
    if !enabled && channel.enabled {
        let others:i64=sqlx::query_scalar("SELECT count(*) FROM channel_keys WHERE channel_id=$1 AND id<>$2 AND enabled AND revoked_at IS NULL")
            .bind(id).bind(key_id).fetch_one(&mut *tx).await?;
        if others == 0 {
            return Err(AppError::conflict(
                "请先停用渠道，再移除或停用最后一个可用密钥",
            ));
        }
    }
    sqlx::query("UPDATE channel_keys SET enabled=$3,revoked_at=CASE WHEN $4 THEN now() ELSE revoked_at END WHERE channel_id=$1 AND id=$2")
        .bind(id).bind(key_id).bind(enabled).bind(revoke).execute(&mut *tx).await?;
    audit(
        &mut tx,
        p.user.id,
        if revoke {
            "channel.key.revoke"
        } else {
            "channel.key.update"
        },
        key_id,
        json!({"channel_id":id,"enabled":enabled}),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
async fn update_channel_key(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, key_id)): Path<(Uuid, Uuid)>,
    Json(input): Json<KeyEnabled>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    change_channel_key(&state, &p, id, key_id, input.enabled, false).await?;
    Ok(Json(json!({"ok":true})))
}
async fn delete_channel_key(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, key_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    change_channel_key(&state, &p, id, key_id, false, true).await?;
    Ok(Json(json!({"ok":true})))
}

static PROBE_SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
fn probe_busy() -> AppError {
    AppError::new(
        StatusCode::TOO_MANY_REQUESTS,
        "probe_busy",
        "探测任务繁忙，请稍后重试",
    )
}
fn upstream_invalid() -> AppError {
    AppError::new(
        StatusCode::BAD_GATEWAY,
        "invalid_upstream_response",
        "上游模型列表格式无效或超过大小限制",
    )
}
async fn bounded_json(response: reqwest::Response) -> Result<Value> {
    const MAX_BYTES: usize = 2 * 1024 * 1024;
    if response
        .content_length()
        .is_some_and(|n| n > MAX_BYTES as u64)
    {
        return Err(upstream_invalid());
    }
    let mut body = Vec::new();
    let mut chunks = response.bytes_stream();
    while let Some(chunk) = chunks.next().await {
        let chunk = chunk.map_err(|_| upstream_invalid())?;
        if body.len() + chunk.len() > MAX_BYTES {
            return Err(upstream_invalid());
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| upstream_invalid())
}
async fn upstream_models(state: &AppState, channel: &Channel, secret: &str) -> Result<Vec<String>> {
    let _permit = PROBE_SLOTS.try_acquire().map_err(|_| probe_busy())?;
    read_upstream_models(state, channel, secret).await
}
pub(crate) async fn read_upstream_models(
    state: &AppState,
    channel: &Channel,
    secret: &str,
) -> Result<Vec<String>> {
    use crate::gateway::routing;

    tokio::time::timeout(Duration::from_secs(30), async {
        let client = routing::channel_client(state, channel).await?;
        let gemini = channel.protocol == "gemini";
        let mut names = Vec::new();
        let mut seen = HashSet::new();
        let mut cursors = HashSet::new();
        let mut next_page: Option<(&str, String)> = None;
        let mut scanned = 0;
        for _ in 0..10 {
            let mut request = routing::model_list_request(&client, channel, secret, 1000)?;
            if let Some(page) = next_page.take() {
                request = request.query(&[page]);
            }
            let response = request.send().await.map_err(|_| {
                AppError::new(
                    StatusCode::BAD_GATEWAY,
                    "upstream_unreachable",
                    "无法连接上游模型接口",
                )
            })?;
            let status = response.status();
            if !status.is_success() {
                let hint = if gemini {
                    match status.as_u16() {
                        300..=399 => "；为保护密钥不跟随重定向，请填写最终地址",
                        401 | 403 => "；请检查上游 Gemini API Key、项目权限和密钥限制",
                        404 => "；请检查 Gemini 原生 API 版本和反代前缀",
                        429 => "；上游限流或额度不足",
                        _ => "",
                    }
                } else {
                    ""
                };
                return Err(AppError::new(
                    StatusCode::BAD_GATEWAY,
                    "upstream_probe_failed",
                    format!("上游模型接口返回 HTTP {}{hint}", status.as_u16()),
                ));
            }
            let body = bounded_json(response).await?;
            let field = if gemini { "models" } else { "data" };
            let models: &[Value] = match body.get(field) {
                Some(Value::Array(models)) if body["error"].is_null() => models,
                None if gemini
                    && body
                        .as_object()
                        .is_some_and(|fields| fields.keys().all(|key| key == "nextPageToken")) =>
                {
                    &[]
                }
                _ => return Err(upstream_invalid()),
            };
            scanned += models.len();
            if scanned > 5000 {
                return Err(upstream_invalid());
            }
            for item in models {
                let name = if gemini {
                    let raw = item["name"].as_str().ok_or_else(upstream_invalid)?;
                    match &item["supportedGenerationMethods"] {
                        Value::Null => continue,
                        Value::Array(methods) if methods.iter().all(Value::is_string) => {
                            if !methods.iter().any(|method| method == "generateContent") {
                                continue;
                            }
                        }
                        _ => return Err(upstream_invalid()),
                    }
                    routing::gemini_model_id(raw).map_err(|_| upstream_invalid())?
                } else {
                    let name = item["id"].as_str().ok_or_else(upstream_invalid)?;
                    valid_model_name(name).map_err(|_| upstream_invalid())?;
                    name
                };
                if name.contains(secret) {
                    return Err(upstream_invalid());
                }
                if seen.insert(name.to_owned()) {
                    names.push(name.to_owned());
                }
            }
            let continuation = if gemini {
                body.get("nextPageToken")
                    .filter(|v| !v.is_null())
                    .map(|v| v.as_str().ok_or_else(upstream_invalid))
                    .transpose()?
                    .filter(|s| !s.is_empty())
                    .map(|s| ("pageToken", s))
            } else if channel.protocol == "anthropic" && body["has_more"].as_bool() == Some(true) {
                Some((
                    "after_id",
                    body["last_id"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .ok_or_else(upstream_invalid)?,
                ))
            } else {
                None
            };
            let Some((key, cursor)) = continuation else {
                return Ok(names);
            };
            if cursor.len() > 2000 || cursor.contains(secret) || !cursors.insert(cursor.to_owned())
            {
                return Err(upstream_invalid());
            }
            next_page = Some((key, cursor.to_owned()));
        }
        Err(AppError::new(
            StatusCode::BAD_GATEWAY,
            "upstream_model_limit",
            "上游模型列表超过 10 页，未保存不完整结果",
        ))
    })
    .await
    .map_err(|_| {
        AppError::new(
            StatusCode::GATEWAY_TIMEOUT,
            "upstream_timeout",
            "上游模型探测超时",
        )
    })?
}
async fn channel_and_secret(state: &AppState, id: Uuid) -> Result<(Channel, String)> {
    let channel =
        sqlx::query_as::<_, Channel>("SELECT * FROM channels WHERE id=$1 AND deleted_at IS NULL")
            .bind(id)
            .fetch_one(&state.pool)
            .await?;
    let (key_id,cipher):(Uuid,String)=sqlx::query_as("SELECT id,secret_cipher FROM channel_keys WHERE channel_id=$1 AND enabled AND revoked_at IS NULL AND (cooldown_until IS NULL OR cooldown_until<=now()) ORDER BY created_at,id LIMIT 1")
        .bind(id).fetch_optional(&state.pool).await?.ok_or_else(||AppError::conflict("渠道没有可用于探测的密钥"))?;
    let secret = state
        .crypto
        .open(&cipher, &format!("channel-key:{key_id}"))?;
    Ok((channel, secret))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChannelDiscoverRequest {
    #[serde(default)]
    channel_id: Option<Uuid>,
    name: String,
    protocol: String,
    base_url: String,
    #[serde(default = "yes")]
    enabled: bool,
    #[serde(default)]
    proxy_id: Option<Uuid>,
    #[serde(default)]
    config: ChannelConfig,
    #[serde(default)]
    keys: Vec<String>,
}
impl ChannelDiscoverRequest {
    fn into_channel_write(self) -> (Option<Uuid>, ChannelWrite) {
        (
            self.channel_id,
            ChannelWrite {
                name: self.name,
                protocol: self.protocol,
                base_url: self.base_url,
                enabled: self.enabled,
                proxy_id: self.proxy_id,
                config: self.config,
                keys: self.keys,
            },
        )
    }
}
async fn discover_draft(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<ChannelDiscoverRequest>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, true)
        .await?
        .require_admin()?;
    let (channel_id, mut write) = input.into_channel_write();
    write.validate()?;
    if let Some(proxy_id) = write.proxy_id {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM proxies WHERE id=$1)")
            .bind(proxy_id)
            .fetch_one(&state.pool)
            .await?;
        if !exists {
            return Err(AppError::bad_request("所选代理不存在"));
        }
    }
    let secret = if let Some(first) = write.keys.first() {
        first.clone()
    } else if let Some(id) = channel_id {
        let (_existing, saved_secret) = channel_and_secret(&state, id).await?;
        saved_secret
    } else {
        return Err(AppError::bad_request("拉取模型需要上游密钥"));
    };
    let channel = write.as_channel(channel_id.unwrap_or_else(Uuid::new_v4))?;
    let items = upstream_models(&state, &channel, &secret).await?;
    Ok(Json(json!({"total":items.len(),"items":items})))
}
async fn discover_channel(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    let (before, secret) = channel_and_secret(&state, id).await?;
    let names = upstream_models(&state, &before, &secret).await?;
    let mut tx = config_tx(&state).await?;
    let current = existing_channel(&mut tx, id).await?;
    if before.updated_at != current.updated_at {
        return Err(AppError::conflict("拉取期间渠道配置已改变，请重新拉取"));
    }
    let mut config: ChannelConfig = decode(current.config)?;
    config.available_models = names.clone();
    config.validate()?;
    sqlx::query("UPDATE channels SET config=$2,updated_at=now() WHERE id=$1")
        .bind(id)
        .bind(encode(&config)?)
        .execute(&mut *tx)
        .await?;
    audit(
        &mut tx,
        p.user.id,
        "channel.models.discover",
        id,
        json!({"discovered":names.len()}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(
        json!({"item":channel_item(&state.pool,id).await?,"discovered_models":names}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChannelOnboardWrite {
    items: Vec<ChannelOnboardItem>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChannelOnboardItem {
    upstream_model: String,
    public_name: String,
    mode: String,
    #[serde(default = "default_onboard_weight")]
    weight: u32,
    #[serde(default)]
    tier: usize,
    #[serde(default)]
    group_id: Option<Uuid>,
    #[serde(default = "yes")]
    enabled: bool,
    #[serde(default)]
    prices: Prices,
    #[serde(default)]
    capabilities: Vec<String>,
    #[serde(default)]
    config: ModelConfig,
}

fn default_onboard_weight() -> u32 {
    100
}

async fn onboard_channel_models(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(input): Json<ChannelOnboardWrite>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    if input.items.is_empty() || input.items.len() > 200 {
        return Err(AppError::bad_request("批量上线每次须包含 1–200 个模型"));
    }
    let mut seen_public = HashSet::new();
    for item in &input.items {
        valid_model_name(&item.public_name)?;
        if !matches!(item.mode.as_str(), "create" | "attach") {
            return Err(AppError::bad_request("上线模式须为 create 或 attach"));
        }
        if !(1..=100000).contains(&item.weight) {
            return Err(AppError::bad_request("路由权重须为 1–100000"));
        }
        if item.tier >= 16 {
            return Err(AppError::bad_request("路由层最多 16 层"));
        }
        if !seen_public.insert(item.public_name.as_str()) {
            return Err(AppError::bad_request("批量上线中公开模型名不可重复"));
        }
    }
    let mut tx = config_tx(&state).await?;
    let current = existing_channel(&mut tx, id).await?;
    let mut channel_config: ChannelConfig = decode(current.config)?;
    let mut config_changed = false;
    let mut created = Vec::new();
    let mut updated = Vec::new();
    let mut names = Vec::with_capacity(input.items.len());
    for mut item in input.items {
        if current.protocol == "gemini" {
            item.upstream_model =
                crate::gateway::routing::gemini_model_id(&item.upstream_model)?.to_owned();
        } else {
            valid_model_name(&item.upstream_model)?;
        }
        if !channel_config
            .available_models
            .contains(&item.upstream_model)
            && channel_config.available_models.len() < 5000
        {
            channel_config
                .available_models
                .push(item.upstream_model.clone());
            config_changed = true;
        }
        let target = RouteTarget {
            channel_id: id,
            weight: item.weight,
            upstream_model: item.upstream_model.clone(),
        };
        if item.mode == "create" {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM models WHERE name=$1)")
                    .bind(&item.public_name)
                    .fetch_one(&mut *tx)
                    .await?;
            if exists {
                return Err(AppError::conflict(format!(
                    "公开模型 {} 已存在，请改用挂载模式或修改公开名",
                    item.public_name
                )));
            }
            let mut model_write = ModelWrite {
                name: item.public_name.clone(),
                group_id: item.group_id,
                enabled: item.enabled,
                prices: item.prices,
                capabilities: item.capabilities,
                routes: vec![vec![target]],
                config: item.config,
            };
            model_write.validate()?;
            let group_id = validate_routes(&mut tx, &model_write).await?;
            sqlx::query("INSERT INTO models(name,group_id,enabled,prices,capabilities,routes,config) VALUES($1,$2,$3,$4,$5,$6,$7)")
                .bind(&model_write.name)
                .bind(group_id)
                .bind(model_write.enabled)
                .bind(encode(&model_write.prices)?)
                .bind(json!(model_write.capabilities))
                .bind(json!(model_write.routes))
                .bind(encode(&model_write.config)?)
                .execute(&mut *tx)
                .await?;
            audit(
                &mut tx,
                p.user.id,
                "model.create",
                &model_write.name,
                json!({"group_id":group_id,"prices":model_write.prices,"onboard_channel_id":id}),
            )
            .await?;
            created.push(model_write.name.clone());
            names.push(model_write.name);
        } else {
            let existing =
                sqlx::query_as::<_, Model>("SELECT * FROM models WHERE name=$1 FOR UPDATE")
                    .bind(&item.public_name)
                    .fetch_optional(&mut *tx)
                    .await?
                    .ok_or_else(|| {
                        AppError::bad_request(format!(
                            "待挂载的公开模型 {} 不存在",
                            item.public_name
                        ))
                    })?;
            let mut model_write = ModelWrite::from_model(&existing)?;
            for layer in &mut model_write.routes {
                layer.retain(|r| r.channel_id != id);
            }
            model_write.routes.retain(|layer| !layer.is_empty());
            if item.tier < model_write.routes.len() {
                model_write.routes[item.tier].push(target);
            } else {
                model_write.routes.push(vec![target]);
            }
            model_write.validate()?;
            let group_id = validate_routes(&mut tx, &model_write).await?;
            sqlx::query("UPDATE models SET routes=$2,updated_at=now() WHERE name=$1")
                .bind(&model_write.name)
                .bind(json!(model_write.routes))
                .execute(&mut *tx)
                .await?;
            audit(
                &mut tx,
                p.user.id,
                "model.update",
                &model_write.name,
                json!({"group_id":group_id,"onboard_channel_id":id,"upstream_model":item.upstream_model,"weight":item.weight,"tier":item.tier}),
            )
            .await?;
            updated.push(model_write.name.clone());
            names.push(model_write.name);
        }
    }
    if config_changed {
        channel_config.validate()?;
        sqlx::query("UPDATE channels SET config=$2,updated_at=now() WHERE id=$1")
            .bind(id)
            .bind(encode(&channel_config)?)
            .execute(&mut *tx)
            .await?;
    }
    audit(
        &mut tx,
        p.user.id,
        "channel.onboard",
        id,
        json!({"created":created.len(),"updated":updated.len()}),
    )
    .await?;
    tx.commit().await?;
    let mut items = Vec::with_capacity(names.len());
    for name in &names {
        items.push(model_item(&state, name, true).await?);
    }
    Ok(Json(json!({
        "created": created,
        "updated": updated,
        "items": items,
        "channel": channel_item(&state.pool, id).await?,
    })))
}

#[derive(Debug, Default, Serialize)]
pub(crate) struct OffboardReport {
    pub removed_routes: usize,
    pub affected_models: Vec<String>,
    pub disabled_models: Vec<String>,
    pub removed_upstream_models: Vec<String>,
}

enum OffboardTarget {
    Specific {
        upstream_models: HashSet<String>,
        public_models: Option<HashSet<String>>,
    },
    MissingFrom(HashSet<String>),
}

async fn offboard_channel_routes_in_tx(
    tx: &mut PgConnection,
    channel_id: Uuid,
    target: OffboardTarget,
    disable_empty_models: bool,
) -> Result<OffboardReport> {
    let models = sqlx::query_as::<_, Model>(
        "SELECT * FROM models WHERE routes @> $1::jsonb ORDER BY name FOR UPDATE",
    )
    .bind(json!([[{"channel_id": channel_id}]]))
    .fetch_all(&mut *tx)
    .await?;

    let mut report = OffboardReport::default();
    let mut removed_upstreams = std::collections::BTreeSet::new();

    for model in models {
        if let OffboardTarget::Specific {
            public_models: Some(ref allowed_public),
            ..
        } = target
            && !allowed_public.contains(&model.name)
        {
            continue;
        }
        let mut routes: Routes = decode(model.routes.clone())?;
        let mut removed_here = 0usize;
        for layer in &mut routes {
            layer.retain(|r| {
                if r.channel_id != channel_id {
                    return true;
                }
                let remove = match &target {
                    OffboardTarget::Specific {
                        upstream_models, ..
                    } => upstream_models.contains(&r.upstream_model),
                    OffboardTarget::MissingFrom(available) => {
                        !available.contains(&r.upstream_model)
                    }
                };
                if remove {
                    removed_here += 1;
                    removed_upstreams.insert(r.upstream_model.clone());
                }
                !remove
            });
        }
        if removed_here == 0 {
            continue;
        }
        routes.retain(|layer| !layer.is_empty());
        let disable = disable_empty_models && routes.is_empty() && model.enabled;
        let next_enabled = if disable { false } else { model.enabled };
        sqlx::query("UPDATE models SET routes=$2,enabled=$3,updated_at=now() WHERE name=$1")
            .bind(&model.name)
            .bind(json!(routes))
            .bind(next_enabled)
            .execute(&mut *tx)
            .await?;
        report.removed_routes += removed_here;
        report.affected_models.push(model.name.clone());
        if disable {
            report.disabled_models.push(model.name);
        }
    }
    if report.removed_routes > 0 {
        sqlx::query("DELETE FROM sticky_routes WHERE channel_id=$1")
            .bind(channel_id)
            .execute(&mut *tx)
            .await?;
    }
    report.removed_upstream_models = removed_upstreams.into_iter().collect();
    Ok(report)
}

pub(crate) async fn sync_channel_models_and_prune(
    state: &AppState,
    channel_id: Uuid,
    expected_updated_at: DateTime<Utc>,
    names: &[String],
    prune_missing: bool,
    disable_empty_models: bool,
) -> Result<Option<OffboardReport>> {
    let mut tx = config_tx(state).await?;
    let current = match existing_channel(&mut tx, channel_id).await {
        Ok(channel) => channel,
        Err(error) if error.code == "not_found" => return Ok(None),
        Err(error) => return Err(error),
    };
    if current.updated_at != expected_updated_at {
        return Ok(None);
    }
    let mut config: ChannelConfig = decode(current.config)?;
    config.available_models = names.to_vec();
    config.validate()?;
    sqlx::query("UPDATE channels SET config=$2,updated_at=now() WHERE id=$1")
        .bind(channel_id)
        .bind(encode(&config)?)
        .execute(&mut *tx)
        .await?;

    let should_prune = config.auto_prune_models.unwrap_or(prune_missing);
    let report = if should_prune && !names.is_empty() {
        let available: HashSet<String> = names.iter().cloned().collect();
        let report = offboard_channel_routes_in_tx(
            &mut tx,
            channel_id,
            OffboardTarget::MissingFrom(available),
            disable_empty_models,
        )
        .await?;
        if report.removed_routes > 0 {
            sqlx::query(
                "INSERT INTO audit_events(actor_id,action,target,details) VALUES(NULL,$1,$2,$3)",
            )
            .bind("channel.models.auto_prune")
            .bind(channel_id.to_string())
            .bind(json!({
                "removed_routes": report.removed_routes,
                "affected_models": &report.affected_models,
                "disabled_models": &report.disabled_models,
                "removed_upstream_models": &report.removed_upstream_models,
            }))
            .execute(&mut *tx)
            .await?;
        }
        report
    } else {
        OffboardReport::default()
    };

    tx.commit().await?;
    Ok(Some(report))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChannelOffboardWrite {
    #[serde(default)]
    upstream_models: Vec<String>,
    #[serde(default)]
    public_models: Vec<String>,
    #[serde(default)]
    prune_missing: bool,
    #[serde(default = "yes")]
    disable_empty_models: bool,
    #[serde(default)]
    remove_from_available: bool,
}

async fn offboard_channel_models(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(input): Json<ChannelOffboardWrite>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    if input.prune_missing && !input.upstream_models.is_empty() {
        return Err(AppError::bad_request(
            "prune_missing 与 upstream_models 不可同时指定",
        ));
    }
    if !input.prune_missing && input.upstream_models.is_empty() {
        return Err(AppError::bad_request(
            "请指定要下线的上游模型 ID，或启用 prune_missing",
        ));
    }
    if input.upstream_models.len() > 500 || input.public_models.len() > 500 {
        return Err(AppError::bad_request("单次最多下线 500 个模型"));
    }
    for name in &input.public_models {
        valid_model_name(name)?;
    }

    let mut tx = config_tx(&state).await?;
    let current = existing_channel(&mut tx, id).await?;
    let mut channel_config: ChannelConfig = decode(current.config)?;

    let report = if input.prune_missing {
        if channel_config.available_models.is_empty() {
            return Err(AppError::bad_request(
                "渠道当前发现清单为空，请先从上游拉取模型，或指定要下线的模型 ID",
            ));
        }
        let available: HashSet<String> = channel_config.available_models.iter().cloned().collect();
        offboard_channel_routes_in_tx(
            &mut tx,
            id,
            OffboardTarget::MissingFrom(available),
            input.disable_empty_models,
        )
        .await?
    } else {
        let mut targets = HashSet::with_capacity(input.upstream_models.len());
        for raw in &input.upstream_models {
            let normalized = if current.protocol == "gemini" {
                crate::gateway::routing::gemini_model_id(raw)?.to_owned()
            } else {
                valid_model_name(raw)?;
                raw.clone()
            };
            targets.insert(normalized);
        }
        let public_filter = if input.public_models.is_empty() {
            None
        } else {
            Some(input.public_models.iter().cloned().collect())
        };
        let report = offboard_channel_routes_in_tx(
            &mut tx,
            id,
            OffboardTarget::Specific {
                upstream_models: targets.clone(),
                public_models: public_filter,
            },
            input.disable_empty_models,
        )
        .await?;
        if input.remove_from_available {
            let before_len = channel_config.available_models.len();
            channel_config
                .available_models
                .retain(|m| !targets.contains(m));
            if channel_config.available_models.len() != before_len {
                channel_config.validate()?;
                sqlx::query("UPDATE channels SET config=$2,updated_at=now() WHERE id=$1")
                    .bind(id)
                    .bind(encode(&channel_config)?)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        report
    };

    audit(
        &mut tx,
        p.user.id,
        "channel.offboard",
        id,
        json!({
            "prune_missing": input.prune_missing,
            "disable_empty_models": input.disable_empty_models,
            "removed_routes": report.removed_routes,
            "affected_models": &report.affected_models,
            "disabled_models": &report.disabled_models,
            "removed_upstream_models": &report.removed_upstream_models,
        }),
    )
    .await?;
    tx.commit().await?;

    let items: Vec<Value> = if report.affected_models.is_empty() {
        Vec::new()
    } else {
        sqlx::query_scalar(
            "SELECT to_jsonb(m)||jsonb_build_object('rate_ppm',g.rate_ppm,'group_name',g.name)
             FROM models m JOIN model_groups g ON g.id=m.group_id
             WHERE m.name = ANY($1) ORDER BY m.name",
        )
        .bind(&report.affected_models)
        .fetch_all(&state.pool)
        .await?
    };

    Ok(Json(json!({
        "removed_routes": report.removed_routes,
        "affected_models": report.affected_models,
        "disabled_models": report.disabled_models,
        "removed_upstream_models": report.removed_upstream_models,
        "items": items,
        "channel": channel_item(&state.pool, id).await?,
    })))
}
async fn test_channel(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    let (before, secret) = channel_and_secret(&state, id).await?;
    let started = Instant::now();
    let result = upstream_models(&state, &before, &secret).await;
    if result
        .as_ref()
        .is_err_and(|error| error.code == "probe_busy")
    {
        return Err(probe_busy());
    }
    let elapsed = started.elapsed().as_millis().min(i32::MAX as u128) as i32;
    let mut tx = config_tx(&state).await?;
    let current = existing_channel(&mut tx, id).await?;
    if current.updated_at != before.updated_at {
        return Err(AppError::conflict("测试期间渠道配置已改变，请重新测试"));
    }
    let last_error = result.as_ref().err().map(|e| e.message.clone());
    sqlx::query("INSERT INTO channel_probes(channel_id,ok,elapsed_ms) VALUES($1,$2,$3)")
        .bind(id)
        .bind(result.is_ok())
        .bind(elapsed)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE channels SET status=$2,last_error=$3,cooldown_until=CASE WHEN $4 THEN NULL ELSE cooldown_until END WHERE id=$1")
        .bind(id).bind(if result.is_ok(){"ok"}else{"error"}).bind(last_error).bind(result.is_ok()).execute(&mut *tx).await?;
    audit(
        &mut tx,
        p.user.id,
        "channel.test",
        id,
        json!({"ok":result.is_ok(),"latency_ms":elapsed,"probe":"models_list"}),
    )
    .await?;
    tx.commit().await?;
    let models = result?;
    Ok(Json(
        json!({"ok":true,"probe":"models_list","latency_ms":elapsed,"model_count":models.len()}),
    ))
}
async fn channel_balance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, true)
        .await?
        .require_admin()?;
    let _: Channel = sqlx::query_as("SELECT * FROM channels WHERE id=$1 AND deleted_at IS NULL")
        .bind(id)
        .fetch_one(&state.pool)
        .await?;
    Err(AppError::new(
        StatusCode::NOT_IMPLEMENTED,
        "balance_not_supported",
        "当前协议没有通用的供应商余额查询接口；需配置明确的厂商适配器",
    ))
}

#[derive(sqlx::FromRow)]
struct GroupRow {
    id: Uuid,
    name: String,
    rate_ppm: i64,
    note: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct GroupWrite {
    name: String,
    #[serde(default = "one_million")]
    rate_ppm: i64,
    #[serde(default)]
    note: String,
    #[serde(default)]
    models: Option<Vec<String>>,
}
impl GroupWrite {
    fn validate(&mut self) -> Result<()> {
        self.name = self.name.trim().into();
        valid_text(&self.name, 100, true, "分组名称")?;
        valid_text(&self.note, 4000, false, "分组说明")?;
        if !(0..=100_000_000).contains(&self.rate_ppm) {
            return Err(AppError::bad_request(
                "分组倍率须为 0–100 倍，以 ppm 整数传入",
            ));
        }
        if let Some(models) = &self.models {
            if models.len() > 5000 {
                return Err(AppError::bad_request("单次分组操作最多 5000 个模型"));
            }
            let mut seen = HashSet::new();
            for name in models {
                valid_model_name(name)?;
                if !seen.insert(name) {
                    return Err(AppError::bad_request("模型列表存在重复项"));
                }
            }
        }
        Ok(())
    }
}
async fn default_group(tx: &mut PgConnection) -> Result<Uuid> {
    Ok(
        sqlx::query_scalar("SELECT id FROM model_groups WHERE name='default'")
            .fetch_one(tx)
            .await?,
    )
}
async fn assign_group_models(
    tx: &mut PgConnection,
    id: Uuid,
    selected: Option<&Vec<String>>,
) -> Result<()> {
    let Some(selected) = selected else {
        return Ok(());
    };
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM models WHERE name=ANY($1)")
        .bind(selected)
        .fetch_one(&mut *tx)
        .await?;
    if count != selected.len() as i64 {
        return Err(AppError::bad_request("选择的模型中包含不存在的模型"));
    }
    let fallback = default_group(tx).await?;
    if id != fallback {
        sqlx::query("UPDATE models SET group_id=$2,updated_at=now() WHERE group_id=$1 AND NOT(name=ANY($3))")
            .bind(id).bind(fallback).bind(selected).execute(&mut *tx).await?;
    }
    sqlx::query("UPDATE models SET group_id=$1,updated_at=now() WHERE name=ANY($2)")
        .bind(id)
        .bind(selected)
        .execute(&mut *tx)
        .await?;
    Ok(())
}
async fn group_item(pool: &sqlx::PgPool, id: Uuid) -> Result<Value> {
    Ok(sqlx::query_scalar("SELECT to_jsonb(g)||jsonb_build_object('models',COALESCE((SELECT jsonb_agg(m.name ORDER BY m.name) FROM models m WHERE m.group_id=g.id),'[]'::jsonb),'spent_30d_micros',COALESCE((SELECT sum(r.billed_micros) FROM requests r WHERE r.created_at>=now()-interval '30 days' AND r.price_snapshot->>'group_id'=g.id::text),0)) FROM model_groups g WHERE g.id=$1")
        .bind(id).fetch_one(pool).await?)
}
async fn groups(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(page): Query<Page>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, false)
        .await?
        .require_admin()?;
    let (limit, offset) = page.window()?;
    let items:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(g)||jsonb_build_object('models',COALESCE((SELECT jsonb_agg(m.name ORDER BY m.name) FROM models m WHERE m.group_id=g.id),'[]'::jsonb),'spent_30d_micros',COALESCE((SELECT sum(r.billed_micros) FROM requests r WHERE r.created_at>=now()-interval '30 days' AND r.price_snapshot->>'group_id'=g.id::text),0)) FROM model_groups g WHERE name ILIKE $1 ORDER BY (name='default') DESC,name,id LIMIT $2 OFFSET $3")
        .bind(page.search()).bind(limit).bind(offset).fetch_all(&state.pool).await?;
    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM model_groups WHERE name ILIKE $1")
        .bind(page.search())
        .fetch_one(&state.pool)
        .await?;
    Ok(Json(json!({"items":items,"total":total})))
}
async fn group(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, false)
        .await?
        .require_admin()?;
    Ok(Json(json!({"item":group_item(&state.pool,id).await?})))
}
async fn create_group(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut input): Json<GroupWrite>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    input.validate()?;
    let mut tx = config_tx(&state).await?;
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO model_groups(id,name,rate_ppm,note) VALUES($1,$2,$3,$4)")
        .bind(id)
        .bind(&input.name)
        .bind(input.rate_ppm)
        .bind(&input.note)
        .execute(&mut *tx)
        .await?;
    assign_group_models(&mut tx, id, input.models.as_ref()).await?;
    audit(
        &mut tx,
        p.user.id,
        "group.create",
        id,
        json!({"rate_ppm":input.rate_ppm}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"item":group_item(&state.pool,id).await?})))
}
async fn update_group(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(changes): Json<Value>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    let mut tx = config_tx(&state).await?;
    let row = sqlx::query_as::<_, GroupRow>("SELECT * FROM model_groups WHERE id=$1 FOR UPDATE")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    let mut input: GroupWrite = patch(
        &GroupWrite {
            name: row.name.clone(),
            rate_ppm: row.rate_ppm,
            note: row.note,
            models: None,
        },
        changes,
    )?;
    input.validate()?;
    if row.name == "default" && (input.name != "default" || input.rate_ppm != 1_000_000) {
        return Err(AppError::conflict("default的名称和 ×1 倍率不可修改"));
    }
    if row.name != "default" && input.name == "default" {
        return Err(AppError::conflict("default是保留名称"));
    }
    sqlx::query("UPDATE model_groups SET name=$2,rate_ppm=$3,note=$4 WHERE id=$1")
        .bind(row.id)
        .bind(&input.name)
        .bind(input.rate_ppm)
        .bind(&input.note)
        .execute(&mut *tx)
        .await?;
    assign_group_models(&mut tx, id, input.models.as_ref()).await?;
    audit(
        &mut tx,
        p.user.id,
        "group.update",
        id,
        json!({"rate_ppm":input.rate_ppm}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"item":group_item(&state.pool,id).await?})))
}
async fn delete_group(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    let mut tx = config_tx(&state).await?;
    let row = sqlx::query_as::<_, GroupRow>("SELECT * FROM model_groups WHERE id=$1 FOR UPDATE")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    let fallback = default_group(&mut tx).await?;
    if id == fallback {
        return Err(AppError::conflict("default不能删除"));
    }
    sqlx::query("UPDATE models SET group_id=$2,updated_at=now() WHERE group_id=$1")
        .bind(id)
        .bind(fallback)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM model_groups WHERE id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit(
        &mut tx,
        p.user.id,
        "group.delete",
        id,
        json!({"name":row.name,"fallback_group_id":fallback}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ModelConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    image_generation: Option<crate::gateway::images::ImageConfig>,
    listed: bool,
    concurrency: i32,
    max_output_tokens: u32,
    /// Output limit applied, and reserved for, when the request states none.
    /// Absent means the model maximum.
    #[serde(skip_serializing_if = "Option::is_none")]
    default_output_tokens: Option<u32>,
    context_window: u32,
    description: String,
    vendor: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    upstream_client: Option<String>,
}
impl Default for ModelConfig {
    fn default() -> Self {
        Self {
            image_generation: None,
            listed: true,
            concurrency: 100,
            max_output_tokens: 4096,
            default_output_tokens: None,
            context_window: 128000,
            description: String::new(),
            vendor: "other".into(),
            upstream_client: None,
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ModelWrite {
    name: String,
    #[serde(default)]
    group_id: Option<Uuid>,
    #[serde(default = "yes")]
    enabled: bool,
    prices: Prices,
    #[serde(default)]
    capabilities: Vec<String>,
    #[serde(default)]
    routes: Routes,
    #[serde(default)]
    config: ModelConfig,
}
impl ModelWrite {
    fn validate(&mut self) -> Result<()> {
        valid_model_name(&self.name)?;
        for price in [
            self.prices.input,
            self.prices.output,
            self.prices.cache_read,
            self.prices.cache_write,
        ] {
            if !(0..=1_000_000_000_000_000).contains(&price) {
                return Err(AppError::bad_request(
                    "模型价格须为非负整数 micros，且不超过 10^15",
                ));
            }
        }
        if !(1..=100000).contains(&self.config.concurrency)
            || !(1..=16_000_000).contains(&self.config.context_window)
            || self.config.max_output_tokens == 0
            || self.config.max_output_tokens > self.config.context_window
            || self
                .config
                .default_output_tokens
                .is_some_and(|v| v == 0 || v > self.config.max_output_tokens)
        {
            return Err(AppError::bad_request(
                "模型并发、上下文、最大输出或默认输出配置无效",
            ));
        }
        valid_text(&self.config.description, 4000, false, "模型描述")?;
        valid_text(&self.config.vendor, 100, true, "模型厂商")?;
        normalize_upstream_client(&mut self.config.upstream_client)?;
        let allowed = [
            "stream",
            "tools",
            "vision",
            "reasoning",
            "cache",
            "audio",
            "image_generation",
        ];
        let mut capabilities = HashSet::new();
        if self
            .capabilities
            .iter()
            .any(|c| !allowed.contains(&c.as_str()) || !capabilities.insert(c))
        {
            return Err(AppError::bad_request(
                "模型能力须为 stream/tools/vision/reasoning/cache/audio/image_generation，且不得重复",
            ));
        }
        let image_enabled = self
            .capabilities
            .iter()
            .any(|cap| cap == "image_generation");
        if image_enabled != self.config.image_generation.is_some() {
            return Err(AppError::bad_request("生图能力须同时配置图片规格价格"));
        }
        if let Some(image) = &self.config.image_generation {
            image.validate()?;
        }
        if self.routes.len() > 16 || self.routes.iter().map(Vec::len).sum::<usize>() > 100 {
            return Err(AppError::bad_request("路由最多 16 层、100 个目标"));
        }
        let mut seen = HashSet::new();
        for layer in &self.routes {
            if layer.is_empty() || !layer.iter().any(|r| r.weight > 0) {
                return Err(AppError::bad_request(
                    "路由层不能为空，且至少需要一个正权重目标",
                ));
            }
            for route in layer {
                valid_model_name(&route.upstream_model)?;
                if route.weight > 100000 || !seen.insert(route.channel_id) {
                    return Err(AppError::bad_request(
                        "路由权重须为 0–100000，同一模型不可重复使用同一渠道",
                    ));
                }
            }
        }
        Ok(())
    }
    fn from_model(model: &Model) -> Result<Self> {
        Ok(Self {
            name: model.name.clone(),
            group_id: Some(model.group_id),
            enabled: model.enabled,
            prices: decode(model.prices.clone())?,
            capabilities: decode(model.capabilities.clone())?,
            routes: decode(model.routes.clone())?,
            config: decode(model.config.clone())?,
        })
    }
}
async fn validate_routes(tx: &mut PgConnection, input: &ModelWrite) -> Result<Uuid> {
    let group_id = if let Some(id) = input.group_id {
        id
    } else {
        default_group(tx).await?
    };
    let group_exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM model_groups WHERE id=$1)")
            .bind(group_id)
            .fetch_one(&mut *tx)
            .await?;
    if !group_exists {
        return Err(AppError::bad_request("模型分组不存在"));
    }
    for route in input.routes.iter().flatten() {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM channels WHERE id=$1 AND deleted_at IS NULL)",
        )
        .bind(route.channel_id)
        .fetch_one(&mut *tx)
        .await?;
        if !exists {
            return Err(AppError::bad_request("路由引用的渠道不存在"));
        }
        if let Some(image) = &input.config.image_generation {
            let protocol: String = sqlx::query_scalar("SELECT protocol FROM channels WHERE id=$1")
                .bind(route.channel_id)
                .fetch_one(&mut *tx)
                .await?;
            if protocol != image.provider {
                return Err(AppError::bad_request("生图路由须绑定同供应商的原生渠道"));
            }
        }
    }
    Ok(group_id)
}
async fn project_models(state: &AppState, items: Vec<Value>, admin: bool) -> Result<Vec<Value>> {
    if admin {
        return Ok(items);
    }
    // Channel identities/configuration remain server-side. The user receives only
    // the availability projection plus public model/pricing information.
    let channels=sqlx::query_as::<_,Channel>("SELECT c.* FROM channels c WHERE c.enabled AND c.deleted_at IS NULL AND (c.cooldown_until IS NULL OR c.cooldown_until<=now()) AND (c.proxy_id IS NULL OR EXISTS(SELECT 1 FROM proxies p WHERE p.id=c.proxy_id AND p.enabled)) AND EXISTS(SELECT 1 FROM channel_keys k WHERE k.channel_id=c.id AND k.enabled AND k.revoked_at IS NULL AND (k.cooldown_until IS NULL OR k.cooldown_until<=now()))")
        .fetch_all(&state.pool).await?;
    let available: HashSet<_> = channels
        .into_iter()
        .filter(|c| crate::gateway::routing::schedule_open(&c.config, Utc::now()))
        .map(|c| c.id)
        .collect();
    let mut public = Vec::with_capacity(items.len());
    for item in items {
        let routes: Routes = decode(item["routes"].clone())?;
        let is_available = routes
            .iter()
            .flatten()
            .any(|r| r.weight > 0 && available.contains(&r.channel_id));
        let mut config = item["config"].clone();
        if let Some(obj) = config.as_object_mut() {
            obj.remove("upstream_client");
        }
        public.push(json!({"name":item["name"],"enabled":item["enabled"],"prices":item["prices"],"rate_ppm":item["rate_ppm"],"group_name":item["group_name"],"capabilities":item["capabilities"],"config":config,"available":is_available}));
    }
    Ok(public)
}
async fn model_item(state: &AppState, name: &str, admin: bool) -> Result<Value> {
    let item:Value=sqlx::query_scalar("SELECT to_jsonb(m)||jsonb_build_object('rate_ppm',g.rate_ppm,'group_name',g.name) FROM models m JOIN model_groups g ON g.id=m.group_id WHERE m.name=$1 AND ($2 OR m.enabled)")
        .bind(name).bind(admin).fetch_one(&state.pool).await?;
    project_models(state, vec![item], admin)
        .await?
        .pop()
        .ok_or_else(AppError::internal)
}
async fn models(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(page): Query<Page>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, false).await?;
    let admin = p.user.role == "admin" && !page.public_only.unwrap_or(false);
    let table = if admin { "models" } else { "listed_models" };
    let (limit, offset) = page.window()?;
    let filters = "m.name ILIKE $1 AND ($2::boolean IS NULL OR m.enabled=$2) AND ($3::uuid IS NULL OR m.group_id=$3)";
    let items:Vec<Value>=sqlx::query_scalar(&format!("SELECT to_jsonb(m)||jsonb_build_object('rate_ppm',g.rate_ppm,'group_name',g.name) FROM {table} m JOIN model_groups g ON g.id=m.group_id WHERE {filters} ORDER BY m.name LIMIT $4 OFFSET $5"))
        .bind(page.search()).bind(page.enabled).bind(page.group_id).bind(limit).bind(offset).fetch_all(&state.pool).await?;
    let total: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {table} m WHERE {filters}"))
        .bind(page.search())
        .bind(page.enabled)
        .bind(page.group_id)
        .fetch_one(&state.pool)
        .await?;
    Ok(Json(
        json!({"items":project_models(&state,items,admin).await?,"total":total}),
    ))
}
async fn model(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, false).await?;
    Ok(Json(
        json!({"item":model_item(&state,&name,p.user.role=="admin").await?}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MergeRoutes {
    source_name: String,
}

async fn merge_model_routes(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(name): Path<String>,
    Json(input): Json<MergeRoutes>,
) -> Result<Json<Value>> {
    let principal = auth::session(&state, &headers, true).await?;
    principal.require_admin()?;
    if name == input.source_name {
        return Err(AppError::bad_request("不能与自身合并"));
    }
    let mut tx = config_tx(&state).await?;
    let read = "SELECT * FROM models WHERE name=$1 FOR UPDATE";
    let mut target =
        ModelWrite::from_model(&sqlx::query_as(read).bind(&name).fetch_one(&mut *tx).await?)?;
    let source = ModelWrite::from_model(
        &sqlx::query_as(read)
            .bind(&input.source_name)
            .fetch_one(&mut *tx)
            .await?,
    )?;
    if !target.enabled || !target.config.listed || !source.enabled || !source.config.listed {
        return Err(AppError::conflict("只能合并仍启用且在目录展示的两个模型"));
    }
    let upstream_ids = |routes: &Routes| {
        routes
            .iter()
            .flatten()
            .map(|route| route.upstream_model.clone())
            .collect::<HashSet<_>>()
    };
    if source.routes.is_empty() || upstream_ids(&source.routes) != upstream_ids(&target.routes) {
        return Err(AppError::conflict("上游模型 ID 集合不同，请手动配置路由"));
    }
    for (tier, routes) in source.routes.iter().enumerate() {
        for route in routes {
            if let Some(existing) = target
                .routes
                .iter()
                .flatten()
                .find(|entry| entry.channel_id == route.channel_id)
            {
                if existing.upstream_model != route.upstream_model {
                    return Err(AppError::conflict("同一渠道的上游映射不同，请手动配置路由"));
                }
                continue;
            }
            target
                .routes
                .resize_with(target.routes.len().max(tier + 1), Vec::new);
            target.routes[tier].push(route.clone());
        }
    }
    target.routes.retain(|layer| !layer.is_empty());
    target.validate()?;
    validate_routes(&mut tx, &target).await?;
    sqlx::query("UPDATE models SET routes=$2,updated_at=now() WHERE name=$1")
        .bind(&name)
        .bind(json!(target.routes))
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE models SET config=config || '{\"listed\":false}'::jsonb,updated_at=now() WHERE name=$1")
        .bind(&input.source_name).execute(&mut *tx).await?;
    audit(
        &mut tx,
        principal.user.id,
        "model.merge_routes",
        &name,
        json!({"source_name":input.source_name}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"item":model_item(&state,&name,true).await?})))
}

async fn create_model(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut input): Json<ModelWrite>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    input.validate()?;
    let mut tx = config_tx(&state).await?;
    let group_id = validate_routes(&mut tx, &input).await?;
    sqlx::query("INSERT INTO models(name,group_id,enabled,prices,capabilities,routes,config) VALUES($1,$2,$3,$4,$5,$6,$7)")
        .bind(&input.name).bind(group_id).bind(input.enabled).bind(encode(&input.prices)?).bind(json!(input.capabilities)).bind(json!(input.routes)).bind(encode(&input.config)?).execute(&mut *tx).await?;
    audit(
        &mut tx,
        p.user.id,
        "model.create",
        &input.name,
        json!({"group_id":group_id,"prices":input.prices}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(
        json!({"item":model_item(&state,&input.name,true).await?}),
    ))
}
async fn update_model(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(name): Path<String>,
    Json(changes): Json<Value>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    let mut tx = config_tx(&state).await?;
    let current = sqlx::query_as::<_, Model>("SELECT * FROM models WHERE name=$1 FOR UPDATE")
        .bind(&name)
        .fetch_one(&mut *tx)
        .await?;
    let mut input: ModelWrite = patch(&ModelWrite::from_model(&current)?, changes)?;
    input.validate()?;
    if input.name != name {
        return Err(AppError::bad_request(
            "公开模型名是稳定标识，修改名称请新建模型",
        ));
    }
    let group_id = validate_routes(&mut tx, &input).await?;
    sqlx::query("UPDATE models SET group_id=$2,enabled=$3,prices=$4,capabilities=$5,routes=$6,config=$7,updated_at=now() WHERE name=$1")
        .bind(&name).bind(group_id).bind(input.enabled).bind(encode(&input.prices)?).bind(json!(input.capabilities)).bind(json!(input.routes)).bind(encode(&input.config)?).execute(&mut *tx).await?;
    audit(
        &mut tx,
        p.user.id,
        "model.update",
        &name,
        json!({"group_id":group_id,"prices":input.prices}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"item":model_item(&state,&name,true).await?})))
}
async fn delete_model(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    let mut tx = config_tx(&state).await?;
    let changed = sqlx::query("DELETE FROM models WHERE name=$1")
        .bind(&name)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if changed == 0 {
        return Err(AppError::not_found());
    }
    audit(&mut tx, p.user.id, "model.delete", &name, json!({})).await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProxyProbe {
    ok: bool,
    status_code: Option<u16>,
    latency_ms: u64,
    at: DateTime<Utc>,
    error_code: Option<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProxyConfig {
    kind: String,
    host: String,
    port: u16,
    username: String,
    note: String,
    #[serde(default)]
    last_test: Option<ProxyProbe>,
}
#[derive(sqlx::FromRow)]
struct ProxyRow {
    id: Uuid,
    name: String,
    url_cipher: String,
    enabled: bool,
    config: Value,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProxyWrite {
    name: String,
    kind: String,
    host: String,
    port: u16,
    #[serde(default)]
    username: String,
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    note: String,
    #[serde(default = "yes")]
    enabled: bool,
}
impl ProxyWrite {
    fn validate(&mut self) -> Result<()> {
        self.name = self.name.trim().into();
        self.host = self.host.trim().into();
        valid_text(&self.name, 100, true, "代理名称")?;
        valid_text(&self.note, 4000, false, "代理备注")?;
        valid_text(&self.username, 200, false, "代理用户名")?;
        if !matches!(self.kind.as_str(), "http" | "socks5")
            || self.port == 0
            || self.host.len() > 253
            || self.host.is_empty()
            || self
                .host
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || "/?#@\\".contains(c))
            || url::Host::parse(&self.host).is_err()
        {
            return Err(AppError::bad_request(
                "代理类型须为 http/socks5，主机和 1–65535 端口必须有效",
            ));
        }
        if self
            .password
            .as_ref()
            .is_some_and(|s| s.len() > 4096 || s.chars().any(char::is_control))
            || self.username.chars().any(char::is_control)
        {
            return Err(AppError::bad_request("代理凭据包含无效字符或超过长度限制"));
        }
        if self.username.is_empty() && self.password.as_ref().is_some_and(|s| !s.is_empty()) {
            return Err(AppError::bad_request("设置代理密码时必须提供用户名"));
        }
        Ok(())
    }
    fn from_row(row: &ProxyRow) -> Result<Self> {
        let config: ProxyConfig = decode(row.config.clone())?;
        Ok(Self {
            name: row.name.clone(),
            kind: config.kind,
            host: config.host,
            port: config.port,
            username: config.username,
            password: None,
            note: config.note,
            enabled: row.enabled,
        })
    }
    fn config(&self) -> ProxyConfig {
        ProxyConfig {
            kind: self.kind.clone(),
            host: self.host.clone(),
            port: self.port,
            username: self.username.clone(),
            note: self.note.clone(),
            last_test: None,
        }
    }
    fn url(&self, retained_password: Option<&str>) -> Result<url::Url> {
        let scheme = if self.kind == "socks5" {
            "socks5h"
        } else {
            "http"
        };
        let mut url = url::Url::parse(&format!("{scheme}://proxy.invalid"))
            .map_err(|_| AppError::internal())?;
        url.set_host(Some(&self.host))
            .map_err(|_| AppError::bad_request("代理主机无效"))?;
        url.set_port(Some(self.port))
            .map_err(|_| AppError::bad_request("代理端口无效"))?;
        url.set_username(&self.username.replace('%', "%25"))
            .map_err(|_| AppError::bad_request("代理用户名无效"))?;
        let password = if self.username.is_empty() {
            None
        } else {
            self.password
                .as_deref()
                .or(retained_password)
                .filter(|s| !s.is_empty())
        };
        let encoded_password = password.map(|value| value.replace('%', "%25"));
        url.set_password(encoded_password.as_deref())
            .map_err(|_| AppError::bad_request("代理密码无效"))?;
        Ok(url)
    }
}
fn decode_url_component(value: &str) -> Result<String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err(AppError::internal());
            }
            let hi = (bytes[index + 1] as char)
                .to_digit(16)
                .ok_or_else(AppError::internal)?;
            let lo = (bytes[index + 2] as char)
                .to_digit(16)
                .ok_or_else(AppError::internal)?;
            decoded.push((hi * 16 + lo) as u8);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).map_err(|_| AppError::internal())
}
fn proxy_display(url: &url::Url) -> Result<String> {
    let mut display = url.clone();
    display.set_username("").map_err(|_| AppError::internal())?;
    display
        .set_password(None)
        .map_err(|_| AppError::internal())?;
    Ok(display.to_string())
}
async fn proxy_item(pool: &sqlx::PgPool, id: Uuid) -> Result<Value> {
    Ok(sqlx::query_scalar("SELECT (to_jsonb(p)-'url_cipher') || jsonb_build_object('channels',COALESCE((SELECT jsonb_agg(jsonb_build_object('id',c.id,'name',c.name) ORDER BY c.name,c.id) FROM channels c WHERE c.proxy_id=p.id AND c.deleted_at IS NULL),'[]'::jsonb)) FROM proxies p WHERE p.id=$1")
        .bind(id).fetch_one(pool).await?)
}
async fn proxies(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(page): Query<Page>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, false)
        .await?
        .require_admin()?;
    let (limit, offset) = page.window()?;
    let items:Vec<Value>=sqlx::query_scalar("SELECT (to_jsonb(p)-'url_cipher') || jsonb_build_object('channels',COALESCE((SELECT jsonb_agg(jsonb_build_object('id',c.id,'name',c.name) ORDER BY c.name,c.id) FROM channels c WHERE c.proxy_id=p.id AND c.deleted_at IS NULL),'[]'::jsonb)) FROM proxies p WHERE (name ILIKE $1 OR config->>'host' ILIKE $1) AND ($2::boolean IS NULL OR enabled=$2) ORDER BY created_at DESC,id LIMIT $3 OFFSET $4")
        .bind(page.search()).bind(page.enabled).bind(limit).bind(offset).fetch_all(&state.pool).await?;
    let total:i64=sqlx::query_scalar("SELECT count(*) FROM proxies WHERE (name ILIKE $1 OR config->>'host' ILIKE $1) AND ($2::boolean IS NULL OR enabled=$2)")
        .bind(page.search()).bind(page.enabled).fetch_one(&state.pool).await?;
    Ok(Json(json!({"items":items,"total":total})))
}
async fn proxy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, false)
        .await?
        .require_admin()?;
    Ok(Json(json!({"item":proxy_item(&state.pool,id).await?})))
}
async fn create_proxy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut input): Json<ProxyWrite>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    input.validate()?;
    let url = input.url(None)?;
    let display = proxy_display(&url)?;
    let id = Uuid::new_v4();
    let cipher = state.crypto.seal(url.as_str(), &format!("proxy:{id}"))?;
    let mut tx = config_tx(&state).await?;
    sqlx::query("INSERT INTO proxies(id,name,url_cipher,display_url,enabled,config) VALUES($1,$2,$3,$4,$5,$6)")
        .bind(id).bind(&input.name).bind(cipher).bind(display).bind(input.enabled).bind(encode(&input.config())?).execute(&mut *tx).await?;
    audit(
        &mut tx,
        p.user.id,
        "proxy.create",
        id,
        json!({"kind":input.kind}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"item":proxy_item(&state.pool,id).await?})))
}
async fn update_proxy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(changes): Json<Value>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    let mut tx = config_tx(&state).await?;
    let row = sqlx::query_as::<_, ProxyRow>("SELECT * FROM proxies WHERE id=$1 FOR UPDATE")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    let mut input: ProxyWrite = patch(&ProxyWrite::from_row(&row)?, changes)?;
    input.validate()?;
    let secret = state.crypto.open(&row.url_cipher, &format!("proxy:{id}"))?;
    let old_url = url::Url::parse(&secret).map_err(|_| AppError::internal())?;
    let previous_password = old_url.password().map(decode_url_component).transpose()?;
    let url = input.url(previous_password.as_deref())?;
    let cipher = state.crypto.seal(url.as_str(), &format!("proxy:{id}"))?;
    sqlx::query(
        "UPDATE proxies SET name=$2,url_cipher=$3,display_url=$4,enabled=$5,config=$6 WHERE id=$1",
    )
    .bind(row.id)
    .bind(&input.name)
    .bind(cipher)
    .bind(proxy_display(&url)?)
    .bind(input.enabled)
    .bind(encode(&input.config())?)
    .execute(&mut *tx)
    .await?;
    audit(
        &mut tx,
        p.user.id,
        "proxy.update",
        id,
        json!({"enabled":input.enabled}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"item":proxy_item(&state.pool,id).await?})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProxyDelete {
    #[serde(default)]
    detach: bool,
}
async fn delete_proxy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Query(input): Query<ProxyDelete>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    let mut tx = config_tx(&state).await?;
    let _: Uuid = sqlx::query_scalar("SELECT id FROM proxies WHERE id=$1 FOR UPDATE")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM channels WHERE proxy_id=$1 AND deleted_at IS NULL",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if count > 0 && !input.detach {
        return Err(AppError::conflict(
            "代理仍被渠道引用；明确确认改为直连后，使用 detach=true 删除",
        ));
    }
    sqlx::query("UPDATE channels SET proxy_id=NULL,updated_at=now() WHERE proxy_id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM proxies WHERE id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit(
        &mut tx,
        p.user.id,
        "proxy.delete",
        id,
        json!({"detached_channels":count}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true,"detached_channels":count})))
}
async fn test_proxy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    p.require_admin()?;
    let _permit = PROBE_SLOTS.try_acquire().map_err(|_| probe_busy())?;
    let row = sqlx::query_as::<_, ProxyRow>("SELECT * FROM proxies WHERE id=$1")
        .bind(id)
        .fetch_one(&state.pool)
        .await?;
    let started = Instant::now();
    let probe = ChannelWrite {
        name: "proxy connectivity probe".into(),
        protocol: "openai".into(),
        base_url: "https://example.com".into(),
        enabled: true,
        proxy_id: Some(id),
        config: ChannelConfig::default(),
        keys: vec![],
    }
    .as_channel(Uuid::new_v4())?;
    let response = tokio::time::timeout(Duration::from_secs(20), async {
        let client = crate::gateway::routing::channel_client(&state, &probe).await?;
        client
            .head("https://example.com")
            .send()
            .await
            .map(|r| r.status().as_u16())
            .map_err(|_| {
                AppError::new(
                    StatusCode::BAD_GATEWAY,
                    "proxy_test_failed",
                    "代理连接测试失败",
                )
            })
    })
    .await
    .map_err(|_| {
        AppError::new(
            StatusCode::GATEWAY_TIMEOUT,
            "proxy_test_timeout",
            "代理测试超时",
        )
    })
    .and_then(|r| r);
    let ok = response
        .as_ref()
        .is_ok_and(|status| (200..400).contains(status));
    let result = ProxyProbe {
        ok,
        status_code: response.as_ref().ok().copied(),
        latency_ms: started.elapsed().as_millis().min(u64::MAX as u128) as u64,
        at: Utc::now(),
        error_code: response
            .as_ref()
            .err()
            .map(|e| e.code.to_owned())
            .or_else(|| (!ok).then(|| "proxy_http_error".into())),
    };
    let mut tx = config_tx(&state).await?;
    let current = sqlx::query_as::<_, ProxyRow>("SELECT * FROM proxies WHERE id=$1 FOR UPDATE")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    if row.url_cipher != current.url_cipher || row.enabled != current.enabled {
        return Err(AppError::conflict("测试期间代理配置已改变，请重新测试"));
    }
    let mut config: ProxyConfig = decode(current.config)?;
    config.last_test = Some(result.clone());
    sqlx::query("UPDATE proxies SET config=$2 WHERE id=$1")
        .bind(id)
        .bind(encode(&config)?)
        .execute(&mut *tx)
        .await?;
    audit(&mut tx, p.user.id, "proxy.test", id, encode(&result)?).await?;
    tx.commit().await?;
    // A completed diagnostic can report ok=false; never present a simulated latency.
    Ok(Json(json!({"item":result})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_policy_rejects_ambiguous_patterns_and_invalid_networks() {
        let mut input:KeyWrite=decode(json!({"name":"test","model_patterns":["gpt-*"],"allowed_ips":["127.0.0.1","10.0.0.0/8","::1"],"quota_micros":0})).unwrap();
        assert!(input.validate().is_ok());
        input.model_patterns = vec!["gpt-*preview".into()];
        assert!(input.validate().is_err());
        input.model_patterns = vec!["*".into()];
        input.allowed_ips = vec!["10.0.0.0/33".into()];
        assert!(input.validate().is_err());
        input.allowed_ips.clear();
        input.quota_micros = Some(-1);
        assert!(input.validate().is_err());
    }

    #[test]
    fn channels_reject_duplicate_available_models_and_invalid_timeouts() {
        let mut config: ChannelConfig =
            decode(json!({"available_models":["upstream-a","upstream-a"]})).unwrap();
        assert!(config.validate().is_err());
        config.available_models = vec!["upstream-a".into(), "upstream-b".into()];
        config.ttfb_seconds = Some(60);
        config.total_seconds = Some(15);
        assert!(config.validate().is_err());
        config.total_seconds = Some(600);
        config.schedule.enabled = true;
        config.schedule.from = "25:00".into();
        assert!(config.validate().is_err());
        config.schedule.from = "22:00".into();
        config.schedule.to = "06:00".into();
        assert!(config.validate().is_ok());
        config.schedule.timezone = "not-a-timezone".into();
        assert!(config.validate().is_err());
        assert!(decode::<ChannelConfig>(json!({"concurency":5})).is_err());
        assert!(decode::<ChannelConfig>(json!({"weight":100})).is_err());
        assert!(decode::<ChannelConfig>(json!({"enabled_models":["a"]})).is_err());
        assert!(decode::<ChannelConfig>(json!({"model_map":{"a":"b"}})).is_err());
    }

    #[test]
    fn patch_preserves_policy_and_rejects_hidden_money_or_secret_fields() {
        let current: KeyWrite =
            decode(json!({"name":"before","quota_micros":100,"allowed_ips":["192.0.2.0/24"]}))
                .unwrap();
        let updated: KeyWrite = patch(&current, json!({"name":"after","expires_at":null})).unwrap();
        assert_eq!(updated.quota_micros, Some(100));
        assert_eq!(updated.allowed_ips, current.allowed_ips);
        assert!(patch::<KeyWrite>(&current, json!({"used_micros":0})).is_err());
        assert!(patch::<KeyWrite>(&current, json!({"key_hash":"injected"})).is_err());
    }

    #[test]
    fn model_routes_cannot_be_ambiguous_or_all_zero_weight() {
        let channel = Uuid::new_v4();
        let mut input:ModelWrite=decode(json!({"name":"public","prices":{"input":1,"output":1,"cache_read":0,"cache_write":0},"routes":[[{"channel_id":channel,"weight":0,"upstream_model":"native"}]]})).unwrap();
        assert!(input.validate().is_err());
        input.routes[0][0].weight = 100;
        assert!(input.validate().is_ok());
        input.routes.push(input.routes[0].clone());
        assert!(input.validate().is_err());
        input.routes.pop();
        input.prices.input = -1;
        assert!(input.validate().is_err());
    }

    #[test]
    fn upstream_url_cannot_smuggle_credentials_or_queries() {
        let mut input:ChannelWrite=decode(json!({"name":"channel","protocol":"openai","base_url":"https://example.com/v1","config":{"available_models":["model"]},"keys":["test-upstream-key"]})).unwrap();
        assert!(input.validate().is_ok());
        for url in [
            "file:///etc/passwd",
            "https://secret@example.com",
            "https://example.com?api_key=secret",
            "https://example.com/#secret",
        ] {
            input.base_url = url.into();
            assert!(input.validate().is_err());
        }
    }

    #[test]
    fn proxy_credentials_survive_updates_without_leaking_into_display() {
        let mut input:ProxyWrite=decode(json!({"name":"proxy","kind":"http","host":"proxy.example","port":8080,"username":"test-user","password":"fixture+%:@/pass"})).unwrap();
        input.validate().unwrap();
        let old = input.url(None).unwrap();
        let retained = decode_url_component(old.password().unwrap()).unwrap();
        assert_eq!(retained, "fixture+%:@/pass");
        input.password = None;
        input.kind = "socks5".into();
        let updated = input.url(Some(&retained)).unwrap();
        assert_eq!(
            decode_url_component(updated.password().unwrap()).unwrap(),
            retained
        );
        let display = proxy_display(&updated).unwrap();
        assert!(!display.contains("fixture"));
        assert!(!display.contains("test-user"));
        input.password = Some(String::new());
        assert!(input.url(Some(&retained)).unwrap().password().is_none());
        input.host = "proxy.example/path".into();
        assert!(input.validate().is_err());
    }
}
