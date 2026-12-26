use crate::{
    error::{AppError, Result},
    models::{Channel, Routes},
    state::AppState,
};
use axum::http::StatusCode;
use chrono::{DateTime, Datelike, Duration, Timelike, Utc};
use rand::{
    Rng,
    distributions::{Distribution, WeightedIndex},
};
use serde_json::Value;
use sqlx::FromRow;
use std::{
    collections::{HashMap, HashSet},
    net::{IpAddr, SocketAddr},
    time::Duration as StdDuration,
};
use uuid::Uuid;

pub fn endpoint(base: &str, path: &str) -> Result<url::Url> {
    let base = base.trim_end_matches('/');
    let suffix = if base.ends_with("/v1") && path.starts_with("/v1/") {
        &path[3..]
    } else if base.ends_with("/v1beta") && path.starts_with("/v1beta/") {
        &path[7..]
    } else {
        path
    };
    let url = url::Url::parse(&format!("{base}{suffix}"))
        .map_err(|_| AppError::bad_request("上游地址无效"))?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(AppError::bad_request("上游必须是无内嵌凭据的 HTTP(S) 地址"));
    }
    Ok(url)
}

pub(crate) fn gemini_model_id(name: &str) -> Result<&str> {
    let id = name.strip_prefix("models/").unwrap_or(name);
    if id.is_empty()
        || id.len() > 200
        || matches!(id, "." | "..")
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
    {
        return Err(AppError::bad_request(
            "Gemini 上游模型须为单个模型 ID 或 models/ID，不得包含方法、查询或其他路径",
        ));
    }
    Ok(id)
}

pub(crate) fn gemini_models_url(base: &str) -> Result<url::Url> {
    let mut url = endpoint(base, "")?;
    if url.query().is_some() || url.fragment().is_some() {
        return Err(AppError::bad_request("Gemini 上游地址不得包含查询或片段"));
    }
    let version = |part: &str| matches!(part, "v1" | "v1beta" | "v1alpha");
    let segments: Vec<_> = url.path().trim_end_matches('/').split('/').collect();
    let collection = matches!(segments.as_slice(), [.., ver, "models"] if version(ver));
    if segments.windows(2).any(|pair| {
        version(pair[0]) && matches!(pair[1], "openai" | "tunedModels" | "chat" | "responses")
    }) || segments
        .windows(3)
        .any(|parts| version(parts[0]) && parts[1] == "models")
        || segments.last().is_some_and(|last| last.contains(':'))
        || (segments.last() == Some(&"models") && !collection)
    {
        return Err(AppError::bad_request(
            "Gemini Base URL 须为站点根、反代前缀、API 版本或带版本的模型列表地址，不是单模型、生成或 OpenAI 兼容端点",
        ));
    }
    if !collection {
        let has_version = segments.last().is_some_and(|last| version(last));
        let mut path = url.path_segments_mut().map_err(|_| AppError::internal())?;
        path.pop_if_empty();
        if !has_version {
            path.push("v1beta");
        }
        path.push("models");
    }
    Ok(url)
}

pub(crate) fn gemini_generation_url(base: &str, model: &str, stream: bool) -> Result<url::Url> {
    let id = gemini_model_id(model)?;
    let mut url = gemini_models_url(base)?;
    let method = if stream {
        "streamGenerateContent"
    } else {
        "generateContent"
    };
    url.path_segments_mut()
        .map_err(|_| AppError::internal())?
        .pop_if_empty()
        .push(&format!("{id}:{method}"));
    if stream {
        url.query_pairs_mut().append_pair("alt", "sse");
    }
    Ok(url)
}

pub(crate) fn gemini_auth(
    request: reqwest::RequestBuilder,
    secret: &str,
) -> Result<reqwest::RequestBuilder> {
    let mut value = reqwest::header::HeaderValue::from_str(secret)
        .map_err(|_| AppError::bad_request("Gemini 渠道密钥格式无效"))?;
    value.set_sensitive(true);
    Ok(request.header("x-goog-api-key", value))
}

pub(crate) fn upstream_client_user_agent(preset: &str) -> Option<String> {
    crate::upstream_clients::user_agent(preset).ok()
}

