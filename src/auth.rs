use crate::{
    crypto,
    error::{AppError, Result},
    models::User,
    state::AppState,
};
use axum::{
    Json, Router,
    extract::{ConnectInfo, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    routing::{get, post},
};
use chrono::{Duration as ChronoDuration, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub struct Principal {
    pub user: User,
    pub csrf_token: String,
}
impl Principal {
    pub fn require_admin(&self) -> Result<()> {
        if self.user.role != "admin" {
            return Err(AppError::forbidden());
        }
        Ok(())
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/auth/login", post(login))
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/register", post(register))
        .route("/api/auth/me", get(me))
        .route("/api/auth/password", post(change_password))
}

pub fn validate_email(email: &str) -> Result<String> {
    let normalized = email.trim().to_ascii_lowercase();
    if normalized.len() > 254
        || normalized.contains(char::is_whitespace)
        || !normalized
            .split_once('@')
            .is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !b.contains('@'))
    {
        return Err(AppError::bad_request("邮箱格式无效"));
    }
    Ok(normalized)
}

fn raw_session(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .filter_map(|part| part.trim().split_once('='))
        .find_map(|(key, value)| (key == "relay_session" && value.len() <= 128).then_some(value))
}

fn forwarded_scheme(headers: &HeaderMap) -> Option<&'static str> {
    if let Some(proto) = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .map(str::trim)
    {
        if proto.eq_ignore_ascii_case("https") {
            return Some("https");
        }
        if proto.eq_ignore_ascii_case("http") {
            return Some("http");
        }
    }
    if let Some(scheme) = headers
        .get("cf-visitor")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| serde_json::from_str::<Value>(v).ok())
        .and_then(|v| v.get("scheme").and_then(Value::as_str).map(str::to_string))
    {
        if scheme.eq_ignore_ascii_case("https") {
            return Some("https");
        }
        if scheme.eq_ignore_ascii_case("http") {
            return Some("http");
        }
    }
    if let Some(forwarded) = headers.get("forwarded").and_then(|v| v.to_str().ok()) {
        for part in forwarded.split(',').next().unwrap_or("").split(';') {
            let Some((k, v)) = part.trim().split_once('=') else {
                continue;
            };
            if k.trim().eq_ignore_ascii_case("proto") {
                let val = v.trim().trim_matches('"');
                if val.eq_ignore_ascii_case("https") {
                    return Some("https");
                }
                if val.eq_ignore_ascii_case("http") {
                    return Some("http");
                }
            }
        }
    }
    None
}

fn request_is_https(state: &AppState, headers: &HeaderMap) -> bool {
    if let Some(scheme) = forwarded_scheme(headers) {
        return scheme == "https";
    }
    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok())
        && let Ok(parsed) = url::Url::parse(origin.trim())
    {
        return parsed.scheme() == "https";
    }
    state.config.secure_cookies
}

fn normalized_origin(scheme: &str, authority: &str) -> Option<String> {
    let authority = authority.trim();
    if authority.is_empty()
        || authority.contains('/')
        || authority.contains('@')
        || authority.contains('?')
        || authority.contains('#')
    {
        return None;
    }
    let parsed = url::Url::parse(&format!("{scheme}://{authority}")).ok()?;
    (matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some())
        .then(|| parsed.origin().ascii_serialization())
}

fn forwarded_hosts(headers: &HeaderMap) -> Vec<String> {
    let mut hosts = Vec::new();
    if let Some(xfh) = headers
        .get("x-forwarded-host")
        .and_then(|v| v.to_str().ok())
    {
        for part in xfh.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            hosts.push(part.to_string());
        }
    }
    if let Some(forwarded) = headers.get("forwarded").and_then(|v| v.to_str().ok()) {
        for part in forwarded.split(',').next().unwrap_or("").split(';') {
            let Some((k, v)) = part.trim().split_once('=') else {
                continue;
            };
            if k.trim().eq_ignore_ascii_case("host") {
                let val = v.trim().trim_matches('"');
                if !val.is_empty() {
                    hosts.push(val.to_string());
                }
            }
        }
    }
    if let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) {
        hosts.push(host.to_string());
    }
    hosts
}

fn has_proxy_headers(headers: &HeaderMap) -> bool {
    [
        "cf-visitor",
        "cf-ray",
        "x-forwarded-proto",
        "x-forwarded-host",
        "forwarded",
    ]
    .iter()
    .any(|name| headers.contains_key(*name))
}

fn same_origin_fetch(headers: &HeaderMap, parsed_origin: &str) -> bool {
    let sec_fetch = headers
        .get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
        .map(str::trim);
    if !sec_fetch.is_some_and(|v| v.eq_ignore_ascii_case("same-origin")) {
        return false;
    }
    if let Some(referer) = headers.get(header::REFERER).and_then(|v| v.to_str().ok()) {
        let Ok(url) = url::Url::parse(referer.trim()) else {
            return false;
        };
        if url.origin().ascii_serialization() != parsed_origin {
            return false;
        }
    }
    true
}

