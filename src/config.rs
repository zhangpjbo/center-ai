use crate::error::{AppError, Result};
use std::{env, net::SocketAddr};

#[derive(Clone)]
pub struct Config {
    pub client_version_base_url: Option<String>,
    pub database_url: String,
    pub bind: SocketAddr,
    pub master_key: [u8; 32],
    pub public_origin: String,
    pub allowed_origins: Vec<String>,
    pub secure_cookies: bool,
    pub admin_email: Option<String>,
    pub admin_password: Option<String>,
    pub allow_private_upstreams: bool,
    pub ip_geo_url: Option<String>,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let database_url = env::var("DATABASE_URL")
            .map_err(|_| AppError::bad_request("DATABASE_URL is required"))?;
        let encoded = env::var("APP_MASTER_KEY")
            .map_err(|_| AppError::bad_request("APP_MASTER_KEY must contain 64 hex characters"))?;
        let decoded = hex::decode(encoded)
            .map_err(|_| AppError::bad_request("APP_MASTER_KEY is not valid hex"))?;
        let master_key: [u8; 32] = decoded
            .try_into()
            .map_err(|_| AppError::bad_request("APP_MASTER_KEY must decode to 32 bytes"))?;
        let bind: SocketAddr = env::var("APP_BIND")
            .unwrap_or_else(|_| "127.0.0.1:8080".into())
            .parse()
            .map_err(|_| AppError::bad_request("APP_BIND is invalid"))?;
        let public_origin =
            env::var("APP_PUBLIC_ORIGIN").unwrap_or_else(|_| format!("http://{bind}"));
        let origin = url::Url::parse(&public_origin)
            .map_err(|_| AppError::bad_request("APP_PUBLIC_ORIGIN is invalid"))?;
        if !matches!(origin.scheme(), "http" | "https") || origin.host_str().is_none() {
            return Err(AppError::bad_request(
                "APP_PUBLIC_ORIGIN must be an HTTP(S) origin",
            ));
        }
        let mut allowed_origins = Vec::new();
        if let Ok(raw) = env::var("APP_ALLOWED_ORIGINS") {
            for part in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                let parsed = url::Url::parse(part)
                    .map_err(|_| AppError::bad_request("APP_ALLOWED_ORIGINS is invalid"))?;
                if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
                    return Err(AppError::bad_request(
                        "APP_ALLOWED_ORIGINS must contain HTTP(S) origins",
                    ));
                }
                allowed_origins.push(parsed.origin().ascii_serialization());
            }
        }
        let ip_geo_url = env::var("APP_IP_GEO_URL")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        if let Some(template) = &ip_geo_url {
            let parsed = url::Url::parse(&template.replace("{ip}", "8.8.8.8"))
                .map_err(|_| AppError::bad_request("APP_IP_GEO_URL is invalid"))?;
            if !template.contains("{ip}")
                || !matches!(parsed.scheme(), "http" | "https")
                || parsed.host_str().is_none()
                || !parsed.username().is_empty()
                || parsed.password().is_some()
                || parsed.fragment().is_some()
            {
                return Err(AppError::bad_request(
                    "APP_IP_GEO_URL must be an HTTP(S) template containing {ip}, without credentials or fragments",
                ));
            }
        }
        let client_version_base_url = env::var("APP_CLIENT_VERSION_BASE_URL").ok();
        if let Some(base) = &client_version_base_url {
            let url = url::Url::parse(base)
                .map_err(|_| AppError::bad_request("APP_CLIENT_VERSION_BASE_URL 无效"))?;
            if !matches!(url.scheme(), "http" | "https")
                || url.host_str().is_none()
                || !url.username().is_empty()
                || url.password().is_some()
                || url.query().is_some()
                || url.fragment().is_some()
            {
                return Err(AppError::bad_request(
                    "版本镜像须为无凭据、查询或片段的 HTTP(S) 地址",
                ));
            }
        }
        Ok(Self {
            client_version_base_url,
            database_url,
            bind,
            master_key,
            secure_cookies: origin.scheme() == "https",
            public_origin: origin.origin().ascii_serialization(),
            allowed_origins,
            admin_email: env::var("APP_ADMIN_EMAIL").ok(),
            admin_password: env::var("APP_ADMIN_PASSWORD").ok(),
            allow_private_upstreams: env::var("APP_ALLOW_PRIVATE_UPSTREAMS")
                .is_ok_and(|v| matches!(v.as_str(), "1" | "true" | "yes")),
            ip_geo_url,
        })
    }
}
