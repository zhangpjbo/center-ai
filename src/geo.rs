use crate::{
    error::{AppError, Result},
    state::AppState,
};
use axum::http::HeaderMap;
use futures_util::StreamExt;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    net::{IpAddr, SocketAddr},
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, Semaphore, watch};
use tokio_util::{sync::CancellationToken, task::TaskTracker};
use uuid::Uuid;

const POSITIVE_TTL: Duration = Duration::from_secs(24 * 3600);
const NEGATIVE_TTL: Duration = Duration::from_secs(5 * 60);
const MAX_CACHE_ENTRIES: usize = 10_000;
const MAX_GEO_BODY_BYTES: usize = 16 * 1024;

type Cache = HashMap<IpAddr, (Instant, Option<String>)>;
type Pending = HashMap<IpAddr, (HashSet<Uuid>, watch::Receiver<Option<String>>)>;

pub struct GeoLookup {
    client: reqwest::Client,
    cache: Mutex<Cache>,
    pending: Mutex<Pending>,
    slots: std::sync::Arc<Semaphore>,
    cancel: CancellationToken,
    tasks: TaskTracker,
}

impl GeoLookup {
    pub fn new() -> Result<Self> {
        Ok(Self {
            client: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(2))
                .timeout(Duration::from_secs(3))
                .build()
                .map_err(|_| AppError::internal())?,
            cache: Mutex::new(HashMap::new()),
            pending: Mutex::new(HashMap::new()),
            slots: std::sync::Arc::new(Semaphore::new(8)),
            cancel: CancellationToken::new(),
            tasks: TaskTracker::new(),
        })
    }

    pub fn shutdown(&self) {
        self.cancel.cancel();
        self.tasks.close();
    }

    pub async fn wait(&self) {
        self.tasks.wait().await;
    }
}

pub fn normalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        IpAddr::V4(_) => ip,
    }
}

fn is_local_or_private(ip: IpAddr) -> bool {
    match normalize_ip(ip) {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || (o[0] == 100 && (64..=127).contains(&o[1]))
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_unique_local()
                || v6.is_unicast_link_local()
        }
    }
}

/// Extract the best client IP for logging and geolocation.
/// When traffic arrives through a local proxy / Cloudflare Tunnel (loopback or private peer),
/// honour standard forwarding headers (`cf-connecting-ip`, `true-client-ip`, `x-real-ip`,
/// `x-forwarded-for`).
pub fn client_ip(headers: &HeaderMap, peer: SocketAddr) -> IpAddr {
    let peer_ip = normalize_ip(peer.ip());
    if is_local_or_private(peer_ip) {
        for name in [
            "cf-connecting-ip",
            "true-client-ip",
            "x-real-ip",
            "x-forwarded-for",
        ] {
            if let Some(raw) = headers.get(name).and_then(|v| v.to_str().ok()) {
                for candidate in raw.split(',').map(str::trim) {
                    if let Ok(parsed) = candidate.parse::<IpAddr>() {
                        return normalize_ip(parsed);
                    }
                }
            }
        }
    }
    peer_ip
}

/// Instant offline classification for non-public IP addresses so tests and LAN
/// traffic never trigger external geolocation calls.
pub fn local_label(ip: IpAddr) -> Option<&'static str> {
    match normalize_ip(ip) {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            if v4.is_loopback() {
                Some("本地回环")
            } else if v4.is_private()
                || v4.is_link_local()
                || (o[0] == 100 && (64..=127).contains(&o[1]))
            {
                Some("局域网 / 内网")
            } else if v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_unspecified()
                || v4.is_multicast()
                || o[0] == 0
                || o[0] >= 240
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
            {
                Some("保留地址")
            } else {
                None
            }
        }
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                Some("本地回环")
            } else if v6.is_unique_local() || v6.is_unicast_link_local() {
                Some("局域网 / 内网")
            } else if v6.is_unspecified()
                || v6.is_multicast()
                || (v6.segments()[0] == 0x2001 && v6.segments()[1] == 0x0db8)
                || (v6.segments()[0] == 0x3fff && v6.segments()[1] < 0x1000)
                || (v6.segments()[0] & 0xe000) != 0x2000
            {
                Some("保留地址")
            } else {
                None
            }
        }
    }
}

pub fn format_location(parts: &[Option<&str>]) -> Option<String> {
    let mut cleaned: Vec<String> = Vec::new();
    for part in parts.iter().flatten() {
        let s: String = part
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(64)
            .collect();
        let s = s.trim();
        if s.is_empty() || s.eq_ignore_ascii_case("unknown") || s == "-" {
            continue;
        }
        if cleaned
            .last()
            .is_some_and(|prev| prev.eq_ignore_ascii_case(s))
        {
            continue;
        }
        cleaned.push(s.to_string());
    }
    (!cleaned.is_empty()).then(|| cleaned.join(" "))
}

