use crate::error::Result;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;
pub mod assets;
pub mod catalog;
pub mod error_rules;
pub mod export;
pub mod operations;
pub mod resources;
pub mod settlement_reviews;

pub async fn audit(
    pool: &PgPool,
    actor: Uuid,
    action: &str,
    target: &str,
    details: Value,
) -> Result<()> {
    sqlx::query("INSERT INTO audit_events(actor_id,action,target,details) VALUES($1,$2,$3,$4)")
        .bind(actor)
        .bind(action)
        .bind(target)
        .bind(details)
        .execute(pool)
        .await?;
    Ok(())
}
