use crate::{
    error::{AppError, Result},
    models::{ApiKey, Prices, User},
};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

pub const MICROS_PER_DOLLAR: i64 = 1_000_000;
pub const PPM: i64 = 1_000_000;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
}

pub fn price(usage: &Usage, prices: &Prices, rate_ppm: i64) -> Result<i64> {
    if rate_ppm < 0
        || [
            prices.input,
            prices.output,
            prices.cache_read,
            prices.cache_write,
        ]
        .iter()
        .any(|v| *v < 0)
    {
        return Err(AppError::bad_request("价格和倍率不得为负数"));
    }
    let pairs = [
        (usage.input_tokens, prices.input),
        (usage.output_tokens, prices.output),
        (usage.cache_read_tokens, prices.cache_read),
        (usage.cache_write_tokens, prices.cache_write),
    ];
    let mut numerator = 0i128;
    for (count, cost) in pairs {
        numerator = numerator
            .checked_add(i128::from(count) * i128::from(cost))
            .ok_or_else(|| AppError::bad_request("计费数值溢出"))?;
    }
    numerator = numerator
        .checked_mul(i128::from(rate_ppm))
        .ok_or_else(|| AppError::bad_request("计费数值溢出"))?;
    let denominator = i128::from(PPM) * i128::from(PPM);
    let rounded = numerator / denominator + i128::from(numerator % denominator != 0);
    i64::try_from(rounded).map_err(|_| AppError::bad_request("计费数值超出允许范围"))
}

pub struct Reservation<'a> {
    pub user_id: Uuid,
    pub api_key_id: Option<Uuid>,
    pub model: &'a str,
    pub protocol: &'a str,
    pub request_hash: &'a str,
    pub idempotency_key: Option<&'a str>,
    pub amount_micros: i64,
    pub price_snapshot: Value,
    pub metadata: Value,
    pub model_concurrency: i64,
}

pub async fn reserve(pool: &PgPool, r: Reservation<'_>) -> Result<Uuid> {
    if r.amount_micros < 0 || r.model_concurrency < 1 {
        return Err(AppError::bad_request("预留额度或并发配置无效"));
    }
    let mut tx = pool.begin().await?;
    // One lock for each model gives an exact single-instance admission boundary.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 107))")
        .bind(r.model)
        .execute(&mut *tx)
        .await?;
    let user = sqlx::query_as::<_, User>("SELECT * FROM users WHERE id=$1 FOR UPDATE")
        .bind(r.user_id)
        .fetch_one(&mut *tx)
        .await?;
    if !user.enabled {
        return Err(AppError::unauthorized());
    }
    if let Some(idempotency) = r.idempotency_key {
        let existing: Option<(Uuid, String)> = sqlx::query_as(
            "SELECT id,request_hash FROM requests WHERE user_id=$1 AND idempotency_key=$2",
        )
        .bind(r.user_id)
        .bind(idempotency)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((id, hash)) = existing {
            let code = if hash == r.request_hash {
                "idempotency_replayed"
            } else {
                "idempotency_conflict"
            };
            return Err(AppError::new(
                StatusCode::CONFLICT,
                code,
                format!("该幂等键已处理；请求 ID：{id}"),
            ));
        }
    }
    if user.balance_micros - user.reserved_micros < r.amount_micros {
        return Err(AppError::new(
            StatusCode::PAYMENT_REQUIRED,
            "insufficient_balance",
            "可用余额不足以预留本次请求额度",
        ));
    }
    let active_user: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM requests WHERE user_id=$1 AND status IN ('reserved','streaming')",
    )
    .bind(r.user_id)
    .fetch_one(&mut *tx)
    .await?;
    if active_user >= i64::from(user.concurrency) {
        return Err(limited("用户并发已达上限"));
    }
    let active_model: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM requests WHERE model=$1 AND status IN ('reserved','streaming')",
    )
    .bind(r.model)
    .fetch_one(&mut *tx)
    .await?;
    if active_model >= r.model_concurrency {
        return Err(limited("模型并发已达上限"));
    }
    if let Some(id) = r.api_key_id {
        let key = sqlx::query_as::<_, ApiKey>(
            "SELECT * FROM api_keys WHERE id=$1 AND user_id=$2 FOR UPDATE",
        )
        .bind(id)
        .bind(r.user_id)
        .fetch_one(&mut *tx)
        .await?;
        if !key.enabled
            || key.revoked_at.is_some()
            || key.expires_at.is_some_and(|e| e <= chrono::Utc::now())
        {
            return Err(AppError::unauthorized());
        }
        if key.quota_micros.is_some_and(|q| {
            i128::from(key.used_micros)
                + i128::from(key.reserved_micros)
                + i128::from(r.amount_micros)
                > i128::from(q)
        }) {
            return Err(AppError::new(
                StatusCode::PAYMENT_REQUIRED,
                "key_quota_exceeded",
                "密钥额度不足",
            ));
        }
        let counts:(i64,i64)=sqlx::query_as("SELECT count(*) FILTER(WHERE status IN ('reserved','streaming')),count(*) FILTER(WHERE created_at>now()-interval '60 seconds') FROM requests WHERE api_key_id=$1 AND (status IN ('reserved','streaming') OR created_at>now()-interval '60 seconds')").bind(id).fetch_one(&mut *tx).await?;
        if key.concurrency > 0 && counts.0 >= i64::from(key.concurrency) {
            return Err(limited("密钥并发已达上限"));
        }
        if counts.1 >= i64::from(key.rpm) {
            return Err(limited("密钥每分钟请求数已达上限"));
        }
        sqlx::query(
            "UPDATE api_keys SET reserved_micros=reserved_micros+$1,last_used_at=now() WHERE id=$2",
        )
        .bind(r.amount_micros)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("UPDATE users SET reserved_micros=reserved_micros+$1 WHERE id=$2")
        .bind(r.amount_micros)
        .bind(r.user_id)
        .execute(&mut *tx)
        .await?;
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO requests(id,user_id,api_key_id,model,protocol,status,idempotency_key,request_hash,reserved_micros,price_snapshot,metadata) VALUES($1,$2,$3,$4,$5,'reserved',$6,$7,$8,$9,$10)")
        .bind(id).bind(r.user_id).bind(r.api_key_id).bind(r.model).bind(r.protocol).bind(r.idempotency_key).bind(r.request_hash).bind(r.amount_micros).bind(r.price_snapshot).bind(r.metadata).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(id)
}