pub(crate) fn model_list_request(
    client: &reqwest::Client,
    channel: &Channel,
    secret: &str,
    gemini_page_size: u16,
) -> Result<reqwest::RequestBuilder> {
    let mut request = if channel.protocol == "gemini" {
        gemini_auth(
            client
                .get(gemini_models_url(&channel.base_url)?)
                .query(&[("pageSize", gemini_page_size)]),
            secret,
        )?
    } else {
        let request = client.get(endpoint(&channel.base_url, "/v1/models")?);
        if channel.protocol == "anthropic" {
            request
                .header("x-api-key", secret)
                .header("anthropic-version", "2023-06-01")
        } else {
            request.bearer_auth(secret)
        }
    };
    if let Some(ua) = channel
        .config
        .get("upstream_client")
        .and_then(Value::as_str)
        .and_then(upstream_client_user_agent)
    {
        request = request.header(reqwest::header::USER_AGENT, ua);
    }
    Ok(request)
}

fn private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let o = ip.octets();
            ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_broadcast()
                || ip.is_documentation()
                || ip.is_unspecified()
                || ip.is_multicast()
                || o[0] == 0
                || o[0] >= 240
                || (o[0] == 100 && (64..=127).contains(&o[1]))
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
        }
        IpAddr::V6(ip) => {
            ip.to_ipv4_mapped().is_some_and(|v| private_ip(v.into()))
                || ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
                || ip.is_multicast()
        }
    }
}

async fn resolve_upstream(state: &AppState, url: &url::Url) -> Result<Vec<SocketAddr>> {
    let host = url
        .host_str()
        .ok_or_else(|| AppError::bad_request("上游地址缺少主机"))?;
    let port = url
        .port_or_known_default()
        .ok_or_else(|| AppError::bad_request("上游端口无效"))?;
    let addresses = tokio::time::timeout(
        StdDuration::from_secs(5),
        tokio::net::lookup_host((host, port)),
    )
    .await
    .map_err(|_| AppError::new(StatusCode::BAD_GATEWAY, "dns_failed", "上游域名解析超时"))?
    .map_err(|_| AppError::new(StatusCode::BAD_GATEWAY, "dns_failed", "上游域名解析失败"))?
    .collect::<Vec<_>>();
    if addresses.is_empty() {
        return Err(AppError::new(
            StatusCode::BAD_GATEWAY,
            "dns_failed",
            "上游没有可用地址",
        ));
    }
    if !state.config.allow_private_upstreams && addresses.iter().any(|a| private_ip(a.ip())) {
        return Err(AppError::bad_request(
            "当前未允许访问内网或特殊用途上游地址",
        ));
    }
    Ok(addresses)
}
pub async fn validate_upstream(state: &AppState, url: &url::Url) -> Result<()> {
    resolve_upstream(state, url).await.map(|_| ())
}

pub async fn channel_client(state: &AppState, channel: &Channel) -> Result<reqwest::Client> {
    let url = endpoint(&channel.base_url, "")?;
    let mut builder = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(StdDuration::from_secs(10));
    if let Some(id) = channel.proxy_id {
        let row: Option<(String, bool)> =
            sqlx::query_as("SELECT url_cipher,enabled FROM proxies WHERE id=$1")
                .bind(id)
                .fetch_optional(&state.pool)
                .await?;
        let (cipher, enabled) = row.ok_or_else(|| {
            AppError::new(
                StatusCode::BAD_GATEWAY,
                "proxy_unavailable",
                "渠道代理不存在",
            )
        })?;
        if !enabled {
            return Err(AppError::new(
                StatusCode::BAD_GATEWAY,
                "proxy_unavailable",
                "渠道代理已停用",
            ));
        }
        let proxy = state.crypto.open(&cipher, &format!("proxy:{id}"))?;
        // HTTP and SOCKS5h proxies resolve the target themselves. Requiring local
        // DNS here prevents a working proxy from reaching proxy-only domains.
        // Keep address validation when the deployment forbids private upstreams.
        if !state.config.allow_private_upstreams {
            validate_upstream(state, &url).await?;
        }
        builder = builder
            .proxy(reqwest::Proxy::all(proxy).map_err(|_| AppError::bad_request("代理地址无效"))?);
    } else {
        let addresses = resolve_upstream(state, &url).await?;
        // Pin validated addresses so a second DNS lookup cannot change their class.
        builder =
            builder.resolve_to_addrs(url.host_str().ok_or_else(AppError::internal)?, &addresses);
    }
    builder.build().map_err(|_| AppError::internal())
}

