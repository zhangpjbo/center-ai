pub mod api;
pub mod auth;
pub mod billing;
pub mod config;
pub mod crypto;
pub mod error;
pub mod gateway;
pub mod geo;
pub mod jobs;
pub mod models;
pub mod state;
pub mod upstream_clients;

use crate::{
    error::{AppError, Result},
    state::AppState,
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub async fn migrate(pool: &PgPool) -> Result<()> {
    sqlx::migrate!("./migrations")
        .run(pool)
        .await
        .map_err(|_| AppError::internal())
}

pub async fn bootstrap(state: &AppState) -> Result<()> {
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&state.pool)
        .await?;
    if count == 0 {
        let email = auth::validate_email(
            state
                .config
                .admin_email
                .as_deref()
                .unwrap_or("admin@center-ai.com"),
        )?;
        let password = state.config.admin_password.clone().ok_or_else(|| {
            AppError::bad_request("APP_ADMIN_PASSWORD is required on first start")
        })?;
        let hash = tokio::task::spawn_blocking(move || crypto::hash_password(&password))
            .await
            .map_err(|_| AppError::internal())??;
        sqlx::query("INSERT INTO users(id,email,name,password_hash,role) VALUES($1,$2,'管理员',$3,'admin') ON CONFLICT(email) DO NOTHING").bind(Uuid::new_v4()).bind(email).bind(hash).execute(&state.pool).await?;
    }
    sqlx::query("INSERT INTO model_groups(id,name,rate_ppm,note) VALUES($1,'default',1000000,'默认分组') ON CONFLICT(name) DO NOTHING").bind(Uuid::new_v4()).execute(&state.pool).await?;
    sqlx::query("INSERT INTO settings(key,value) VALUES('site',$1) ON CONFLICT(key) DO NOTHING")
        .bind(json!({"name":"CenterAI","registration":false,"email_domains":[],"timezone":"Asia/Shanghai","public_base_url":state.config.public_origin,"log_bodies":false,"payments":{},"mail":false,"default_concurrency":6,"default_notify_below_micros":5_000_000})).execute(&state.pool).await?;
    Ok(())
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .merge(auth::router())
        .merge(api::operations::router())
        .merge(api::settlement_reviews::router())
        .merge(api::error_rules::router())
        .merge(api::resources::router())
        .merge(api::assets::router())
        .merge(api::catalog::router())
        .merge(api::export::router())
        .merge(upstream_clients::router())
        .merge(jobs::router())
        .merge(gateway::router())
        .route("/healthz", get(|| async { Json(json!({"status":"ok"})) }))
        .route("/readyz", get(ready))
        .route(
            "/",
            get(|| static_asset("index.html", "text/html; charset=utf-8")),
        )
        .route(
            "/i18n.js",
            get(|| static_asset("i18n.js", "text/javascript; charset=utf-8")),
        )
        .route(
            "/app.js",
            get(|| static_asset("app.js", "text/javascript; charset=utf-8")),
        )
        .route(
            "/api.js",
            get(|| static_asset("api.js", "text/javascript; charset=utf-8")),
        )
        .route(
            "/boot.js",
            get(|| static_asset("boot.js", "text/javascript; charset=utf-8")),
        )
        .route(
            "/data.js",
            get(|| static_asset("data.js", "text/javascript; charset=utf-8")),
        )
        .route(
            "/style.css",
            get(|| static_asset("style.css", "text/css; charset=utf-8")),
        )
        .fallback(|| async { AppError::not_found().into_response() })
        .layer(DefaultBodyLimit::max(2 * 1024 * 1024))
        .layer(axum::middleware::map_response(
            |mut response: axum::response::Response| async move {
                response.headers_mut().insert(
                    header::X_CONTENT_TYPE_OPTIONS,
                    axum::http::HeaderValue::from_static("nosniff"),
                );
                response.headers_mut().insert(
                    header::CACHE_CONTROL,
                    axum::http::HeaderValue::from_static("no-store"),
                );
                response
            },
        ))
        .with_state(state)
}

async fn ready(State(state): State<AppState>) -> (StatusCode, Json<Value>) {
    match sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&state.pool)
        .await
    {
        Ok(_) => (StatusCode::OK, Json(json!({"status":"ready"}))),
        Err(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"status":"unavailable"})),
        ),
    }
}

async fn static_asset(name: &'static str, content_type: &'static str) -> Response {
    // Only route-defined filenames are read; no directory listing or user paths.
    let directory = std::env::var_os("APP_STATIC_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| ".".into());
    match tokio::fs::read(directory.join(name)).await {
        Ok(bytes) => ([(header::CONTENT_TYPE, content_type)], bytes).into_response(),
        Err(_) => AppError::not_found().into_response(),
    }
}
