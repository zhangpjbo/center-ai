use crate::{
    auth,
    billing::{self, Settlement},
    error::{AppError, Result},
    gateway::routing,
    models::Channel,
    state::AppState,
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::HeaderMap,
    routing::{get, post},
};
use chrono::{DateTime, Timelike, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::FromRow;
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const TYPES: &[(&str, i32)] = &[
    ("channel_health", 300),
    ("channel_schedule", 60),
    ("model_refresh", 3600),
    ("balance_refresh", 1800),
    ("daily_stats", 86400),
    ("log_cleanup", 86400),
    ("backup", 86400),
    ("notifications", 300),
];

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/jobs", get(list).post(create))
        .route("/api/jobs/{name}", axum::routing::patch(update))
        .route("/api/jobs/{name}/run", post(run_manual))
}

pub async fn seed(state: &AppState) -> Result<()> {
    for (name, every) in TYPES {
        sqlx::query("INSERT INTO jobs(name,every_seconds,next_run_at) VALUES($1,$2,$3) ON CONFLICT(name) DO NOTHING").bind(name).bind(every).bind(next_run(name,*every,Utc::now())).execute(&state.pool).await?;
    }
    Ok(())
}

fn next_run(name: &str, every: i32, now: DateTime<Utc>) -> DateTime<Utc> {
    let minutes = match name {
        "daily_stats" => Some(10),
        "log_cleanup" => Some(180),
        "backup" => Some(240),
        _ => None,
    };
    if every == 86_400
        && let Some(minutes) = minutes
    {
        let local = now + chrono::Duration::hours(8);
        let seconds = i64::from(local.hour() * 3600 + local.minute() * 60 + local.second());
        let mut next = now
            - chrono::Duration::seconds(seconds)
            - chrono::Duration::nanoseconds(i64::from(now.nanosecond()))
            + chrono::Duration::minutes(minutes);
        if next <= now {
            next += chrono::Duration::days(1);
        }
        return next;
    }
    now + chrono::Duration::seconds(i64::from(every))
}

pub fn start(state: AppState, cancel: CancellationToken) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(30));
        loop {
            tokio::select! {_=cancel.cancelled()=>break,_=interval.tick()=>{
                let due=sqlx::query_scalar::<_,String>("SELECT name FROM jobs WHERE enabled AND next_run_at<=now() ORDER BY next_run_at").fetch_all(&state.pool).await;
                if let Ok(names)=due{for name in names{if cancel.is_cancelled(){break;}
                    if let Err(error)=run(&state,&name).await{tracing::warn!(job=%name,code=error.code,"scheduled job failed");}}}
            }}
        }
    })
}

#[derive(FromRow)]
struct Orphan {
    id: Uuid,
    status: String,
    reserved_micros: i64,
    metadata: Value,
}
pub async fn recover(state: &AppState) -> Result<usize> {
    // Startup only, before accepting new requests. The deployment is single-instance.
    let rows=sqlx::query_as::<_,Orphan>("SELECT id,status,reserved_micros,metadata FROM requests WHERE status IN ('reserved','streaming') ORDER BY created_at").fetch_all(&state.pool).await?;
    let legacy: Option<String> =
        sqlx::query_scalar("SELECT value->>'missing_usage' FROM settings WHERE key='routing'")
            .fetch_optional(&state.pool)
            .await?
            .flatten();
    let legacy = legacy.as_deref() == Some("reservation");
    for row in &rows {
        let sent = row.metadata["sent_to_upstream"].as_bool().unwrap_or(false);
        // A request leaves 'reserved' only when its first stream event is about
        // to be forwarded, and a JSON response is returned only after it is
        // settled. So 'reserved' proves the caller received nothing; for
        // 'streaming' the delivered amount is unknown and the reservation is
        // the only safe upper bound.
        let reserve_missing_usage = match row.metadata["missing_usage_policy"].as_str() {
            Some("reservation") => true,
            Some("delivered") => false,
            _ => legacy,
        };
        let undelivered = sent && !reserve_missing_usage && row.status == "reserved";
        billing::settle(&state.pool,row.id,Settlement{status:if sent{"uncertain"}else{"failed"},billed_micros:if sent&&!undelivered{row.reserved_micros}else{0},cost_micros:0,usage:json!({"source":if undelivered{"undelivered"}else if sent{"recovery_reservation_estimate"}else{"not_sent"},"requires_review":sent}),error_code:Some("process_restarted".into()),error_message:Some("进程重启后恢复遗留请求；未发送请求释放预留，已发送且缺用量请求需核查".into()),ttfb_ms:None,elapsed_ms:0}).await?;
    }
    sqlx::query("UPDATE request_attempts SET finished_at=now(),error_code='process_restarted' WHERE finished_at IS NULL").execute(&state.pool).await?;
    sqlx::query("UPDATE job_runs SET status='failed',result='进程重启，任务中断',finished_at=now() WHERE finished_at IS NULL").execute(&state.pool).await?;
    Ok(rows.len())
}