pub fn schedule_open(config: &Value, now: DateTime<Utc>) -> bool {
    let s = &config["schedule"];
    if s["enabled"].as_bool() != Some(true) {
        return true;
    }
    let offset = if s["timezone"].as_str() == Some("UTC") {
        0
    } else {
        8
    };
    let local = now + Duration::hours(offset);
    fn minute(v: Option<&str>) -> Option<u32> {
        let (h, m) = v?.split_once(':')?;
        let h = h.parse::<u32>().ok()?;
        let m = m.parse::<u32>().ok()?;
        (h < 24 && m < 60).then_some(h * 60 + m)
    }
    let (Some(from), Some(to)) = (minute(s["from"].as_str()), minute(s["to"].as_str())) else {
        return false;
    };
    let current = local.hour() * 60 + local.minute();
    let (open, day) = if from < to {
        (current >= from && current < to, local)
    } else if from > to {
        (
            current >= from || current < to,
            if current < to {
                local - Duration::days(1)
            } else {
                local
            },
        )
    } else {
        (true, local)
    };
    let weekend = day.weekday().number_from_monday() >= 6;
    open && match s["days"].as_str() {
        Some("work") => !weekend,
        Some("weekend") => weekend,
        _ => true,
    }
}

pub async fn ordered_routes(
    state: &AppState,
    routes: &Routes,
    sticky: Option<Uuid>,
    mode: &str,
    base_cost: i64,
) -> Result<Vec<crate::models::RouteTarget>> {
    let ids: Vec<_> = routes.iter().flatten().map(|r| r.channel_id).collect();
    let rows: Vec<(Uuid, Value, Option<f64>)> = sqlx::query_as(
        "SELECT c.id,c.config,(SELECT avg(r.ttfb_ms)::float8 FROM requests r JOIN request_attempts a ON a.request_id=r.id WHERE a.channel_id=c.id AND a.error_code IS NULL AND r.status='succeeded' AND r.created_at>now()-interval '24 hours') FROM channels c WHERE c.id=ANY($1) AND c.enabled AND c.deleted_at IS NULL",
    )
    .bind(ids)
    .fetch_all(&state.pool)
    .await?;
    let profiles: HashMap<_, _> = rows
        .into_iter()
        .map(|(id, config, latency)| (id, (config, latency)))
        .collect();
    let mut ordered = order_by_profiles(routes, sticky, mode, &profiles);
    let global: Value = sqlx::query_scalar("SELECT value FROM settings WHERE key='limits'")
        .fetch_optional(&state.pool)
        .await?
        .unwrap_or_default();
    if matches!(global["on_hit"].as_str(), Some("last" | "fallback")) {
        let mut constrained = HashSet::new();
        for target in &ordered {
            let config = &profiles[&target.channel_id].0;
            let usage: (i64,i64,i64,i64)=sqlx::query_as("SELECT count(*) FILTER(WHERE finished_at IS NULL),count(*) FILTER(WHERE created_at>now()-interval '60 seconds'),coalesce(sum(CASE WHEN finished_at IS NULL THEN reserved_cost_micros ELSE cost_micros END) FILTER(WHERE created_at>now()-interval '5 hours'),0)::bigint,coalesce(sum(CASE WHEN finished_at IS NULL THEN reserved_cost_micros ELSE cost_micros END) FILTER(WHERE created_at>=date_trunc('day',now() AT TIME ZONE 'Asia/Shanghai') AT TIME ZONE 'Asia/Shanghai'),0)::bigint FROM request_attempts WHERE channel_id=$1 AND (created_at>now()-interval '1 day' OR finished_at IS NULL)")
                .bind(target.channel_id).fetch_one(&state.pool).await?;
            let cost = (i128::from(base_cost)
                * i128::from(config["cost_rate_ppm"].as_i64().unwrap_or(1_000_000))
                + 999_999)
                / 1_000_000;
            for (switch, limit, used, add) in [
                ("concurrency", effective_concurrency(config), usage.0, 1i128),
                ("rpm", config["rpm_limit"].as_i64().unwrap_or(0), usage.1, 1),
                (
                    "window",
                    config["window_limit_micros"].as_i64().unwrap_or(0),
                    usage.2,
                    cost,
                ),
                (
                    "daily",
                    config["daily_limit_micros"].as_i64().unwrap_or(0),
                    usage.3,
                    cost,
                ),
            ] {
                if limit > 0
                    && i128::from(used) + add
                        > (i128::from(limit)
                            * i128::from(protection_percent(config, &global, switch))
                            + 99)
                            / 100
                {
                    constrained.insert(target.channel_id);
                }
            }
        }
        ordered.sort_by_key(|r| constrained.contains(&r.channel_id));
    }
    Ok(ordered)
}

