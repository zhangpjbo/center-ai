use crate::{
    auth,
    error::{AppError, Result},
    state::AppState,
};
use axum::{
    Json, Router,
    extract::{Query, State},
    http::HeaderMap,
    routing::{get, post},
};
use regex::{Captures, Regex};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::OnceLock;
use uuid::Uuid;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/errors/test", post(test))
        .route("/api/errors/history", get(history))
}

/// Credential redaction is independent of configurable message rewriting.
pub fn redact(sample: &str, hide_url: bool) -> String {
    redact_with_limit(sample, hide_url, 8192)
}

pub fn redact_with_limit(sample: &str, hide_url: bool, max_chars: usize) -> String {
    static SECRET_PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
    static URL_PATTERN: OnceLock<Option<Regex>> = OnceLock::new();

    let patterns = SECRET_PATTERNS.get_or_init(|| {
        [
            r"(?i)\b(?:sk|rk|sess|ghp|xoxb)[-_][A-Za-z0-9_.-]{6,}",
            r"(?i)\bBearer\s+[^\s\x22'<>]+",
            r"(?i)(?:api[-_]?key|access[-_]?token|authorization|password|secret)\s*[\x22']?\s*[:=]\s*[\x22']?[^\s\x22',;}]+",
        ]
        .into_iter()
        .filter_map(|pattern| Regex::new(pattern).ok())
        .collect()
    });
    let url_re = URL_PATTERN.get_or_init(|| Regex::new(r#"(?i)https?://[^\s\x22'<>]+"#).ok());

    let mut text: String = sample
        .chars()
        .take(max_chars)
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect();
    for re in patterns {
        text = re.replace_all(&text, "[redacted]").into_owned();
    }
    if let Some(re) = url_re {
        text = re
            .replace_all(&text, |caps: &Captures<'_>| {
                if hide_url {
                    return "[upstream]".to_string();
                }
                let Ok(mut url) = url::Url::parse(&caps[0]) else {
                    return "[upstream]".to_string();
                };
                let _ = url.set_username("");
                let _ = url.set_password(None);
                // Query strings/fragments may contain signed URLs or arbitrary credentials.
                url.set_query(None);
                url.set_fragment(None);
                url.to_string()
            })
            .into_owned();
    }
    text
}

pub async fn rewrite_error(
    state: &AppState,
    status: u16,
    sample: &str,
    request_id: Option<Uuid>,
    count_hit: bool,
) -> Result<Value> {
    let settings: Value = sqlx::query_scalar("SELECT value FROM settings WHERE key='errors'")
        .fetch_optional(&state.pool)
        .await?
        .unwrap_or_default();
    let mut source = sample.to_string();
    let mut secrets = Vec::new();
    // Also remove exact opaque upstream credentials: patterns cannot recognize every provider.
    if let Some(id) = request_id {
        let keys: Vec<(Uuid, String)> = sqlx::query_as("SELECT DISTINCT k.id,k.secret_cipher FROM channel_keys k JOIN request_attempts a ON a.channel_key_id=k.id WHERE a.request_id=$1")
            .bind(id).fetch_all(&state.pool).await?;
        for (key_id, cipher) in keys {
            let secret = state
                .crypto
                .open(&cipher, &format!("channel-key:{key_id}"))?;
            if !secret.is_empty() {
                source = source.replace(&secret, "[redacted]");
                secrets.push(secret);
            }
        }
    }
    let hide_url = settings["hide_url"].as_bool().unwrap_or(true);
    let safe = redact(&source, hide_url);
    let mut text = if settings["enabled"].as_bool() == Some(false) {
        safe.clone()
    } else {
        format!("上游请求失败（HTTP {status}）")
    };
    let mut matched_id: Option<Uuid> = None;
    let mut matched_name: Option<String> = None;
    let suffix_template = settings["suffix"]
        .as_str()
        .unwrap_or(" [请求 {request_id}]");
    let mut suffix = settings["suffix"].as_bool().unwrap_or(true) && !suffix_template.is_empty();
    if settings["enabled"].as_bool().unwrap_or(true) {
        let rules: Vec<(Uuid, String, Value)> = sqlx::query_as("SELECT id,name,config FROM rules WHERE category='error' AND enabled ORDER BY (config->>'preset'='true') IS TRUE,CASE config->>'mode' WHEN 'status' THEN 0 WHEN 'keyword' THEN 1 ELSE 2 END,created_at,id")
            .fetch_all(&state.pool).await?;
        for (id, name, config) in rules {
            if super::operations::rule_matches(&config, sample, status) {
                text = config["reply"]
                    .as_str()
                    .unwrap_or("上游请求失败")
                    .to_string();
                suffix = config["keep_id"]
                    .as_bool()
                    .or_else(|| config["append_id"].as_bool())
                    .or_else(|| config["id"].as_bool())
                    .unwrap_or(suffix);
                matched_id = Some(id);
                matched_name = Some(name);
                break;
            }
        }
    }
    for secret in secrets {
        text = text.replace(&secret, "[redacted]");
    }
    text = redact(&text, hide_url);
    if suffix && let Some(id) = request_id {
        text.push_str(&redact(
            &suffix_template.replace("{request_id}", &id.to_string()),
            hide_url,
        ));
    }
    if count_hit {
        let mut tx = state.pool.begin().await?;
        if let Some(id) = matched_id {
            sqlx::query("UPDATE rules SET hits=hits+1 WHERE id=$1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        if let Some(id) = request_id {
            let original = settings["keep_raw"]
                .as_bool()
                .unwrap_or(false)
                .then_some(safe);
            sqlx::query("INSERT INTO error_events(request_id,status_code,rule_id,rule_name,original_redacted,client_text) VALUES($1,$2,$3,$4,$5,$6)")
                .bind(id).bind(i32::from(status)).bind(matched_id).bind(&matched_name).bind(original).bind(&text).execute(&mut *tx).await?;
        }
        tx.commit().await?;
    }
    Ok(json!({"text":text,"rule_id":matched_id,"rule_name":matched_name}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TestInput {
    status: u16,
    sample: String,
}
async fn test(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<TestInput>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, true)
        .await?
        .require_admin()?;
    if !(100..=599).contains(&input.status) || input.sample.len() > 65536 {
        return Err(AppError::bad_request("状态码或测试文本无效"));
    }
    Ok(Json(
        rewrite_error(&state, input.status, &input.sample, None, false).await?,
    ))
}

#[derive(Deserialize)]
struct History {
    page: Option<i64>,
    limit: Option<i64>,
}
async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(page): Query<History>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, false)
        .await?
        .require_admin()?;
    let limit = page.limit.unwrap_or(20).clamp(1, 100);
    let offset = (page.page.unwrap_or(1).clamp(1, 1_000_000) - 1) * limit;
    let items: Vec<Value> = sqlx::query_scalar("SELECT to_jsonb(e) FROM error_events e ORDER BY created_at DESC,id DESC LIMIT $1 OFFSET $2").bind(limit).bind(offset).fetch_all(&state.pool).await?;
    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM error_events")
        .fetch_one(&state.pool)
        .await?;
    Ok(Json(json!({"items":items,"total":total})))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn credentials_are_redacted_independently_of_url_visibility() {
        let sample = r#"sk-ant-abcdefghijk Bearer arbitrary-secret api_key="opaque-key" https://alice:secret@provider.test/v1?token=another-secret#credential"#;
        for hide in [true, false] {
            let safe = redact(sample, hide);
            for secret in [
                "abcdefghijk",
                "arbitrary-secret",
                "opaque-key",
                "alice",
                "another-secret",
                "credential",
            ] {
                assert!(!safe.contains(secret), "{safe}");
            }
        }
        assert!(redact(sample, false).contains("https://provider.test/v1"));
    }
}