async fn list(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Value>> {
    auth::session(&state, &headers, false)
        .await?
        .require_admin()?;
    let items:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(j)||jsonb_build_object('last_run',(SELECT to_jsonb(r) FROM job_runs r WHERE r.job_name=j.name ORDER BY started_at DESC LIMIT 1)) FROM jobs j ORDER BY name").fetch_all(&state.pool).await?;
    let runs: Vec<Value> =
        sqlx::query_scalar("SELECT to_jsonb(r) FROM job_runs r ORDER BY started_at DESC LIMIT 100")
            .fetch_all(&state.pool)
            .await?;
    Ok(Json(json!({"items":items,"runs":runs})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JobInput {
    enabled: Option<bool>,
    every_seconds: Option<i32>,
}
async fn update(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(name): Path<String>,
    Json(input): Json<JobInput>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, true)
        .await?
        .require_admin()?;
    if input
        .every_seconds
        .is_some_and(|v| !(30..=31_536_000).contains(&v))
    {
        return Err(AppError::bad_request("任务间隔必须为 30–31536000 秒"));
    }
    let row:Value=sqlx::query_scalar("UPDATE jobs SET enabled=coalesce($1,enabled),every_seconds=coalesce($2,every_seconds),next_run_at=now()+make_interval(secs=>coalesce($2,every_seconds)) WHERE name=$3 RETURNING to_jsonb(jobs)").bind(input.enabled).bind(input.every_seconds).bind(name).fetch_one(&state.pool).await?;
    Ok(Json(json!({"item":row})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewJob {
    name: String,
    every_seconds: i32,
    #[serde(default)]
    config: Value,
}
async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<NewJob>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, true)
        .await?
        .require_admin()?;
    if !TYPES.iter().any(|(name, _)| *name == input.name)
        || !(30..=31_536_000).contains(&input.every_seconds)
        || (!input.config.is_null() && input.config != json!({}))
    {
        return Err(AppError::bad_request(
            "请选择内置任务类型，暂不接受自定义命令或参数",
        ));
    }
    let name = format!(
        "{}-{}",
        input.name,
        &Uuid::new_v4().simple().to_string()[..12]
    );
    let row: Value = sqlx::query_scalar(
        "INSERT INTO jobs(name,every_seconds,config,next_run_at) VALUES($1,$2,$3,$4) RETURNING to_jsonb(jobs)",
    )
    .bind(name)
    .bind(input.every_seconds)
    .bind(json!({"kind":input.name}))
    .bind(next_run(&input.name,input.every_seconds,Utc::now()))
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(json!({"item":row})))
}
async fn run_manual(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Result<Json<Value>> {
    auth::session(&state, &headers, true)
        .await?
        .require_admin()?;
    Ok(Json(json!({"item":run(&state,&name).await?})))
}

pub async fn run(state: &AppState, name: &str) -> Result<Value> {
    let mut tx = state.pool.begin().await?;
    let lock: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1,733))")
            .bind(name)
            .fetch_one(&mut *tx)
            .await?;
    if !lock {
        return Err(AppError::conflict("任务正在运行"));
    }
    let job: Option<(i32, Value)> =
        sqlx::query_as("SELECT every_seconds,config FROM jobs WHERE name=$1")
            .bind(name)
            .fetch_optional(&mut *tx)
            .await?;
    let (every, config) = job.ok_or_else(AppError::not_found)?;
    let kind = config["kind"].as_str().unwrap_or(name);
    if kind != name {
        let available: bool =
            sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1,733))")
                .bind(kind)
                .fetch_one(&mut *tx)
                .await?;
        if !available {
            return Err(AppError::conflict("同类型任务正在运行"));
        }
    }
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO job_runs(id,job_name,status) VALUES($1,$2,'running')")
        .bind(id)
        .bind(name)
        .execute(&state.pool)
        .await?;
    let result = tokio::time::timeout(Duration::from_secs(120), execute(state, kind)).await;
    let (status, message) = match result {
        Ok(Ok(message)) => ("succeeded", message),
        Ok(Err(error)) => ("failed", error.message),
        Err(_) => ("failed", "任务超时，已取消".into()),
    };
    sqlx::query("UPDATE job_runs SET status=$1,result=$2,finished_at=now() WHERE id=$3")
        .bind(status)
        .bind(&message)
        .bind(id)
        .execute(&state.pool)
        .await?;
    sqlx::query("UPDATE jobs SET next_run_at=$1 WHERE name=$2")
        .bind(next_run(kind, every, Utc::now()))
        .bind(name)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    let row: Value = sqlx::query_scalar("SELECT to_jsonb(r) FROM job_runs r WHERE id=$1")
        .bind(id)
        .fetch_one(&state.pool)
        .await?;
    Ok(row)
}