fn validate_origin(state: &AppState, headers: &HeaderMap) -> Result<()> {
    let Some(origin_header) = headers.get(header::ORIGIN) else {
        return Ok(());
    };
    let raw_origin = origin_header
        .to_str()
        .map_err(|_| AppError::forbidden())?
        .trim();
    let parsed_origin = url::Url::parse(raw_origin)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
        .map(|u| u.origin().ascii_serialization())
        .ok_or_else(AppError::forbidden)?;
    if parsed_origin == state.config.public_origin
        || state
            .config
            .allowed_origins
            .iter()
            .any(|allowed| allowed == &parsed_origin)
    {
        return Ok(());
    }
    // Support reverse proxies / Cloudflare Tunnels where the browser accesses the app
    // over a public HTTPS tunnel domain while APP_PUBLIC_ORIGIN still points at localhost.
    // Same-origin requests carry matching Host / X-Forwarded-Host / Forwarded host and scheme.
    let scheme = if request_is_https(state, headers) {
        "https"
    } else {
        "http"
    };
    for authority in forwarded_hosts(headers) {
        if normalized_origin(scheme, &authority).as_deref() == Some(parsed_origin.as_str()) {
            return Ok(());
        }
    }
    // Cloudflare Tunnels configured with httpHostHeader rewrite Host to localhost/IP.
    // Browsers enforce Sec-Fetch-Site: same-origin (a forbidden header) only for same-origin
    // fetches, never for cross-site requests.
    if has_proxy_headers(headers) && same_origin_fetch(headers, &parsed_origin) {
        return Ok(());
    }
    Err(AppError::forbidden())
}

pub async fn session(
    state: &AppState,
    headers: &HeaderMap,
    csrf_required: bool,
) -> Result<Principal> {
    let raw = raw_session(headers).ok_or_else(AppError::unauthorized)?;
    let user = sqlx::query_as::<_, User>("SELECT u.* FROM users u JOIN sessions s ON u.id=s.user_id WHERE s.token_hash=$1 AND s.expires_at>now() AND u.enabled")
        .bind(crypto::digest(raw)).fetch_optional(&state.pool).await?.ok_or_else(AppError::unauthorized)?;
    if csrf_required {
        validate_origin(state, headers)?;
        let csrf = headers
            .get("x-csrf-token")
            .and_then(|h| h.to_str().ok())
            .unwrap_or("");
        if csrf.len() > 128 || !state.crypto.verify_csrf(raw, csrf) {
            return Err(AppError::forbidden());
        }
    }
    Ok(Principal {
        user,
        csrf_token: state.crypto.csrf(raw)?,
    })
}

async fn throttle_login(state: &AppState, ip: &str, email: &str) -> Result<()> {
    let mut attempts = state.login_attempts.lock().await;
    let now = Instant::now();
    attempts.retain(|_, (at, _)| now.duration_since(*at) < Duration::from_secs(60));
    if attempts.len() > 10_000 {
        return Err(AppError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "登录请求过多，请稍后重试",
        ));
    }
    for (key, limit) in [(format!("ip:{ip}"), 30), (format!("email:{email}"), 10)] {
        let count = attempts.entry(key).or_insert((now, 0));
        count.1 += 1;
        if count.1 > limit {
            return Err(AppError::new(
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                "登录请求过多，请稍后重试",
            ));
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Login {
    email: String,
    password: String,
}

async fn login(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(input): Json<Login>,
) -> Result<(HeaderMap, Json<Value>)> {
    validate_origin(&state, &headers)?;
    let email = validate_email(&input.email)?;
    throttle_login(&state, &peer.ip().to_string(), &email).await?;
    let user = sqlx::query_as::<_, User>("SELECT * FROM users WHERE email=$1")
        .bind(&email)
        .fetch_optional(&state.pool)
        .await?;
    let encoded = user
        .as_ref()
        .map(|u| u.password_hash.clone())
        .unwrap_or_else(|| state.dummy_password_hash.clone());
    let permit = state
        .password_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| AppError::new(StatusCode::TOO_MANY_REQUESTS, "busy", "请稍后重试"))?;
    let valid = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        crypto::verify_password(&input.password, &encoded)
    })
    .await
    .map_err(|_| AppError::internal())?;
    let user = user
        .filter(|u| u.enabled && valid)
        .ok_or_else(AppError::unauthorized)?;
    let raw = crypto::token("ss_");
    sqlx::query("INSERT INTO sessions(token_hash,user_id,expires_at) VALUES($1,$2,$3)")
        .bind(crypto::digest(&raw))
        .bind(user.id)
        .bind(Utc::now() + ChronoDuration::hours(12))
        .execute(&state.pool)
        .await?;
    let csrf = state.crypto.csrf(&raw)?;
    let mut out = HeaderMap::new();
    out.insert(header::SET_COOKIE, cookie(&state, &headers, &raw, false)?);
    Ok((out, Json(json!({"user":user,"csrf_token":csrf}))))
}

