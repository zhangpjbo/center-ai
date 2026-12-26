#![allow(dead_code)]
use axum::{
    Router,
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode},
};
use center_ai::{config::Config, crypto, state::AppState};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tower::ServiceExt;
use uuid::Uuid;

pub struct Harness {
    pub admin_pool: PgPool,
    pub state: AppState,
    pub db_name: String,
    pub router: Router,
}
impl Harness {
    pub async fn new() -> Self {
        let raw = std::env::var("TEST_DATABASE_URL")
            .expect("tests require TEST_DATABASE_URL pointing to a local test database");
        let mut url = url::Url::parse(&raw).unwrap();
        assert!(matches!(
            url.host_str(),
            Some("127.0.0.1" | "localhost" | "::1" | "postgres")
        ));
        assert!(
            url.path()
                .trim_start_matches('/')
                .starts_with("center_ai_test")
        );
        assert!(url.query().is_none());
        let admin_pool = PgPoolOptions::new()
            .max_connections(2)
            .connect(&raw)
            .await
            .unwrap();
        let db_name = format!("center_ai_test_{}", Uuid::new_v4().simple());
        sqlx::query(&format!("CREATE DATABASE {db_name}"))
            .execute(&admin_pool)
            .await
            .unwrap();
        url.set_path(&db_name);
        let config = Config {
            client_version_base_url: None,
            database_url: url.to_string(),
            bind: "127.0.0.1:0".parse().unwrap(),
            master_key: [3; 32],
            public_origin: "http://localhost:8080".into(),
            allowed_origins: vec![],
            secure_cookies: false,
            admin_email: Some("admin@example.test".into()),
            admin_password: Some("test-admin-password-123".into()),
            allow_private_upstreams: true,
            ip_geo_url: None,
        };
        let state = AppState::connect(config).await.unwrap();
        center_ai::migrate(&state.pool).await.unwrap();
        center_ai::migrate(&state.pool).await.unwrap();
        center_ai::bootstrap(&state).await.unwrap();
        center_ai::bootstrap(&state).await.unwrap();
        let router = center_ai::router(state.clone());
        Self {
            admin_pool,
            state,
            db_name,
            router,
        }
    }
    pub async fn finish(self) {
        self.state.geo.shutdown();
        self.state.geo.wait().await;
        self.state.pool.close().await;
        sqlx::query(&format!("DROP DATABASE {} WITH (FORCE)", self.db_name))
            .execute(&self.admin_pool)
            .await
            .unwrap();
        self.admin_pool.close().await;
    }
    pub async fn request(
        &self,
        method: &str,
        path: &str,
        body: Value,
        cookie: Option<&str>,
        csrf: Option<&str>,
    ) -> (StatusCode, Value, Option<String>) {
        let mut builder = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json");
        if let Some(v) = cookie {
            builder = builder.header("cookie", v);
        }
        if let Some(v) = csrf {
            builder = builder.header("x-csrf-token", v);
        }
        let mut request = builder.body(Body::from(body.to_string())).unwrap();
        request.extensions_mut().insert(ConnectInfo(
            "127.0.0.1:50000".parse::<std::net::SocketAddr>().unwrap(),
        ));
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let cookie = response
            .headers()
            .get("set-cookie")
            .map(|v| v.to_str().unwrap().split(';').next().unwrap().to_string());
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body = serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| json!({"raw":String::from_utf8_lossy(&bytes)}));
        (status, body, cookie)
    }
    pub async fn login(&self, email: &str, password: &str) -> (String, String, Uuid) {
        let (status, body, cookie) = self
            .request(
                "POST",
                "/api/auth/login",
                json!({"email":email,"password":password}),
                None,
                None,
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        (
            cookie.unwrap(),
            body["csrf_token"].as_str().unwrap().to_string(),
            Uuid::parse_str(body["user"]["id"].as_str().unwrap()).unwrap(),
        )
    }
    pub async fn user(&self, name: &str, balance: i64) -> Uuid {
        let id = Uuid::new_v4();
        let hash = crypto::hash_password("ordinary-user-password-123").unwrap();
        sqlx::query("INSERT INTO users(id,email,name,password_hash,role,balance_micros,concurrency) VALUES($1,$2,$3,$4,'user',$5,10)").bind(id).bind(format!("{name}@example.test")).bind(name).bind(hash).bind(balance).execute(&self.state.pool).await.unwrap();
        id
    }
}