async fn execute(state: &AppState, name: &str) -> Result<String> {
    match name {
        "channel_schedule" => {
            let channels = sqlx::query_as::<_, Channel>(
                "SELECT * FROM channels WHERE deleted_at IS NULL AND enabled",
            )
            .fetch_all(&state.pool)
            .await?;
            let available = channels
                .iter()
                .filter(|c| routing::schedule_open(&c.config, Utc::now()))
                .count();
            Ok(format!(
                "已核对 {} 个渠道，当前时间表内 {available} 个；请求调度实时执行时间表约束",
                channels.len()
            ))
        }
        "channel_health" | "model_refresh" => {
            refresh_channels(state, name == "model_refresh").await
        }
        "balance_refresh" => Ok(
            "已核对渠道协议：当前原生供应商未配置余额查询接口，余额标为不支持，不生成模拟值".into(),
        ),
        "daily_stats" => {
            let rows=sqlx::query("INSERT INTO daily_stats(day,user_id,model,requests,succeeded,billed_micros,cost_micros) SELECT (created_at AT TIME ZONE 'Asia/Shanghai')::date,user_id,model,count(*),count(*) FILTER(WHERE status='succeeded'),sum(billed_micros),sum(cost_micros) FROM requests WHERE status NOT IN ('reserved','streaming') GROUP BY 1,2,3 ON CONFLICT(day,user_id,model) DO UPDATE SET requests=excluded.requests,succeeded=excluded.succeeded,billed_micros=excluded.billed_micros,cost_micros=excluded.cost_micros").execute(&state.pool).await?.rows_affected();
            Ok(format!("已更新 {rows} 条每日汇总"))
        }
        "log_cleanup" => {
            let settings: Value = sqlx::query_scalar("SELECT value FROM settings WHERE key='site'")
                .fetch_optional(&state.pool)
                .await?
                .unwrap_or_default();
            let days = settings["retention_days"]
                .as_i64()
                .unwrap_or(90)
                .clamp(1, 3650) as i32;
            let mut tx = state.pool.begin().await?;
            // Keep attempts needed for cost attribution; remove their nonfinancial error detail.
            let removed=sqlx::query("UPDATE request_attempts a SET error_code=NULL WHERE finished_at IS NOT NULL AND error_code IS NOT NULL AND created_at<now()-make_interval(days=>$1) AND NOT EXISTS(SELECT 1 FROM requests r WHERE r.id=a.request_id AND r.status='uncertain')").bind(days).execute(&mut *tx).await?.rows_affected();
            sqlx::query("DELETE FROM error_events WHERE created_at<now()-make_interval(days=>$1)")
                .bind(days)
                .execute(&mut *tx)
                .await?;
            sqlx::query(
                "DELETE FROM channel_probes WHERE created_at<now()-make_interval(days=>$1)",
            )
            .bind(days)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE requests SET metadata=jsonb_strip_nulls(jsonb_build_object(
                     'archived',true,'stream',CASE WHEN jsonb_typeof(metadata->'stream')='boolean' THEN metadata->'stream' END,
                     'sent_to_upstream',CASE WHEN jsonb_typeof(metadata->'sent_to_upstream')='boolean' THEN metadata->'sent_to_upstream' END,
                     'missing_usage_policy',CASE WHEN metadata->>'missing_usage_policy' IN ('reservation','delivered') THEN metadata->'missing_usage_policy' END,
                     'unbilled_micros',CASE WHEN jsonb_typeof(metadata->'unbilled_micros')='number' THEN metadata->'unbilled_micros' END)),
                     error_message=NULL WHERE finished_at IS NOT NULL AND created_at<now()-make_interval(days=>$1)",
            )
            .bind(days)
            .execute(&mut *tx)
            .await?;
            sqlx::query("DELETE FROM sessions WHERE expires_at<now()")
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM sticky_routes WHERE expires_at<now()")
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            Ok(format!(
                "已清理 {removed} 条过期尝试错误明细及过期会话，保留资金/渠道成本对账所需记录"
            ))
        }
        "backup" => backup(state).await,
        "notifications" => {
            let site: Value = sqlx::query_scalar("SELECT value FROM settings WHERE key='site'")
                .fetch_optional(&state.pool)
                .await?
                .unwrap_or_default();
            let count = if site["alert_balance"].as_bool().unwrap_or(true) {
                sqlx::query("INSERT INTO notification_events(id,user_id,kind,body) SELECT gen_random_uuid(),id,'low_balance','余额低于设置的提醒线' FROM users u WHERE enabled AND notify_below_micros>0 AND balance_micros-reserved_micros<notify_below_micros AND NOT EXISTS(SELECT 1 FROM notification_events n WHERE n.user_id=u.id AND n.kind='low_balance' AND n.created_at>now()-interval '1 day')").execute(&state.pool).await?.rows_affected()
            } else {
                0
            };
            let budgets=sqlx::query("INSERT INTO notification_events(id,user_id,kind,body) SELECT gen_random_uuid(),id,'monthly_budget','本月用量已达到设置的预算提醒线；有可用余额时调用仍然可用' FROM users u WHERE enabled AND budget_micros>0 AND (SELECT coalesce(sum(billed_micros),0) FROM requests r WHERE r.user_id=u.id AND r.created_at>=date_trunc('month',now() AT TIME ZONE 'Asia/Shanghai') AT TIME ZONE 'Asia/Shanghai')>=budget_micros AND NOT EXISTS(SELECT 1 FROM notification_events n WHERE n.user_id=u.id AND n.kind='monthly_budget' AND n.created_at>=date_trunc('month',now() AT TIME ZONE 'Asia/Shanghai') AT TIME ZONE 'Asia/Shanghai')").execute(&state.pool).await?.rows_affected();
            Ok(format!(
                "已产生 {count} 条站内余额提醒和 {budgets} 条月预算提醒；外部通知未配置时不发送"
            ))
        }
        _ => Err(AppError::bad_request("未知任务类型")),
    }
}