fn effective_concurrency(config: &Value) -> i64 {
    config["concurrency"].as_i64().unwrap_or(3).clamp(1, 1000)
        * config["load_factor"].as_i64().unwrap_or(1).clamp(1, 100)
}

fn protection_percent(config: &Value, global: &Value, kind: &str) -> i64 {
    if config["limit_guard"]
        .as_bool()
        .unwrap_or(global["enabled"].as_bool().unwrap_or(true))
        && global[kind].as_bool().unwrap_or(true)
    {
        global["reserve_percent"]
            .as_i64()
            .unwrap_or(90)
            .clamp(1, 100)
    } else {
        100
    }
}

fn order_by_profiles(
    routes: &Routes,
    sticky: Option<Uuid>,
    mode: &str,
    profiles: &HashMap<Uuid, (Value, Option<f64>)>,
) -> Vec<crate::models::RouteTarget> {
    let mut rng = rand::thread_rng();
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for tier in routes {
        let mut remaining = tier
            .iter()
            .filter(|r| {
                r.weight > 0 && seen.insert(r.channel_id) && profiles.contains_key(&r.channel_id)
            })
            .cloned()
            .collect::<Vec<_>>();
        if let Some(index) = remaining.iter().position(|r| Some(r.channel_id) == sticky) {
            result.push(remaining.remove(index));
        }
        while !remaining.is_empty() {
            let weights = remaining
                .iter()
                .map(|r| u64::from(r.weight))
                .collect::<Vec<_>>();
            let weighted = WeightedIndex::new(weights)
                .map(|d| d.sample(&mut rng))
                .unwrap_or_else(|_| rng.gen_range(0..remaining.len()));
            let score = |r: &crate::models::RouteTarget| {
                let (config, latency) = &profiles[&r.channel_id];
                match mode {
                    "cost" => config["cost_rate_ppm"].as_i64().unwrap_or(1_000_000) as f64,
                    "latency" => latency.unwrap_or(f64::MAX),
                    _ => 0.0,
                }
            };
            let index = remaining
                .iter()
                .enumerate()
                .fold(weighted, |best, (index, target)| {
                    if score(target) < score(&remaining[best]) {
                        index
                    } else {
                        best
                    }
                });
            result.push(remaining.swap_remove(index));
        }
    }
    result
}

#[derive(Clone, FromRow)]
pub struct UpstreamKey {
    pub id: Uuid,
    pub secret_cipher: String,
}

pub struct AttemptAdmission<'a> {
    pub channel_id: Uuid,
    pub request_id: Uuid,
    pub attempt: i32,
    pub reserved_cost: i64,
    pub sticky_key: Option<Uuid>,
    pub session_hash: Option<&'a str>,
    pub sticky_minutes: i32,
    pub fixed_key: bool,
}

