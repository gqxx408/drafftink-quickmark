//! 线上阅卷系统 · Rust 服务端（技术文档 §2.1）。
//! 仅监听内网 / 本机，成绩主数据唯一存 PostgreSQL。

pub mod api;
pub mod auth;
pub mod config;
pub mod error;
pub mod image;
pub mod marking;
pub mod package;
pub mod template;

use std::sync::Arc;

use auth::AuthService;
use drafftink_id_client::JwksVerifier;
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;

pub async fn init_pool(database_url: &str) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new().max_connections(10).connect(database_url).await
}

/// 组装服务路由：探活与登录免鉴权；业务路由统一包上 Bearer 验签。
pub fn build_router_with_auth(pool: PgPool, auth: Arc<AuthService>) -> axum::Router {
    let state = api::AppState { pool, auth };
    api::router()
        .merge(api::business_router().route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            auth::require_actor,
        )))
        .with_state(state)
}

/// 兼容既有测试：直接传入 JWKS 验签器构造 Id 模式路由。
pub fn build_router(pool: PgPool, auth: Arc<JwksVerifier>) -> axum::Router {
    build_router_with_auth(pool, AuthService::from_jwks(auth))
}

/// 启动时执行 migrations（目录内 SQL 已内联进二进制，无需运行期读文件）。
pub async fn run_migrations(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!("./migrations").run(pool).await
}