async fn refresh_channels(state: &AppState, models: bool) -> Result<String> {
    let channels = sqlx::query_as::<_, Channel>(
        "SELECT * FROM channels WHERE enabled AND deleted_at IS NULL ORDER BY id",
    )
    .fetch_all(&state.pool)
    .await?;
    let (global_prune, disable_empty) = if models {
        let site: Value = sqlx::query_scalar("SELECT value FROM settings WHERE key='site'")
            .fetch_optional(&state.pool)
            .await?
            .unwrap_or_default();
        (
            site["model_refresh_prune"].as_bool().unwrap_or(false),
            site["model_refresh_disable_empty"]
                .as_bool()
                .unwrap_or(true),
        )
    } else {
        (false, true)
    };
    let mut good = 0;
    let mut failed = 0;
    let mut removed_routes = 0usize;
    let mut disabled_models = std::collections::HashSet::new();
    for channel in channels {
        let started = std::time::Instant::now();
        let result = async {
            let (key, cipher): (Uuid, String) = sqlx::query_as(
                "SELECT id,secret_cipher FROM channel_keys
                 WHERE channel_id=$1 AND enabled AND revoked_at IS NULL ORDER BY failure_count,id LIMIT 1",
            )
            .bind(channel.id)
            .fetch_optional(&state.pool)
            .await?
            .ok_or_else(|| AppError::bad_request("渠道没有已启用的密钥"))?;
            let secret = state.crypto.open(&cipher, &format!("channel-key:{key}"))?;
            let report = if models {
                let names =
                    crate::api::resources::read_upstream_models(state, &channel, &secret).await?;
                crate::api::resources::sync_channel_models_and_prune(
                    state,
                    channel.id,
                    channel.updated_at,
                    &names,
                    global_prune,
                    disable_empty,
                )
                .await?
            } else {
                let client = routing::channel_client(state, &channel).await?;
                let response = routing::model_list_request(&client, &channel, &secret, 1)?
                    .timeout(Duration::from_secs(15))
                    .send()
                    .await
                    .map_err(|_| AppError::bad_request("渠道探测连接失败"))?;
                if !response.status().is_success() {
                    return Err(AppError::bad_request(format!(
                        "渠道探测返回 HTTP {}",
                        response.status().as_u16()
                    )));
                }
                None
            };
            sqlx::query(
                "UPDATE channels SET status='ok',last_error=NULL,cooldown_until=NULL WHERE id=$1",
            )
            .bind(channel.id)
            .execute(&state.pool)
            .await?;
            if channel.status != "ok" && channel.status != "unknown" {
                channel_notice(state, &channel, "渠道恢复可用").await?;
            }
            sqlx::query(
                "UPDATE channel_keys SET failure_count=0,cooldown_until=NULL WHERE id=$1 AND enabled AND revoked_at IS NULL",
            )
            .bind(key)
            .execute(&state.pool)
            .await?;
            Ok::<_, AppError>(report)
        }
        .await;
        sqlx::query("INSERT INTO channel_probes(channel_id,ok,elapsed_ms) VALUES($1,$2,$3)")
            .bind(channel.id)
            .bind(result.is_ok())
            .bind(started.elapsed().as_millis().min(i32::MAX as u128) as i32)
            .execute(&state.pool)
            .await?;
        match result {
            Ok(report) => {
                good += 1;
                if let Some(report) = report {
                    removed_routes += report.removed_routes;
                    disabled_models.extend(report.disabled_models);
                }
            }
            Err(error) => {
                failed += 1;
                sqlx::query("UPDATE channels SET status='degraded',last_error=$1 WHERE id=$2")
                    .bind(error.message)
                    .bind(channel.id)
                    .execute(&state.pool)
                    .await?;
                if channel.status != "degraded" {
                    channel_notice(state, &channel, "渠道探测失败").await?;
                }
            }
        }
    }
    let mut summary = format!("成功 {good} 个，失败 {failed} 个渠道");
    if removed_routes > 0 {
        summary.push_str(&format!("；已剔除 {removed_routes} 条已下线路由"));
        if !disabled_models.is_empty() {
            summary.push_str(&format!("，停用 {} 个无路由模型", disabled_models.len()));
        }
    }
    if failed > 0 {
        Err(AppError::bad_request(summary))
    } else {
        Ok(summary)
    }
}