fn limited(message: &str) -> AppError {
    AppError::new(StatusCode::TOO_MANY_REQUESTS, "rate_limited", message)
}

#[derive(FromRow)]
struct ReservedRow {
    user_id: Uuid,
    api_key_id: Option<Uuid>,
    status: String,
    reserved_micros: i64,
}

pub struct Settlement {
    pub status: &'static str,
    pub billed_micros: i64,
    pub cost_micros: i64,
    pub usage: Value,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub ttfb_ms: Option<i32>,
    pub elapsed_ms: i32,
}

pub async fn settle(pool: &PgPool, id: Uuid, result: Settlement) -> Result<()> {
    if !matches!(
        result.status,
        "succeeded" | "failed" | "cancelled" | "uncertain"
    ) || result.billed_micros < 0
        || result.cost_micros < 0
    {
        return Err(AppError::bad_request("结算状态或金额无效"));
    }
    let initial = sqlx::query_as::<_, ReservedRow>(
        "SELECT user_id,api_key_id,status,reserved_micros FROM requests WHERE id=$1",
    )
    .bind(id)
    .fetch_one(pool)
    .await?;
    let mut tx = pool.begin().await?;
    let user = sqlx::query_as::<_, User>("SELECT * FROM users WHERE id=$1 FOR UPDATE")
        .bind(initial.user_id)
        .fetch_one(&mut *tx)
        .await?;
    if let Some(key_id) = initial.api_key_id {
        sqlx::query("SELECT id FROM api_keys WHERE id=$1 FOR UPDATE")
            .bind(key_id)
            .execute(&mut *tx)
            .await?;
    }
    let row = sqlx::query_as::<_, ReservedRow>(
        "SELECT user_id,api_key_id,status,reserved_micros FROM requests WHERE id=$1 FOR UPDATE",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if !matches!(row.status.as_str(), "reserved" | "streaming") {
        return Ok(());
    }
    // Never debit beyond the amount admitted. Record a discrepancy for operators.
    let billed = result.billed_micros.min(row.reserved_micros);
    let discrepancy = result.billed_micros - billed;
    let status = if discrepancy > 0 || result.usage["requires_review"] == true {
        "uncertain"
    } else {
        result.status
    };
    let unbilled = (result.usage["pricing_error"]["user"] != true).then_some(discrepancy);
    let mut usage = result.usage;
    if status == "uncertain"
        && let Some(fields) = usage.as_object_mut()
    {
        fields.insert("requires_review".into(), json!(true));
    }
    let balance = user.balance_micros - billed;
    sqlx::query("UPDATE users SET balance_micros=$1,reserved_micros=reserved_micros-$2,updated_at=now() WHERE id=$3").bind(balance).bind(row.reserved_micros).bind(row.user_id).execute(&mut *tx).await?;
    if let Some(key_id) = row.api_key_id {
        sqlx::query("UPDATE api_keys SET used_micros=used_micros+$1,reserved_micros=reserved_micros-$2 WHERE id=$3").bind(billed).bind(row.reserved_micros).bind(key_id).execute(&mut *tx).await?;
    }
    sqlx::query("UPDATE requests SET status=$1,billed_micros=$2,cost_micros=$3,usage=$4,error_code=$5,error_message=$6,ttfb_ms=$7,elapsed_ms=$8,finished_at=now(),metadata=metadata || $9 WHERE id=$10")
        .bind(status).bind(billed).bind(result.cost_micros).bind(usage).bind(result.error_code).bind(result.error_message).bind(result.ttfb_ms).bind(result.elapsed_ms)
        .bind(json!({"unbilled_micros":unbilled})).bind(id).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO ledger(user_id,request_id,operation_id,kind,amount_micros,balance_after_micros,note) VALUES($1,$2,$3,'usage',$4,$5,$6)")
        .bind(row.user_id).bind(id).bind(id).bind(-billed).bind(balance).bind(format!("模型调用 {id}")).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

#[derive(FromRow, Serialize)]
pub struct SettlementReview {
    request_id: Uuid,
    actor_id: Uuid,
    action: String,
    note: String,
    reviewed_at: chrono::DateTime<chrono::Utc>,
    evidence: Value,
}

pub async fn confirm_estimate(
    pool: &PgPool,
    request_id: Uuid,
    actor_id: Uuid,
    note: &str,
) -> Result<SettlementReview> {
    let note = note.trim();
    if note.is_empty() || note.len() > 1000 || note.contains('\0') {
        return Err(AppError::bad_request(
            "核查依据必填，最多 1000 字节，不能包含空字符",
        ));
    }
    let mut tx = pool.begin().await?;
    if sqlx::query("SELECT id FROM users WHERE id=$1 AND role='admin' AND enabled FOR SHARE")
        .bind(actor_id)
        .fetch_optional(&mut *tx)
        .await?
        .is_none()
    {
        return Err(AppError::forbidden());
    }
    let status: String = sqlx::query_scalar("SELECT status FROM requests WHERE id=$1 FOR UPDATE")
        .bind(request_id)
        .fetch_one(&mut *tx)
        .await?;
    if status != "uncertain" {
        return Err(AppError::conflict("该请求不是已结算的待核查请求"));
    }
    if let Some(existing) = sqlx::query_as::<_, SettlementReview>(
        "SELECT request_id,actor_id,action,note,reviewed_at,evidence FROM settlement_reviews WHERE request_id=$1",
    )
    .bind(request_id)
    .fetch_optional(&mut *tx)
    .await?
    {
        if existing.actor_id != actor_id || existing.note != note {
            return Err(AppError::conflict("已有核查结论，不可替换原核查记录"));
        }
        tx.commit().await?;
        return Ok(existing);
    }
    let review = sqlx::query_as::<_, SettlementReview>(
        "INSERT INTO settlement_reviews(request_id,actor_id,action,note,evidence)
         SELECT r.id,$2,'confirm_estimate',$3,jsonb_build_object(
             'user_id',r.user_id,'status',r.status,'review_reason',r.review_reason,'error_code',r.error_code,
             'stream',r.metadata->'stream','sent_to_upstream',r.metadata->'sent_to_upstream',
             'missing_usage_policy',r.metadata->'missing_usage_policy','finished_at',r.finished_at,
             'reserved_micros',r.reserved_micros,'billed_micros',r.billed_micros,'cost_micros',r.cost_micros,
             'unbilled_micros',r.metadata->'unbilled_micros','usage',r.usage,'price_snapshot',r.price_snapshot,
             'ledger_id',l.id,'ledger_amount_micros',l.amount_micros,
             'attempts',coalesce((SELECT jsonb_agg(jsonb_build_object('attempt',a.attempt,'channel_id',a.channel_id,
                       'status_code',a.status_code,'error_code',a.error_code) ORDER BY a.attempt)
                       FROM request_attempts a WHERE a.request_id=r.id),'[]'::jsonb))
         FROM requests r JOIN ledger l ON l.request_id=r.id AND l.kind='usage' AND l.user_id=r.user_id
             AND l.amount_micros=-r.billed_micros
         WHERE r.id=$1 AND r.finished_at IS NOT NULL
         RETURNING request_id,actor_id,action,note,reviewed_at,evidence",
    )
    .bind(request_id)
    .bind(actor_id)
    .bind(note)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::conflict("原用量账本缺失或与已入账金额不一致，无法确认"))?;
    sqlx::query(
        "INSERT INTO audit_events(actor_id,action,target,details) VALUES($1,'settlement.confirm_estimate',$2,$3)",
    )
    .bind(actor_id)
    .bind(request_id.to_string())
    .bind(json!({"note":note,"ledger_id":review.evidence["ledger_id"],"billed_micros":review.evidence["billed_micros"],"review_reason":review.evidence["review_reason"]}))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(review)
}

pub async fn adjust(
    pool: &PgPool,
    user_id: Uuid,
    actor: Uuid,
    operation_id: Uuid,
    amount: i64,
    note: &str,
) -> Result<i64> {
    if amount == 0 || note.trim().is_empty() || note.len() > 1000 {
        return Err(AppError::bad_request(
            "金额不得为零，备注长度为 1–1000 字节",
        ));
    }
    let mut tx = pool.begin().await?;
    let user = sqlx::query_as::<_, User>("SELECT * FROM users WHERE id=$1 FOR UPDATE")
        .bind(user_id)
        .fetch_one(&mut *tx)
        .await?;
    let existing: Option<(Uuid, i64, i64, String)> = sqlx::query_as(
        "SELECT user_id,amount_micros,balance_after_micros,kind FROM ledger WHERE operation_id=$1",
    )
    .bind(operation_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((owner, previous, balance, kind)) = existing {
        if owner != user_id || previous != amount || kind != "adjustment" {
            return Err(AppError::conflict("幂等操作参数不一致"));
        }
        return Ok(balance);
    }
    let balance = user
        .balance_micros
        .checked_add(amount)
        .ok_or_else(|| AppError::bad_request("金额超出允许范围"))?;
    if balance < user.reserved_micros {
        return Err(AppError::conflict("扣减金额超过可用余额"));
    }
    sqlx::query("UPDATE users SET balance_micros=$1,updated_at=now() WHERE id=$2")
        .bind(balance)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO ledger(user_id,operation_id,kind,amount_micros,balance_after_micros,note,actor_id) VALUES($1,$2,'adjustment',$3,$4,$5,$6)").bind(user_id).bind(operation_id).bind(amount).bind(balance).bind(note.trim()).bind(actor).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(balance)
}

pub async fn topup_all(
    pool: &PgPool,
    actor: Uuid,
    operation_id: Uuid,
    amount: i64,
    note: &str,
    expected_count: i64,
) -> Result<i64> {
    let note = note.trim();
    if amount <= 0 || expected_count <= 0 {
        return Err(AppError::bad_request("每人充值金额和确认人数必须大于零"));
    }
    if note.is_empty() || note.len() > 1000 || note.contains('\0') {
        return Err(AppError::bad_request(
            "充值备注须为 1–1000 字节，不能包含空字符",
        ));
    }
    let mut tx = pool.begin().await?;
    let claimed = sqlx::query(
        "INSERT INTO wallet_topup_batches(operation_id,actor_id,amount_micros,note,recipient_count)
         VALUES($1,$2,$3,$4,$5) ON CONFLICT (operation_id) DO NOTHING",
    )
    .bind(operation_id)
    .bind(actor)
    .bind(amount)
    .bind(note)
    .bind(expected_count)
    .execute(&mut *tx)
    .await?;
    if claimed.rows_affected() == 0 {
        let count: Option<i64> = sqlx::query_scalar(
            "SELECT recipient_count FROM wallet_topup_batches WHERE operation_id=$1 AND actor_id=$2
             AND amount_micros=$3 AND note=$4 AND recipient_count=$5",
        )
        .bind(operation_id)
        .bind(actor)
        .bind(amount)
        .bind(note)
        .bind(expected_count)
        .fetch_optional(&mut *tx)
        .await?;
        return count.ok_or_else(|| AppError::conflict("该批次已使用，充值参数不一致"));
    }
    let entries = sqlx::query(
        "WITH recipients AS MATERIALIZED (SELECT id FROM users ORDER BY id FOR NO KEY UPDATE),
         credited AS (
             UPDATE users u SET balance_micros=u.balance_micros+$1,updated_at=now()
             FROM recipients r WHERE u.id=r.id AND (SELECT count(*) FROM recipients)=$2
             RETURNING u.id,u.balance_micros
         )
         INSERT INTO ledger(user_id,operation_id,kind,amount_micros,balance_after_micros,note,actor_id,topup_batch_id)
         SELECT id,gen_random_uuid(),'adjustment',$1,balance_micros,$3,$4,$5 FROM credited",
    )
    .bind(amount)
    .bind(expected_count)
    .bind(note)
    .bind(actor)
    .bind(operation_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| match &error {
        sqlx::Error::Database(db) if db.code().as_deref() == Some("22003") => {
            AppError::bad_request("有账户的余额将超出允许范围，本批次未入账")
        }
        _ => AppError::from(error),
    })?;
    if entries.rows_affected() != expected_count as u64 {
        return Err(AppError::new(
            StatusCode::CONFLICT,
            "recipient_count_changed",
            "用户总数已变化，本批次未入账，请重新核对人数和总额",
        ));
    }
    tx.commit().await?;
    Ok(expected_count)
}

pub async fn redeem(pool: &PgPool, user_id: Uuid, code_hash: &str) -> Result<i64> {
    let mut tx = pool.begin().await?;
    let user = sqlx::query_as::<_, User>("SELECT * FROM users WHERE id=$1 FOR UPDATE")
        .bind(user_id)
        .fetch_one(&mut *tx)
        .await?;
    let code:Option<(Uuid,i64,Option<Uuid>,bool)>=sqlx::query_as("SELECT id,amount_micros,used_by,(expires_at IS NOT NULL AND expires_at<=now()) AS expired FROM redemption_codes WHERE code_hash=$1 AND revoked_at IS NULL FOR UPDATE").bind(code_hash).fetch_optional(&mut *tx).await?;
    let (id, amount, used, expired) = code.ok_or_else(|| AppError::bad_request("兑换码无效"))?;
    if used.is_some() || expired {
        return Err(AppError::conflict("兑换码已使用或已过期"));
    }
    let balance = user
        .balance_micros
        .checked_add(amount)
        .ok_or_else(|| AppError::bad_request("余额超出允许范围"))?;
    sqlx::query("UPDATE redemption_codes SET used_by=$1,used_at=now() WHERE id=$2")
        .bind(user_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE users SET balance_micros=$1,updated_at=now() WHERE id=$2")
        .bind(balance)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO ledger(user_id,operation_id,kind,amount_micros,balance_after_micros,note,actor_id) VALUES($1,$2,'redeem',$3,$4,$5,$1)").bind(user_id).bind(id).bind(amount).bind(balance).bind(format!("兑换码 {id}")).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(balance)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn billing_is_exact_across_categories_and_rounds_only_total() {
        let prices = Prices {
            input: 3_000_000,
            output: 15_000_000,
            cache_read: 300_000,
            cache_write: 3_750_000,
        };
        let usage = Usage {
            input_tokens: 1000,
            output_tokens: 200,
            cache_read_tokens: 4000,
            cache_write_tokens: 100,
        };
        assert_eq!(price(&usage, &prices, 1_100_000).unwrap(), 8333);
        assert_eq!(price(&usage, &prices, 0).unwrap(), 0);
        let fractional = Prices {
            input: 1,
            output: 1,
            cache_read: 1,
            cache_write: 1,
        };
        assert_eq!(
            price(
                &Usage {
                    input_tokens: 1,
                    output_tokens: 1,
                    ..Default::default()
                },
                &fractional,
                PPM
            )
            .unwrap(),
            1
        );
    }
    #[test]
    fn billing_rejects_negative_and_overflow() {
        assert!(
            price(
                &Usage::default(),
                &Prices {
                    input: -1,
                    ..Default::default()
                },
                PPM
            )
            .is_err()
        );
        assert!(
            price(
                &Usage {
                    input_tokens: u64::MAX,
                    ..Default::default()
                },
                &Prices {
                    input: i64::MAX,
                    ..Default::default()
                },
                i64::MAX
            )
            .is_err()
        );
    }
}
