use super::{Identity, identity_with_key, image_input, model_allowed, protocol::Protocol, relay};
use crate::{error::AppError, models::Model, state::AppState};
use axum::{
    Json,
    extract::{ConnectInfo, Path, Query, Request, State, rejection::QueryRejection},
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::{Value, json};
use std::net::SocketAddr;

pub(super) struct GeminiError(AppError);

impl From<AppError> for GeminiError {
    fn from(error: AppError) -> Self {
        Self(error)
    }
}

impl From<sqlx::Error> for GeminiError {
    fn from(error: sqlx::Error) -> Self {
        Self(error.into())
    }
}

impl IntoResponse for GeminiError {
    fn into_response(self) -> Response {
        let error = self.0;
        let status = match error.status.as_u16() {
            400 | 415 | 422 => "INVALID_ARGUMENT",
            401 => "UNAUTHENTICATED",
            403 => "PERMISSION_DENIED",
            404 => "NOT_FOUND",
            409 => "ALREADY_EXISTS",
            413 | 429 => "RESOURCE_EXHAUSTED",
            501 => "UNIMPLEMENTED",
            502 | 503 => "UNAVAILABLE",
            504 => "DEADLINE_EXCEEDED",
            _ => "INTERNAL",
        };
        let mut response = (
            error.status,
            Json(json!({"error":{
                "code":error.status.as_u16(), "status":status, "message":error.message,
                "details":[{"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":error.code,"domain":"llm-relay"}]
            }})),
        )
            .into_response();
        if let Some(id) = error.request_id
            && let Ok(value) = HeaderValue::from_str(&id.to_string())
        {
            response.headers_mut().insert("x-request-id", value);
        }
        response
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct GeminiQuery {
    key: Option<String>,
    alt: Option<String>,
    page_size: Option<usize>,
    page_token: Option<String>,
}

impl GeminiQuery {
    fn parse(query: Result<Query<Self>, QueryRejection>) -> crate::error::Result<Self> {
        query
            .map(|Query(query)| query)
            .map_err(|_| AppError::bad_request("查询参数无效"))
    }

    fn require_json(&self) -> crate::error::Result<()> {
        if self.alt.as_deref().is_some_and(|alt| alt != "json") {
            return Err(AppError::bad_request("此操作仅支持 JSON 响应"));
        }
        Ok(())
    }
}

async fn authenticate(
    state: &AppState,
    headers: &HeaderMap,
    query: &GeminiQuery,
    peer: SocketAddr,
) -> crate::error::Result<Identity> {
    let mut credential = query.key.as_deref();
    for name in ["x-goog-api-key", "authorization", "x-api-key"] {
        for value in headers.get_all(name) {
            let value = value.to_str().map_err(|_| AppError::unauthorized())?;
            let value = if name == "authorization" {
                value
                    .strip_prefix("Bearer ")
                    .ok_or_else(AppError::unauthorized)?
            } else {
                value
            };
            if credential.is_some_and(|credential| credential != value) {
                return Err(AppError::unauthorized());
            }
            credential = Some(value);
        }
    }
    identity_with_key(state, credential.ok_or_else(AppError::unauthorized)?, peer).await
}

fn metadata(model: &Model) -> Value {
    let mut methods = vec!["generateContent"];
    if model
        .capabilities
        .as_array()
        .is_some_and(|capabilities| capabilities.iter().any(|capability| capability == "stream"))
    {
        methods.push("streamGenerateContent");
    }
    json!({
        "name":format!("models/{}",model.name),
        "baseModelId":model.name,
        "displayName":model.name,
        "inputTokenLimit":model.config["context_window"].as_u64().unwrap_or(128000),
        "outputTokenLimit":model.config["max_output_tokens"].as_u64().unwrap_or(4096),
        "supportedGenerationMethods":methods
    })
}

pub(super) async fn model_list(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    query: Result<Query<GeminiQuery>, QueryRejection>,
) -> Result<Json<Value>, GeminiError> {
    let query = GeminiQuery::parse(query)?;
    let identity = authenticate(&state, &headers, &query, peer).await?;
    query.require_json()?;
    let page_size = query.page_size.unwrap_or(50);
    if !(1..=1000).contains(&page_size) {
        return Err(AppError::bad_request("pageSize 必须介于 1 与 1000 之间").into());
    }
    let cursor = match query.page_token.filter(|token| !token.is_empty()) {
        Some(token) => {
            let decoded = (token.len() <= 1024)
                .then(|| URL_SAFE_NO_PAD.decode(token))
                .and_then(Result::ok)
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .filter(|name| !name.is_empty() && name.len() <= 200)
                .ok_or_else(|| AppError::bad_request("pageToken 无效"))?;
            Some(decoded)
        }
        None => None,
    };
    let rows = sqlx::query_as::<_, Model>(
        "SELECT * FROM listed_models WHERE ($1::text IS NULL OR name > $1) ORDER BY name",
    )
    .bind(cursor)
    .fetch_all(&state.pool)
    .await?;
    let mut visible = rows
        .into_iter()
        .filter(|model| model_allowed(identity.key.as_ref(), &model.name))
        .filter(|model| model.config["image_generation"]["provider"] != "openai");
    let page = visible.by_ref().take(page_size).collect::<Vec<_>>();
    let mut response = json!({"models":page.iter().map(metadata).collect::<Vec<_>>()});
    if visible.next().is_some()
        && let Some(last) = page.last()
    {
        response["nextPageToken"] = json!(URL_SAFE_NO_PAD.encode(&last.name));
    }
    Ok(Json(response))
}

pub(super) async fn model_get(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(name): Path<String>,
    headers: HeaderMap,
    query: Result<Query<GeminiQuery>, QueryRejection>,
) -> Result<Json<Value>, GeminiError> {
    let query = GeminiQuery::parse(query)?;
    let identity = authenticate(&state, &headers, &query, peer).await?;
    query.require_json()?;
    if !model_allowed(identity.key.as_ref(), &name) {
        return Err(AppError::forbidden().into());
    }
    let model = sqlx::query_as::<_, Model>("SELECT * FROM models WHERE name=$1 AND enabled")
        .bind(name)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(AppError::not_found)?;
    if model.config["image_generation"]["provider"] == "openai" {
        return Err(AppError::not_found().into());
    }
    Ok(Json(metadata(&model)))
}

pub(super) async fn generate(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(resource): Path<String>,
    headers: HeaderMap,
    query: Result<Query<GeminiQuery>, QueryRejection>,
    request: Request,
) -> Result<Response, GeminiError> {
    let query = GeminiQuery::parse(query)?;
    let identity = authenticate(&state, &headers, &query, peer).await?;
    let (model, method) = resource.rsplit_once(':').ok_or_else(AppError::not_found)?;
    let streaming = match method {
        "generateContent" => {
            query.require_json()?;
            false
        }
        "streamGenerateContent" => {
            if query.alt.as_deref() != Some("sse") {
                return Err(AppError::bad_request("streamGenerateContent 仅支持 alt=sse").into());
            }
            true
        }
        _ => {
            return Err(AppError::new(
                StatusCode::NOT_IMPLEMENTED,
                "unsupported_protocol_feature",
                "此 Gemini 方法尚未实现；支持 generateContent 和 streamGenerateContent?alt=sse",
            )
            .into());
        }
    };
    let input = image_input::read(request, false).await?;
    let image_input::Input {
        mut body,
        permit,
        size,
    } = input;
    let object = body
        .as_object_mut()
        .ok_or_else(|| AppError::bad_request("请求必须是 JSON 对象"))?;
    object.insert("model".into(), json!(model));
    object.insert("stream".into(), json!(streaming));
    relay(
        state,
        identity,
        headers,
        image_input::Input { body, permit, size },
        Protocol::Gemini,
        peer,
    )
    .await
    .map_err(Into::into)
}