pub async fn admit_attempt(
    state: &AppState,
    admission: AttemptAdmission<'_>,
) -> Result<(Channel, UpstreamKey, i64)> {
    let AttemptAdmission {
        channel_id,
        request_id,
        attempt,
        reserved_cost,
        sticky_key,
        session_hash,
        sticky_minutes,
        fixed_key,
    } = admission;
    let mut tx = state.pool.begin().await?;
    if let Some(session) = session_hash {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 213))")
            .bind(session)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 211))")
        .bind(channel_id.to_string())
        .execute(&mut *tx)
        .await?;
    let channel =
        sqlx::query_as::<_, Channel>("SELECT * FROM channels WHERE id=$1 AND deleted_at IS NULL")
            .bind(channel_id)
            .fetch_one(&mut *tx)
            .await?;
    if !channel.enabled
        || channel.cooldown_until.is_some_and(|v| v > Utc::now())
        || !schedule_open(&channel.config, Utc::now())
    {
        return Err(AppError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "channel_unavailable",
            "渠道当前不可用",
        ));
    }
    let max_sessions = channel.config["max_sessions"].as_i64().unwrap_or(0);
    if max_sessions > 0 {
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM (SELECT session_hash AS label FROM sticky_routes WHERE channel_id=$1 AND expires_at>now() UNION SELECT COALESCE(r.metadata->>'routing_session',r.id::text) AS label FROM request_attempts a JOIN requests r ON r.id=a.request_id WHERE a.channel_id=$1 AND a.finished_at IS NULL) sessions WHERE label IS DISTINCT FROM $2")
            .bind(channel_id).bind(session_hash).fetch_one(&mut *tx).await?;
        if count >= max_sessions {
            return Err(AppError::new(
                StatusCode::TOO_MANY_REQUESTS,
                "channel_sessions_exceeded",
                "渠道最大会话数已达上限",
            ));
        }
    }
    let active: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM request_attempts WHERE channel_id=$1 AND finished_at IS NULL",
    )
    .bind(channel_id)
    .fetch_one(&mut *tx)
    .await?;
    // load_factor explicitly allows multiplexing that many requests per
    // configured concurrency slot; admission remains atomic across all keys.
    let concurrency = effective_concurrency(&channel.config);
    if active >= concurrency {
        return Err(AppError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "channel_limit",
            "渠道并发已达上限",
        ));
    }
    let limits: (i64,i64,i64)=sqlx::query_as("SELECT count(*) FILTER(WHERE created_at>now()-interval '60 seconds'),coalesce(sum(CASE WHEN finished_at IS NULL THEN reserved_cost_micros ELSE cost_micros END) FILTER(WHERE created_at>now()-interval '5 hours'),0)::bigint,coalesce(sum(CASE WHEN finished_at IS NULL THEN reserved_cost_micros ELSE cost_micros END) FILTER(WHERE created_at>=date_trunc('day',now() AT TIME ZONE 'Asia/Shanghai') AT TIME ZONE 'Asia/Shanghai'),0)::bigint FROM request_attempts WHERE channel_id=$1 AND (created_at>now()-interval '1 day' OR finished_at IS NULL)").bind(channel_id).fetch_one(&mut *tx).await?;
    let limit_settings: Option<Value> =
        sqlx::query_scalar("SELECT value FROM settings WHERE key='limits'")
            .fetch_optional(&mut *tx)
            .await?;
    let global = limit_settings.unwrap_or_default();
    let mut fallback = false;
    for (switch, limit, used, add) in [
        ("concurrency", concurrency, active, 1),
        (
            "rpm",
            channel.config["rpm_limit"].as_i64().unwrap_or(0),
            limits.0,
            1,
        ),
        (
            "window",
            channel.config["window_limit_micros"].as_i64().unwrap_or(0),
            limits.1,
            reserved_cost,
        ),
        (
            "daily",
            channel.config["daily_limit_micros"].as_i64().unwrap_or(0),
            limits.2,
            reserved_cost,
        ),
    ] {
        if limit <= 0 {
            continue;
        }
        let next = i128::from(used) + i128::from(add);
        if next > i128::from(limit) {
            return Err(AppError::new(
                StatusCode::TOO_MANY_REQUESTS,
                "channel_limit",
                "渠道硬额度已达上限",
            ));
        }
        if next
            > (i128::from(limit) * i128::from(protection_percent(&channel.config, &global, switch))
                + 99)
                / 100
        {
            if matches!(global["on_hit"].as_str(), Some("last" | "fallback")) {
                fallback = true;
                continue;
            }
            let seconds = global["cooldown_seconds"]
                .as_i64()
                .unwrap_or(0)
                .clamp(0, 3600) as i32;
            if seconds > 0 {
                sqlx::query("UPDATE channels SET cooldown_until=now()+make_interval(secs=>$2),status='degraded',last_error='渠道额度安全线保护' WHERE id=$1")
                    .bind(channel_id).bind(seconds).execute(&mut *tx).await?;
                tx.commit().await?;
            }
            return Err(AppError::new(
                StatusCode::TOO_MANY_REQUESTS,
                "channel_protection",
                "渠道额度安全线保护已触发",
            ));
        }
    }
    let key=sqlx::query_as::<_,UpstreamKey>("SELECT k.id,k.secret_cipher FROM channel_keys k WHERE channel_id=$1 AND enabled AND revoked_at IS NULL AND (cooldown_until IS NULL OR cooldown_until<=now()) AND (NOT $3 OR id=$2::uuid) AND NOT EXISTS(SELECT 1 FROM request_attempts a WHERE a.request_id=$4 AND a.channel_key_id=k.id) ORDER BY (id=$2::uuid) DESC NULLS LAST,(SELECT max(a.created_at) FROM request_attempts a WHERE a.channel_key_id=k.id) ASC NULLS FIRST,k.id LIMIT 1")
        .bind(channel_id).bind(sticky_key).bind(fixed_key).bind(request_id).fetch_optional(&mut *tx).await?.ok_or_else(||AppError::new(StatusCode::SERVICE_UNAVAILABLE,"no_upstream_key","渠道没有可用密钥"))?;
    sqlx::query("UPDATE requests SET metadata=metadata||jsonb_build_object('routing_session',$2::text) WHERE id=$1")
        .bind(request_id).bind(session_hash).execute(&mut *tx).await?;
    let attempt_id:i64=sqlx::query_scalar("INSERT INTO request_attempts(request_id,channel_id,channel_key_id,attempt,reserved_cost_micros) VALUES($1,$2,$3,$4,$5) RETURNING id").bind(request_id).bind(channel_id).bind(key.id).bind(attempt).bind(reserved_cost).fetch_one(&mut *tx).await?;
    if let Some(session) = session_hash {
        sqlx::query("INSERT INTO sticky_routes(session_hash,user_id,channel_id,channel_key_id,expires_at) SELECT $1,user_id,$2,$3,now()+make_interval(mins=>$4) FROM requests WHERE id=$5 ON CONFLICT(session_hash) DO UPDATE SET channel_id=excluded.channel_id,channel_key_id=excluded.channel_key_id,expires_at=excluded.expires_at")
            .bind(session).bind(channel_id).bind(key.id).bind(sticky_minutes).bind(request_id).execute(&mut *tx).await?;
    }
    if fallback {
        // Keep admission and its event atomic: a logging failure must not leave
        // a committed attempt whose ID was never returned to RequestGuard.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,955))")
            .bind(channel_id.to_string())
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO limit_events(channel_id,kind,detail) SELECT $1,'fallback','渠道超过安全线但未超硬额度，作为兜底使用' WHERE NOT EXISTS(SELECT 1 FROM limit_events WHERE channel_id=$1 AND kind='fallback' AND created_at>now()-interval '1 minute')")
            .bind(channel_id).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok((channel, key, attempt_id))
}

