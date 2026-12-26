use crate::{
    auth,
    error::{AppError, Result},
    state::AppState,
};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/assets", get(list).post(upload))
        .route("/api/assets/{id}", get(download).delete(remove))
        .layer(DefaultBodyLimit::max(5 * 1024 * 1024))
}
#[derive(Deserialize)]
struct Upload {
    #[serde(default)]
    shared: bool,
    #[serde(default)]
    name: String,
}
async fn list(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, false).await?;
    let rows:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('id',id,'owner_id',owner_id,'shared',shared,'name',name,'content_type',content_type,'size',octet_length(bytes),'created_at',created_at,'url','/api/assets/'||id::text) FROM assets WHERE owner_id=$1 OR shared ORDER BY created_at DESC LIMIT 100").bind(p.user.id).fetch_all(&state.pool).await?;
    Ok(Json(json!({"items":rows})))
}
async fn upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(input): Query<Upload>,
    body: Bytes,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    if input.shared {
        p.require_admin()?;
    }
    if input.name.len() > 200 || body.is_empty() {
        return Err(AppError::bad_request("图片名称或内容无效"));
    }
    let supplied = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let actual = if body.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if body.starts_with(b"\xff\xd8\xff") {
        "image/jpeg"
    } else if body.len() >= 12 && body.starts_with(b"RIFF") && &body[8..12] == b"WEBP" {
        "image/webp"
    } else {
        return Err(AppError::bad_request("只支持 PNG、JPEG、WebP 图片"));
    };
    if supplied != actual {
        return Err(AppError::bad_request("图片类型与文件内容不一致"));
    }
    let bytes = body.clone();
    let permit = state
        .password_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| {
            AppError::new(
                axum::http::StatusCode::TOO_MANY_REQUESTS,
                "busy",
                "图片正在处理，请稍后重试",
            )
        })?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|_| AppError::bad_request("图片格式无效"))?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(64 * 1024 * 1024);
        reader.limits(limits);
        reader
            .decode()
            .map_err(|_| AppError::bad_request("图片损坏或解码尺寸过大"))?;
        Ok::<_, AppError>(())
    })
    .await
    .map_err(|_| AppError::internal())??;
    let mut tx = state.pool.begin().await?;
    sqlx::query("SELECT id FROM users WHERE id=$1 FOR UPDATE")
        .bind(p.user.id)
        .execute(&mut *tx)
        .await?;
    let total: i64 = sqlx::query_scalar(
        "SELECT coalesce(sum(octet_length(bytes)),0)::bigint FROM assets WHERE owner_id=$1",
    )
    .bind(p.user.id)
    .fetch_one(&mut *tx)
    .await?;
    if total + body.len() as i64 > 50 * 1024 * 1024 {
        return Err(AppError::conflict("图片存储已达到 50 MB 上限"));
    }
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO assets(id,owner_id,shared,name,content_type,bytes) VALUES($1,$2,$3,$4,$5,$6)",
    )
    .bind(id)
    .bind(p.user.id)
    .bind(input.shared)
    .bind(&input.name)
    .bind(actual)
    .bind(body.as_ref())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(
        json!({"item":{"id":id,"owner_id":p.user.id,"name":input.name,"url":format!("/api/assets/{id}"),"content_type":actual,"size":body.len(),"shared":input.shared}}),
    ))
}
async fn download(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    let p = auth::session(&state, &headers, false).await?;
    let (kind, bytes): (String, Vec<u8>) = sqlx::query_as(
        "SELECT content_type,bytes FROM assets WHERE id=$1 AND (owner_id=$2 OR shared)",
    )
    .bind(id)
    .bind(p.user.id)
    .fetch_one(&state.pool)
    .await?;
    Ok((
        [
            (header::CONTENT_TYPE, kind),
            (header::CONTENT_DISPOSITION, "inline".into()),
        ],
        bytes,
    )
        .into_response())
}
async fn remove(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    let p = auth::session(&state, &headers, true).await?;
    let removed = sqlx::query("DELETE FROM assets WHERE id=$1 AND owner_id=$2")
        .bind(id)
        .bind(p.user.id)
        .execute(&state.pool)
        .await?;
    if removed.rows_affected() == 0 {
        return Err(AppError::not_found());
    }
    Ok(Json(json!({"ok":true})))
}
