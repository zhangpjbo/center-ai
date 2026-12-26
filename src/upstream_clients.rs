use crate::{
    auth,
    error::{AppError, Result},
    state::AppState,
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::post,
};
use chrono::Utc;
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::sync::Semaphore;

static RELEASE_SLOTS: Semaphore = Semaphore::const_new(2);
const MAX_RELEASE_BYTES: usize = 2 * 1024 * 1024;

struct Preset {
    prefix: &'static str,
    suffix: &'static str,
    legacy: &'static str,
    source: &'static str,
}

fn preset(id: &str) -> Option<Preset> {
    let (prefix, suffix, legacy, source) = match id {
        "claude-code" => (
            "claude-cli",
            " (external, cli)",
            "2.1.0",
            "https://registry.npmjs.org/@anthropic-ai/claude-code/latest",
        ),
        "codex" => (
            "codex-cli",
            "",
            "0.42.0",
            "https://registry.npmjs.org/@openai/codex/latest",
        ),
        "cursor" => (
            "cursor",
            "",
            "0.45.3",
            "https://cursor.com/api/download?platform=linux-x64&releaseTrack=stable",
        ),
        "openai-sdk" => (
            "openai-python",
            "",
            "1.40.0",
            "https://pypi.org/pypi/openai/json",
        ),
        "gemini-cli" => (
            "GeminiCLI",
            "",
            "0.1.0",
            "https://registry.npmjs.org/@google/gemini-cli/latest",
        ),
        "curl" => (
            "curl",
            "",
            "8.6.0",
            "https://api.github.com/repos/curl/curl/releases/latest",
        ),
        _ => return None,
    };
    Some(Preset {
        prefix,
        suffix,
        legacy,
        source,
    })
}

fn valid_version(version: &str) -> bool {
    !version.is_empty()
        && version.len() <= 64
        && version.as_bytes()[0].is_ascii_digit()
        && version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
}

pub fn validate_user_agent(value: &str) -> Result<()> {
    if value.trim().is_empty()
        || value.len() > 512
        || !value.bytes().all(|b| (32..=126).contains(&b))
    {
        return Err(AppError::bad_request(
            "User-Agent 须为 1–512 字节可打印 ASCII，不能含换行或控制字符",
        ));
    }
    Ok(())
}

/// Existing preset IDs retain their versions. New selections pin a concrete
/// version (id@version) or a literal header (custom:User-Agent).
pub fn user_agent(selection: &str) -> Result<String> {
    if let Some(value) = selection.strip_prefix("custom:") {
        validate_user_agent(value)?;
        return Ok(value.trim().to_owned());
    }
    let (id, version) = selection
        .split_once('@')
        .map_or((selection, None), |(id, v)| (id, Some(v)));
    let preset = preset(id).ok_or_else(|| {
        AppError::bad_request("未知上游客户端；请选择预设或完整自定义 User-Agent")
    })?;
    let version = version.unwrap_or(preset.legacy);
    if !valid_version(version) {
        return Err(AppError::bad_request(
            "客户端版本须为 1–64 字节，以数字开头，仅含字母、数字和 . _ + -",
        ));
    }
    Ok(format!("{}/{version}{}", preset.prefix, preset.suffix))
}

pub fn router() -> Router<AppState> {
    Router::new().route("/api/upstream-clients/{id}/latest", post(latest))
}

async fn latest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, true)
        .await?
        .require_admin()?;
    let preset = preset(&id).ok_or_else(|| AppError::bad_request("此客户端没有最新版本发布源"))?;
    let _permit = RELEASE_SLOTS.try_acquire().map_err(|_| {
        AppError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "client_release_busy",
            "正在查询客户端版本，请稍后重试",
        )
    })?;
    let source = state
        .config
        .client_version_base_url
        .as_ref()
        .map(|base| format!("{}/{id}", base.trim_end_matches('/')))
        .unwrap_or_else(|| preset.source.to_owned());
    // Release metadata is separate from inference. It follows the deployment's
    // HTTP(S)_PROXY settings and never contains channel keys or prompts.
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(12))
        .user_agent("CenterAI-client-versions/1.0")
        .build()
        .map_err(|_| AppError::internal())?;
    let version = fetch_version(&client, &id, &source).await?;
    let selection = format!("{id}@{version}");
    Ok(Json(
        json!({"client":id,"version":version,"selection":selection,"user_agent":user_agent(&selection)?,"source":source,"checked_at":Utc::now()}),
    ))
}

fn invalid_release() -> AppError {
    AppError::new(
        StatusCode::BAD_GATEWAY,
        "client_release_invalid",
        "发布源未返回有效版本，请稍后重试或手动填写版本",
    )
}

async fn fetch_version(client: &reqwest::Client, id: &str, source: &str) -> Result<String> {
    tokio::time::timeout(Duration::from_secs(12), async {
        let response = client
            .get(source)
            .header("accept", "application/json")
            .send()
            .await
            .map_err(|_| {
                AppError::new(
                    StatusCode::BAD_GATEWAY,
                    "client_release_unavailable",
                    "无法连接版本发布源，请检查服务器网络或手动填写版本",
                )
            })?;
        if !response.status().is_success() {
            return Err(AppError::new(
                StatusCode::BAD_GATEWAY,
                "client_release_failed",
                format!(
                    "版本发布源返回 HTTP {}，请稍后重试或手动填写版本",
                    response.status().as_u16()
                ),
            ));
        }
        let mut stream = response.bytes_stream();
        let mut bytes = Vec::new();
        while let Some(part) = stream.next().await {
            let part = part.map_err(|_| invalid_release())?;
            if bytes.len() + part.len() > MAX_RELEASE_BYTES {
                return Err(invalid_release());
            }
            bytes.extend_from_slice(&part);
        }
        let body: Value = serde_json::from_slice(&bytes).map_err(|_| invalid_release())?;
        let version = match id {
            "openai-sdk" => body["info"]["version"].as_str().map(str::to_owned),
            "curl" => body["tag_name"]
                .as_str()
                .and_then(|tag| tag.strip_prefix("curl-"))
                .map(|v| v.replace('_', ".")),
            _ => body["version"].as_str().map(str::to_owned),
        }
        .filter(|v| valid_version(v))
        .ok_or_else(invalid_release)?;
        Ok(version)
    })
    .await
    .map_err(|_| {
        AppError::new(
            StatusCode::GATEWAY_TIMEOUT,
            "client_release_timeout",
            "版本查询超时，请重试或手动填写版本",
        )
    })?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions_custom_headers_and_legacy_presets() {
        assert_eq!(user_agent("codex").unwrap(), "codex-cli/0.42.0");
        assert_eq!(
            user_agent("claude-code@2.9.1").unwrap(),
            "claude-cli/2.9.1 (external, cli)"
        );
        assert_eq!(
            user_agent("custom:My Client/3.4 (Linux)").unwrap(),
            "My Client/3.4 (Linux)"
        );
        for value in [
            "bad",
            "codex@",
            "codex@latest",
            "codex@1.2\r\nx-key:secret",
            "custom:",
            "custom:x\n",
            "custom:你好",
        ] {
            assert!(user_agent(value).is_err(), "{value:?}");
        }
        assert!(user_agent(&format!("custom:{}", "a".repeat(513))).is_err());
    }
}
