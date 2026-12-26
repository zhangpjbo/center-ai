use crate::{
    auth,
    error::{AppError, Result},
    state::AppState,
};
use axum::{
    Router,
    extract::{Query, State},
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use super::operations::{LOG_WHERE, LogMode, log_access};

pub fn router() -> Router<AppState> {
    Router::new().route("/api/export", get(export))
}
#[derive(Deserialize)]
struct Export {
    kind: String,
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
    user_id: Option<Uuid>,
    query: Option<String>,
    model: Option<String>,
    status: Option<String>,
    api_key_id: Option<Uuid>,
    channel_id: Option<Uuid>,
    ledger_type: Option<String>,
    filter: Option<String>,
    mode: Option<LogMode>,
    stream: Option<bool>,
}
fn cell(value: &Value) -> String {
    let mut text = match value {
        Value::String(v) => v.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    };
    if text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        text.insert(0, '\'');
    }
    format!("\"{}\"", text.replace('"', "\"\""))
}
async fn export(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(input): Query<Export>,
) -> Result<Response> {
    let p = auth::session(&state, &headers, false).await?;
    let access = log_access(&p, input.user_id, input.mode)?;
    if !access.admin && input.channel_id.is_some() {
        return Err(AppError::forbidden());
    }
    let scope = access.owner;
    let from = input
        .from
        .unwrap_or_else(|| Utc::now() - Duration::days(30));
    let to = input.to.unwrap_or_else(Utc::now);
    if from > to
        || (input.kind != "ledger" && to - from > Duration::days(366))
        || input.query.as_ref().is_some_and(|q| q.len() > 200)
    {
        return Err(AppError::bad_request(
            "导出日期范围最多一年，搜索内容不超过 200 字节",
        ));
    }
    let timezone: Option<String> =
        sqlx::query_scalar("SELECT value->>'timezone' FROM settings WHERE key='site'")
            .fetch_optional(&state.pool)
            .await?
            .flatten();
    let timezone = timezone.unwrap_or_else(|| "Asia/Shanghai".into());
    let columns: &[&str];
    let rows: Vec<Value>;
    match input.kind.as_str() {
        "logs" => {
            columns = &[
                "id",
                "created_at",
                "model",
                "reasoning_effort",
                "status",
                "stream",
                "review_status",
                "billed_micros",
                "ttfb_ms",
                "elapsed_ms",
                "usage",
            ];
            let extra = super::operations::log_filter_sql(input.filter.as_deref())?;
            let query = format!(
                "SELECT jsonb_build_object('id',r.id,'created_at',r.created_at,'model',r.model,'reasoning_effort',coalesce(r.metadata->>'reasoning_effort',lower(nullif(r.metadata->'request_body'->'reasoning'->>'effort','')),lower(nullif(r.metadata->'request_body'->>'reasoning_effort','')),lower(nullif(r.metadata->'request_body'->'output_config'->>'effort',''))),'status',r.status,'stream',r.metadata->'stream','review_status',CASE WHEN sr.request_id IS NOT NULL THEN 'confirmed' WHEN r.status='uncertain' THEN 'pending' END,'billed_micros',r.billed_micros,'ttfb_ms',r.ttfb_ms,'elapsed_ms',r.elapsed_ms,'usage',r.usage) FROM requests r LEFT JOIN settlement_reviews sr ON sr.request_id=r.id WHERE {LOG_WHERE} AND ({extra}) ORDER BY r.created_at DESC,r.id DESC LIMIT 10001"
            );
            rows = sqlx::query_scalar(&query)
                .bind(scope)
                .bind(from)
                .bind(to)
                .bind(&input.model)
                .bind(&input.status)
                .bind(&input.query)
                .bind(input.api_key_id)
                .bind(input.channel_id)
                .bind(access.admin)
                .bind(input.stream)
                .fetch_all(&state.pool)
                .await?;
        }
        "ledger" => {
            columns = &[
                "id",
                "created_at",
                "kind",
                "amount_micros",
                "balance_after_micros",
                "note",
            ];
            rows=sqlx::query_scalar("SELECT to_jsonb(l) FROM ledger l WHERE ($1::uuid IS NULL OR user_id=$1) AND created_at>=$2 AND created_at<$3 AND ($4::text IS NULL OR note ILIKE '%'||$4||'%') AND ($5::text IS NULL OR kind=$5 OR ($5='recharge' AND kind IN ('redeem','payment')) OR ($5='adjustment_group' AND kind IN ('adjustment','refund'))) ORDER BY id DESC LIMIT 10001").bind(scope).bind(from).bind(to).bind(&input.query).bind(&input.ledger_type).fetch_all(&state.pool).await?;
        }
        "keys" => {
            columns = &[
                "api_key_id",
                "name",
                "requests",
                "succeeded",
                "input_tokens",
                "output_tokens",
                "cache_read_tokens",
                "cache_write_tokens",
                "billed_micros",
                "ttfb_ms",
            ];
            rows=sqlx::query_scalar("SELECT jsonb_build_object('api_key_id',r.api_key_id,'name',max(k.name),'requests',count(*),'succeeded',count(*) FILTER(WHERE r.status='succeeded'),'input_tokens',coalesce(sum((coalesce(r.usage->'tokens',r.usage)->>'input_tokens')::bigint),0),'output_tokens',coalesce(sum((coalesce(r.usage->'tokens',r.usage)->>'output_tokens')::bigint),0),'cache_read_tokens',coalesce(sum((coalesce(r.usage->'tokens',r.usage)->>'cache_read_tokens')::bigint),0),'cache_write_tokens',coalesce(sum((coalesce(r.usage->'tokens',r.usage)->>'cache_write_tokens')::bigint),0),'billed_micros',sum(r.billed_micros),'ttfb_ms',avg(r.ttfb_ms)) FROM requests r LEFT JOIN api_keys k ON k.id=r.api_key_id WHERE ($1::uuid IS NULL OR r.user_id=$1) AND r.created_at>=$2 AND r.created_at<$3 AND ($4::text IS NULL OR k.name ILIKE '%'||$4||'%') GROUP BY r.api_key_id ORDER BY sum(r.billed_micros) DESC LIMIT 10001").bind(scope).bind(from).bind(to).bind(&input.query).fetch_all(&state.pool).await?;
        }
        "daily" => {
            columns = &["day", "model", "requests", "succeeded", "billed_micros"];
            rows=sqlx::query_scalar("SELECT jsonb_build_object('day',(created_at AT TIME ZONE $5)::date,'model',model,'requests',count(*),'succeeded',count(*) FILTER(WHERE status='succeeded'),'billed_micros',sum(billed_micros)) FROM requests WHERE ($1::uuid IS NULL OR user_id=$1) AND created_at>=$2 AND created_at<$3 AND ($4::text IS NULL OR model ILIKE '%'||$4||'%') GROUP BY (created_at AT TIME ZONE $5)::date,model ORDER BY (created_at AT TIME ZONE $5)::date DESC,model LIMIT 10001").bind(scope).bind(from).bind(to).bind(&input.query).bind(&timezone).fetch_all(&state.pool).await?;
        }
        _ => {
            return Err(AppError::bad_request(
                "导出类型为 logs、ledger、keys 或 daily",
            ));
        }
    }
    if rows.len() > 10000 {
        return Err(AppError::bad_request(
            "结果超过 10000 条，请缩小导出日期或筛选范围",
        ));
    }
    let mut csv = String::from("\u{feff}");
    csv.push_str(&columns.join(","));
    csv.push_str("\r\n");
    for row in rows {
        csv.push_str(
            &columns
                .iter()
                .map(|field| cell(&row[*field]))
                .collect::<Vec<_>>()
                .join(","),
        );
        csv.push_str("\r\n");
    }
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".into()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=relay-{}.csv", input.kind),
            ),
        ],
        csv,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn spreadsheet_formulas_are_escaped() {
        assert_eq!(
            cell(&json!("=IMPORTXML(\"secret\")")),
            "\"'=IMPORTXML(\"\"secret\"\")\""
        );
        assert_eq!(cell(&json!("plain")), "\"plain\"");
    }
}
