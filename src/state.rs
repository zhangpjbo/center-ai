use crate::{
    config::Config,
    crypto::Crypto,
    error::{AppError, Result},
};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, Semaphore};

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub config: Arc<Config>,
    pub crypto: Crypto,
    pub client: reqwest::Client,
    pub geo: Arc<crate::geo::GeoLookup>,
    pub password_slots: Arc<Semaphore>,
    pub login_attempts: Arc<Mutex<HashMap<String, (Instant, u32)>>>,
    pub dummy_password_hash: String,
}

impl AppState {
    pub async fn connect(config: Config) -> Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(8)
            .acquire_timeout(Duration::from_secs(10))
            .connect(&config.database_url)
            .await?;
        Self::from_pool(config, pool)
    }
    pub fn from_pool(config: Config, pool: PgPool) -> Result<Self> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(|_| AppError::internal())?;
        Ok(Self {
            crypto: Crypto::new(config.master_key),
            config: Arc::new(config),
            pool,
            client,
            geo: Arc::new(crate::geo::GeoLookup::new()?),
            password_slots: Arc::new(Semaphore::new(2)),
            login_attempts: Arc::new(Mutex::new(HashMap::new())),
            dummy_password_hash: crate::crypto::hash_password("unused-login-timing-placeholder")?,
        })
    }
}
