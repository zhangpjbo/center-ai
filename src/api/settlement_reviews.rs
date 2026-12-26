use crate::{
    auth, billing,
    error::{AppError, Result},
    state::AppState,
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::HeaderMap,
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/settlement-reviews", get(list))
        .route("/api/settlement-reviews/{id}", post(confirm))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    status: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
}

async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(page): Query<Page>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, false)
        .await?
        .require_admin()?;
    let confirmed = match page.status.as_deref().unwrap_or("pending") {
        "pending" => false,
        "confirmed" => true,
        _ => return Err(AppError::bad_request("核查状态必须是 pending 或 confirmed")),
    };
    let limit = page.limit.unwrap_or(30).clamp(1, 200);
    let offset = (page.page.unwrap_or(1).clamp(1, 1_000_000) - 1) * limit;
    let result = sqlx::query_scalar(
        "WITH matching AS NOT MATERIALIZED (
            SELECT r.id AS request_id, r.user_id, r.model, r.protocol, r.status, r.review_reason,
                r.metadata->'stream' AS stream, r.usage->>'source' AS usage_source,
                r.reserved_micros, r.billed_micros, r.cost_micros, r.metadata->'unbilled_micros' AS unbilled_micros,
                r.error_code, r.created_at, r.finished_at, to_jsonb(sr) AS review,
                CASE WHEN sr.request_id IS NULL THEN 'pending' ELSE 'confirmed' END AS review_status
            FROM requests r LEFT JOIN settlement_reviews sr ON sr.request_id=r.id
            WHERE r.status='uncertain' AND (sr.request_id IS NOT NULL)=$1
        ), page AS (SELECT * FROM matching ORDER BY created_at DESC,request_id DESC LIMIT $2 OFFSET $3)
        SELECT jsonb_build_object('items',coalesce((SELECT jsonb_agg(to_jsonb(page) ORDER BY created_at DESC,request_id DESC) FROM page),'[]'::jsonb),
                                  'total',(SELECT count(*) FROM matching))",
    )
    .bind(confirmed)
    .bind(limit)
    .bind(offset)
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(result))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    action: String,
    note: String,
}

async fn confirm(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(input): Json<Decision>,
) -> Result<Json<Value>> {
    let principal = auth::session(&state, &headers, true).await?;
    principal.require_admin()?;
    if input.action != "confirm_estimate" {
        return Err(AppError::bad_request("仅支持确认原入账金额"));
    }
    let review = billing::confirm_estimate(&state.pool, id, principal.user.id, &input.note).await?;
    Ok(Json(json!({"review":review})))
}