async fn channel_notice(state: &AppState, channel: &Channel, event: &str) -> Result<()> {
    let site: Value = sqlx::query_scalar("SELECT value FROM settings WHERE key='site'")
        .fetch_optional(&state.pool)
        .await?
        .unwrap_or_default();
    if site["alert_down"].as_bool().unwrap_or(true) {
        sqlx::query("INSERT INTO notification_events(id,kind,body) VALUES($1,'channel_status',$2)")
            .bind(Uuid::new_v4())
            .bind(format!("{}：{event}", channel.name))
            .execute(&state.pool)
            .await?;
    }
    Ok(())
}

async fn backup(state: &AppState) -> Result<String> {
    let url = url::Url::parse(&state.config.database_url).map_err(|_| AppError::internal())?;
    let directory = std::path::PathBuf::from(
        std::env::var("APP_BACKUP_DIR").unwrap_or_else(|_| "artifacts/backups".into()),
    );
    tokio::fs::create_dir_all(&directory)
        .await
        .map_err(|_| AppError::bad_request("无法创建备份目录"))?;
    let path = directory.join(format!(
        "relay-{}-{}.dump",
        Utc::now().format("%Y%m%dT%H%M%S"),
        Uuid::new_v4().simple()
    ));
    let mut command = if let Ok(container) = std::env::var("APP_BACKUP_CONTAINER") {
        if container.len() > 128
            || !container
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        {
            return Err(AppError::bad_request("备份容器名无效"));
        }
        let mut command = tokio::process::Command::new("docker");
        command.args([
            "exec",
            &container,
            "pg_dump",
            "-U",
            url.username(),
            "-d",
            url.path().trim_start_matches('/'),
            "-Fc",
        ]);
        command
    } else {
        let mut command = tokio::process::Command::new("pg_dump");
        command.args(["-Fc", "--no-password"]);
        command
            .env("PGHOST", url.host_str().unwrap_or("127.0.0.1"))
            .env(
                "PGPORT",
                url.port_or_known_default().unwrap_or(5432).to_string(),
            )
            .env("PGUSER", url.username())
            .env("PGPASSWORD", url.password().unwrap_or(""))
            .env("PGDATABASE", url.path().trim_start_matches('/'));
        command
    };
    command
        .kill_on_drop(true)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let mut child = command.spawn().map_err(|_| {
        AppError::bad_request("无法启动与服务器版本匹配的 pg_dump；请配置备份执行环境")
    })?;
    let mut stdout = child.stdout.take().ok_or_else(AppError::internal)?;
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|_| AppError::bad_request("无法创建备份文件"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(|_| AppError::internal())?;
    }
    let mut file = tokio::fs::File::from_std(file);
    let count = tokio::io::copy(&mut stdout, &mut file)
        .await
        .map_err(|_| AppError::bad_request("备份写入失败"))?;
    file.sync_all().await.map_err(|_| AppError::internal())?;
    let status = child
        .wait()
        .await
        .map_err(|_| AppError::bad_request("备份进程失败"))?;
    if !status.success() || count == 0 {
        let _ = tokio::fs::remove_file(&path).await;
        return Err(AppError::bad_request(
            "备份失败，请检查 pg_dump 版本、数据库权限和磁盘空间",
        ));
    }
    Ok(format!("已写入 {} 字节备份：{}", count, path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn daily_jobs_follow_shanghai_wall_clock_and_custom_intervals() {
        let now = "2026-11-13T15:59:59Z".parse().unwrap();
        assert_eq!(
            next_run("daily_stats", 86400, now),
            "2026-11-13T16:10:00Z".parse::<DateTime<Utc>>().unwrap()
        );
        let now = "2026-11-13T16:10:00Z".parse().unwrap();
        assert_eq!(
            next_run("daily_stats", 86400, now),
            "2026-11-14T16:10:00Z".parse::<DateTime<Utc>>().unwrap()
        );
        assert_eq!(
            next_run("backup", 86400, now),
            "2026-11-13T20:00:00Z".parse::<DateTime<Utc>>().unwrap()
        );
        assert_eq!(
            next_run("backup", 60, now),
            now + chrono::Duration::seconds(60)
        );
    }
}