pub async fn finish_attempt(
    pool: &sqlx::PgPool,
    attempt_id: i64,
    status: Option<u16>,
    error: Option<&str>,
    elapsed: i32,
    cost: i64,
) -> Result<()> {
    sqlx::query("UPDATE request_attempts SET status_code=$1,error_code=$2,elapsed_ms=$3,cost_micros=$4,finished_at=now() WHERE id=$5 AND finished_at IS NULL").bind(status.map(i32::from)).bind(error).bind(elapsed).bind(cost).bind(attempt_id).execute(pool).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use serde_json::json;
    #[test]
    fn base_url_never_duplicates_v1() {
        assert_eq!(
            endpoint("https://example.com/v1/", "/v1/messages")
                .unwrap()
                .as_str(),
            "https://example.com/v1/messages"
        );
        assert!(endpoint("file:///tmp", "").is_err());
        assert!(endpoint("https://secret@example.com", "").is_err());
    }
    #[test]
    fn gemini_catalog_and_generation_preserve_the_same_version_and_proxy_prefix() {
        for (base, collection) in [
            ("", "/v1beta/models"),
            ("/", "/v1beta/models"),
            ("/v1/", "/v1/models"),
            ("/v1beta", "/v1beta/models"),
            ("/relay/google", "/relay/google/v1beta/models"),
            ("/relay/google/v1alpha/", "/relay/google/v1alpha/models"),
            ("/relay/google/v1/models/", "/relay/google/v1/models"),
        ] {
            let base = format!("https://fixture.invalid{base}");
            assert_eq!(gemini_models_url(&base).unwrap().path(), collection);
            for input in ["mock-1.0", "models/mock-1.0"] {
                let unary = gemini_generation_url(&base, input, false).unwrap();
                assert_eq!(
                    unary.path(),
                    format!("{collection}/mock-1.0:generateContent")
                );
                assert!(unary.query().is_none());
                let stream = gemini_generation_url(&base, input, true).unwrap();
                assert_eq!(
                    stream.path(),
                    format!("{collection}/mock-1.0:streamGenerateContent")
                );
                assert_eq!(stream.query(), Some("alt=sse"));
            }
        }
        for base in [
            "https://fixture.invalid?key=fixture",
            "https://user:fixture@fixture.invalid",
            "https://fixture.invalid/v1beta#part",
            "https://fixture.invalid/prefix/v1beta/models/mock",
            "https://fixture.invalid/v1beta/models/mock:generateContent",
            "https://fixture.invalid/v1beta/openai/",
        ] {
            assert!(gemini_models_url(base).is_err());
        }
        for id in [
            "",
            ".",
            "..",
            "models/",
            "models/models/mock",
            "models/mock:generateContent",
            "models/mock?key=fixture",
        ] {
            assert!(gemini_model_id(id).is_err());
        }
    }
    #[test]
    fn overnight_schedule_uses_start_day() {
        let c = json!({"schedule":{"enabled":true,"from":"22:00","to":"06:00","days":"work","timezone":"UTC"}});
        assert!(schedule_open(
            &c,
            Utc.with_ymd_and_hms(2026, 11, 14, 1, 0, 0).unwrap()
        ));
        assert!(!schedule_open(
            &c,
            Utc.with_ymd_and_hms(2026, 11, 16, 1, 0, 0).unwrap()
        ));
        assert!(!schedule_open(
            &c,
            Utc.with_ymd_and_hms(2026, 11, 13, 12, 0, 0).unwrap()
        ));
    }
    #[test]
    fn special_addresses_are_blocked() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "169.254.169.254",
            "100.64.0.1",
            "::1",
            "::ffff:127.0.0.1",
        ] {
            assert!(private_ip(ip.parse().unwrap()), "{ip}");
        }
        assert!(!private_ip("8.8.8.8".parse().unwrap()));
    }
    #[test]
    fn route_ordering_uses_only_route_weight() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let routes = vec![vec![
            crate::models::RouteTarget {
                channel_id: a,
                weight: 100,
                upstream_model: "m-a".into(),
            },
            crate::models::RouteTarget {
                channel_id: b,
                weight: 0,
                upstream_model: "m-b".into(),
            },
        ]];
        let profiles = HashMap::from([
            (a, (json!({"weight": 0, "cost_rate_ppm": 1_000_000}), None)),
            (
                b,
                (json!({"weight": 10000, "cost_rate_ppm": 1_000_000}), None),
            ),
        ]);
        let ordered = order_by_profiles(&routes, None, "weight", &profiles);
        assert_eq!(ordered.len(), 1);
        assert_eq!(ordered[0].channel_id, a);
    }
}