fn cookie(state: &AppState, headers: &HeaderMap, token: &str, clear: bool) -> Result<HeaderValue> {
    let secure = if request_is_https(state, headers) {
        "; Secure"
    } else {
        ""
    };
    let age = if clear { 0 } else { 43200 };
    HeaderValue::from_str(&format!(
        "relay_session={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={age}{secure}"
    ))
    .map_err(|_| AppError::internal())
}

async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<(HeaderMap, Json<Value>)> {
    session(&state, &headers, true).await?;
    let raw = raw_session(&headers).ok_or_else(AppError::unauthorized)?;
    sqlx::query("DELETE FROM sessions WHERE token_hash=$1")
        .bind(crypto::digest(raw))
        .execute(&state.pool)
        .await?;
    let mut out = HeaderMap::new();
    out.insert(header::SET_COOKIE, cookie(&state, &headers, "", true)?);
    Ok((out, Json(json!({"ok":true}))))
}

async fn me(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Value>> {
    let p = session(&state, &headers, false).await?;
    Ok(Json(json!({"user":p.user,"csrf_token":p.csrf_token})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Registration {
    email: String,
    name: String,
    password: String,
}

async fn register(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(input): Json<Registration>,
) -> Result<Json<Value>> {
    validate_origin(&state, &headers)?;
    let email = validate_email(&input.email)?;
    throttle_login(&state, &peer.ip().to_string(), &email).await?;
    let settings: Option<Value> = sqlx::query_scalar("SELECT value FROM settings WHERE key='site'")
        .fetch_optional(&state.pool)
        .await?;
    let settings = settings.unwrap_or_else(|| json!({}));
    if settings["registration"].as_bool() != Some(true) {
        return Err(AppError::new(
            StatusCode::FORBIDDEN,
            "registration_disabled",
            "当前未开放注册",
        ));
    }
    if let Some(suffixes) = settings["email_domains"].as_array()
        && !suffixes.is_empty()
        && !suffixes
            .iter()
            .any(|v| v.as_str() == email.split_once('@').map(|(_, domain)| domain))
    {
        return Err(AppError::bad_request("不支持此邮箱域名"));
    }
    if input.name.trim().is_empty() || input.name.len() > 100 {
        return Err(AppError::bad_request("姓名长度必须为 1–100 字节"));
    }
    let permit = state
        .password_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| AppError::new(StatusCode::TOO_MANY_REQUESTS, "busy", "请稍后重试"))?;
    let hash = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        crypto::hash_password(&input.password)
    })
    .await
    .map_err(|_| AppError::internal())??;
    let gift = settings["default_balance_micros"].as_i64().unwrap_or(0);
    let concurrency = settings["default_concurrency"].as_i64().unwrap_or(6) as i32;
    let notify_below = settings["default_notify_below_micros"]
        .as_i64()
        .unwrap_or(5_000_000);
    let mut tx = state.pool.begin().await?;
    let user=sqlx::query_as::<_,User>("INSERT INTO users(id,email,name,password_hash,role,balance_micros,concurrency,notify_below_micros) VALUES($1,$2,$3,$4,'user',$5,$6,$7) RETURNING *").bind(Uuid::new_v4()).bind(email).bind(input.name.trim()).bind(hash).bind(gift).bind(concurrency).bind(notify_below).fetch_one(&mut *tx).await?;
    if gift > 0 {
        sqlx::query("INSERT INTO ledger(user_id,operation_id,kind,amount_micros,balance_after_micros,note) VALUES($1,$2,'adjustment',$3,$3,'新用户初始余额')")
            .bind(user.id).bind(Uuid::new_v4()).bind(gift).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(Json(json!({"user":user})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PasswordChange {
    current_password: String,
    new_password: String,
}

async fn change_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<PasswordChange>,
) -> Result<(HeaderMap, Json<Value>)> {
    let p = session(&state, &headers, true).await?;
    let permit = state
        .password_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| AppError::new(StatusCode::TOO_MANY_REQUESTS, "busy", "请稍后重试"))?;
    let old = p.user.password_hash;
    let new = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        if !crypto::verify_password(&input.current_password, &old) {
            return Err(AppError::unauthorized());
        }
        crypto::hash_password(&input.new_password)
    })
    .await
    .map_err(|_| AppError::internal())??;
    let mut tx = state.pool.begin().await?;
    sqlx::query("UPDATE users SET password_hash=$1,updated_at=now() WHERE id=$2")
        .bind(new)
        .bind(p.user.id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM sessions WHERE user_id=$1")
        .bind(p.user.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    let mut out = HeaderMap::new();
    out.insert(header::SET_COOKIE, cookie(&state, &headers, "", true)?);
    Ok((out, Json(json!({"ok":true}))))
}