/// Returns an instant region string if the IP is local/private or already cached.
pub async fn cached_or_local(state: &AppState, ip: IpAddr) -> Option<String> {
    let ip = normalize_ip(ip);
    if let Some(label) = local_label(ip) {
        return Some(label.to_string());
    }
    let cache = state.geo.cache.lock().await;
    if let Some((at, value)) = cache.get(&ip) {
        let ttl = if value.is_some() {
            POSITIVE_TTL
        } else {
            NEGATIVE_TTL
        };
        if at.elapsed() < ttl {
            return value.clone();
        }
    }
    None
}

async fn fetch_json_bounded(client: &reqwest::Client, url: &str) -> Option<Value> {
    let response = client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    if response
        .content_length()
        .is_some_and(|n| n > MAX_GEO_BODY_BYTES as u64)
    {
        return None;
    }
    let mut buf = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.ok()?;
        if buf.len() + chunk.len() > MAX_GEO_BODY_BYTES {
            return None;
        }
        buf.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&buf).ok()
}

fn parse_geo_response(body: &Value) -> Option<String> {
    if let Some(status) = body.get("status").and_then(Value::as_str)
        && !status.eq_ignore_ascii_case("success")
    {
        return None;
    }
    if body.get("success").and_then(Value::as_bool) == Some(false) {
        return None;
    }
    let country = body
        .get("country")
        .or_else(|| body.get("country_name"))
        .and_then(Value::as_str);
    let region = body
        .get("regionName")
        .or_else(|| body.get("region"))
        .or_else(|| body.get("province"))
        .and_then(Value::as_str);
    let city = body.get("city").and_then(Value::as_str);
    format_location(&[country, region, city])
}

/// Online IP geolocation lookup with in-memory TTL caching and fallback providers.
/// Only the bare IP address is sent to the geolocation service; no user/project data.
async fn lookup(state: &AppState, ip: IpAddr) -> Option<String> {
    let ip = normalize_ip(ip);
    if let Some(label) = local_label(ip) {
        return Some(label.to_string());
    }
    let key = ip.to_string();
    {
        let cache = state.geo.cache.lock().await;
        if let Some((at, value)) = cache.get(&ip) {
            let ttl = if value.is_some() {
                POSITIVE_TTL
            } else {
                NEGATIVE_TTL
            };
            if at.elapsed() < ttl {
                return value.clone();
            }
        }
    }

    let result = if let Some(template) = state.config.ip_geo_url.as_deref() {
        let url = template.replace("{ip}", &key);
        fetch_json_bounded(&state.geo.client, &url)
            .await
            .and_then(|body| parse_geo_response(&body))
    } else {
        let primary = format!(
            "http://ip-api.com/json/{key}?lang=zh-CN&fields=status,country,regionName,city"
        );
        match fetch_json_bounded(&state.geo.client, &primary)
            .await
            .and_then(|body| parse_geo_response(&body))
        {
            Some(found) => Some(found),
            None => {
                let fallback = format!("https://ipwho.is/{key}");
                fetch_json_bounded(&state.geo.client, &fallback)
                    .await
                    .and_then(|body| parse_geo_response(&body))
            }
        }
    };

    let mut cache = state.geo.cache.lock().await;
    if cache.len() >= MAX_CACHE_ENTRIES {
        let now = Instant::now();
        cache.retain(|_, (at, val)| {
            now.duration_since(*at)
                < if val.is_some() {
                    POSITIVE_TTL
                } else {
                    NEGATIVE_TTL
                }
        });
        if cache.len() >= MAX_CACHE_ENTRIES {
            cache.clear();
        }
    }
    cache.insert(ip, (Instant::now(), result.clone()));
    result
}

/// Queue at most eight distinct lookups. Requests for the same IP share one lookup
/// and one database write; the relay never waits for network I/O.
pub async fn enrich_requests(
    state: &AppState,
    ip: IpAddr,
    ids: Vec<Uuid>,
) -> Option<watch::Receiver<Option<String>>> {
    let ip = normalize_ip(ip);
    let mut pending = state.geo.pending.lock().await;
    if state.geo.cancel.is_cancelled() {
        return None;
    }
    if let Some((waiting, receiver)) = pending.get_mut(&ip) {
        // Excess rows can be enriched on a later read without an unbounded queue.
        let capacity = 1000usize.saturating_sub(waiting.len());
        waiting.extend(ids.into_iter().take(capacity));
        return Some(receiver.clone());
    }
    let slot = state.geo.slots.clone().try_acquire_owned().ok()?;
    let (sender, receiver) = watch::channel(None);
    pending.insert(ip, (ids.into_iter().take(1000).collect(), receiver.clone()));
    let state = state.clone();
    let tasks = state.geo.tasks.clone();
    tasks.spawn(async move {
        let _slot = slot;
        let region = tokio::select! {
            _ = state.geo.cancel.cancelled() => None,
            result = tokio::time::timeout(Duration::from_secs(7), lookup(&state, ip)) => result.ok().flatten(),
        };
        let ids = state.geo.pending.lock().await.remove(&ip)
            .map(|(ids, _)| ids.into_iter().collect::<Vec<_>>()).unwrap_or_default();
        if let Some(region) = &region {
            let write = sqlx::query(
                "UPDATE requests SET metadata=metadata||jsonb_build_object('region',$2::text) WHERE id=ANY($1) AND metadata ? 'ip' AND COALESCE(metadata->>'region','')='' AND COALESCE((SELECT (value->>'geo')::boolean FROM settings WHERE key='site'),true)",
            ).bind(ids).bind(region).execute(&state.pool);
            tokio::select! {
                _ = state.geo.cancel.cancelled() => {},
                _ = tokio::time::timeout(Duration::from_secs(2), write) => {},
            }
        }
        let _ = sender.send(region);
    });
    Some(receiver)
}

