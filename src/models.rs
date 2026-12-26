use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::FromRow;
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, FromRow)]
pub struct User {
    pub id: Uuid,
    pub email: String,
    pub name: String,
    #[serde(skip_serializing)]
    pub password_hash: String,
    pub role: String,
    pub enabled: bool,
    pub balance_micros: i64,
    pub reserved_micros: i64,
    pub concurrency: i32,
    pub budget_micros: i64,
    pub notify_below_micros: i64,
    pub preferences: Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize, FromRow)]
pub struct ApiKey {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    #[serde(skip_serializing)]
    pub key_hash: String,
    #[serde(skip_serializing)]
    pub secret_cipher: Option<String>,
    pub prefix: String,
    pub tail: String,
    pub enabled: bool,
    pub revoked_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
    pub model_patterns: Value,
    pub quota_micros: Option<i64>,
    pub used_micros: i64,
    pub reserved_micros: i64,
    pub rpm: i32,
    pub concurrency: i32,
    pub allowed_ips: Value,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Serialize, FromRow)]
pub struct Channel {
    pub id: Uuid,
    pub name: String,
    pub protocol: String,
    pub base_url: String,
    pub enabled: bool,
    pub proxy_id: Option<Uuid>,
    pub config: Value,
    pub status: String,
    pub cooldown_until: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize, FromRow)]
pub struct Model {
    pub name: String,
    pub group_id: Uuid,
    pub enabled: bool,
    pub prices: Value,
    pub capabilities: Value,
    pub routes: Value,
    pub config: Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Prices {
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_write: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RouteTarget {
    pub channel_id: Uuid,
    pub weight: u32,
    pub upstream_model: String,
}

pub type Routes = Vec<Vec<RouteTarget>>;
