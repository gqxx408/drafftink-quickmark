//! 线上阅卷系统 · Rust 服务端（技术文档 §2.1）。
//! 仅监听内网 / 本机，成绩主数据唯一存 PostgreSQL。

pub mod api;
pub mod config;
pub mod error;
pub mod image;
pub mod marking;
pub mod package;
pub mod template;

use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;

pub async fn init_pool(database_url: &str) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new().max_connections(10).connect(database_url).await
}

pub fn build_router(pool: PgPool) -> axum::Router {
    api::router().with_state(api::AppState { pool })
}

/// 启动时执行 migrations（目录内 SQL 已内联进二进制，无需运行期读文件）。
pub async fn run_migrations(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!("./migrations").run(pool).await
}