/// Historical rows are enriched in the background too. Allow a short wait for
/// fast/cache hits; a slow provider never holds the log API for its full timeout.
pub async fn enrich_log_items(state: &AppState, items: &mut [Value]) {
    let mut missing: HashMap<IpAddr, Vec<Uuid>> = HashMap::new();
    for item in items.iter() {
        if item["metadata"]["region"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
        {
            continue;
        }
        let ip = item["metadata"]["ip"]
            .as_str()
            .and_then(|s| s.trim().parse::<IpAddr>().ok())
            .map(normalize_ip);
        let id = item["id"].as_str().and_then(|s| Uuid::parse_str(s).ok());
        if let (Some(ip), Some(id)) = (ip, id) {
            missing.entry(ip).or_default().push(id);
        }
    }
    let mut receivers = Vec::new();
    for (ip, ids) in &missing {
        if let Some(receiver) = enrich_requests(state, *ip, ids.clone()).await {
            receivers.push(receiver);
        }
    }
    let waits = receivers.into_iter().map(|mut receiver| async move {
        let _ = receiver.changed().await;
    });
    let _ = tokio::time::timeout(
        Duration::from_millis(200),
        futures_util::future::join_all(waits),
    )
    .await;
    let pending: HashSet<IpAddr> = state.geo.pending.lock().await.keys().copied().collect();
    for item in items {
        if item["metadata"]["region"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
        {
            continue;
        }
        if let Some(ip) = item["metadata"]["ip"]
            .as_str()
            .and_then(|s| s.trim().parse::<IpAddr>().ok())
        {
            if let Some(region) = cached_or_local(state, ip).await {
                item["metadata"]["region"] = Value::String(region);
            } else if pending.contains(&normalize_ip(ip)) {
                item["metadata"]["region_pending"] = Value::Bool(true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use serde_json::json;

    #[test]
    fn client_ip_uses_tunnel_headers_for_local_peer_and_ignores_spoofing_from_public_peer() {
        let mut headers = HeaderMap::new();
        headers.insert("cf-connecting-ip", HeaderValue::from_static("8.8.8.8"));
        let local_peer: SocketAddr = "127.0.0.1:45000".parse().unwrap();
        assert_eq!(client_ip(&headers, local_peer).to_string(), "8.8.8.8");

        let public_peer: SocketAddr = "1.1.1.1:45000".parse().unwrap();
        assert_eq!(client_ip(&headers, public_peer).to_string(), "1.1.1.1");
    }

    #[test]
    fn format_location_deduplicates_adjacent_names() {
        assert_eq!(
            format_location(&[Some("中国"), Some("北京市"), Some("北京市")]).as_deref(),
            Some("中国 北京市")
        );
        assert_eq!(
            format_location(&[Some("中国"), Some("广东省"), Some("深圳市")]).as_deref(),
            Some("中国 广东省 深圳市")
        );
        assert_eq!(format_location(&[None, Some(""), Some("unknown")]), None);
    }

    #[test]
    fn local_and_reserved_ips_are_classified_without_network() {
        assert_eq!(local_label("127.0.0.1".parse().unwrap()), Some("本地回环"));
        assert_eq!(
            local_label("192.168.1.5".parse().unwrap()),
            Some("局域网 / 内网")
        );
        assert_eq!(local_label("192.0.2.4".parse().unwrap()), Some("保留地址"));
        assert_eq!(
            local_label("2001:db8::1".parse().unwrap()),
            Some("保留地址")
        );
        assert_eq!(
            local_label("::ffff:192.168.1.5".parse().unwrap()),
            Some("局域网 / 内网")
        );
        assert_eq!(local_label("8.8.8.8".parse().unwrap()), None);
    }

    #[test]
    fn parse_geo_response_handles_ip_api_and_ipwhois_shapes() {
        let ip_api =
            json!({"status":"success","country":"中国","regionName":"广东省","city":"深圳市"});
        assert_eq!(
            parse_geo_response(&ip_api).as_deref(),
            Some("中国 广东省 深圳市")
        );
        let ip_api_fail = json!({"status":"fail","message":"reserved range"});
        assert_eq!(parse_geo_response(&ip_api_fail), None);
        let ipwhois = json!({"success":true,"country":"Japan","region":"Tokyo","city":"Tokyo"});
        assert_eq!(parse_geo_response(&ipwhois).as_deref(), Some("Japan Tokyo"));
    }
}
