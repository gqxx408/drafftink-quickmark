//! 内网 API 路由（技术文档 §6）。单机形态默认只监听 127.0.0.1，无公网入口。

pub mod align;
pub mod exchange;
pub mod marking;
pub mod publish;
pub mod statistics;
pub mod students;
pub mod templates;

use std::sync::Arc;

use axum::extract::{Extension, FromRef, State};
use axum::routing::{get, post};
use axum::Json;
use axum::Router;
use drafftink_contracts::Actor;
use serde::Serialize;
use sqlx::PgPool;

use crate::auth::{AuthService, LoginRequest, LoginResponse, MeResponse};
use crate::error::AppResult;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    /// 鉴权服务：Local 本机口令 / Id 统一身份（构造时绑定 quickmark 受众）。
    pub auth: Arc<AuthService>,
}

// Axum 0.8 要求 handler 的 State 可由外层提取；显式实现保持与嵌套 Router 兼容。
impl FromRef<AppState> for PgPool {
    fn from_ref(state: &AppState) -> Self {
        state.pool.clone()
    }
}

impl FromRef<AppState> for Arc<AuthService> {
    fn from_ref(state: &AppState) -> Self {
        state.auth.clone()
    }
}

/// 统一响应：{ "code": 0, "data": ..., "message": "" }（§6.2）
#[derive(Debug, Serialize)]
pub struct ApiResponse<T: Serialize> {
    pub code: i32,
    pub data: T,
    pub message: String,
}

impl<T: Serialize> ApiResponse<T> {
    pub fn ok(data: T) -> Self {
        Self {
            code: 0,
            data,
            message: String::new(),
        }
    }
}

/// GET /api/health —— 供客户端与 CI 探活。
async fn health() -> AppResult<Json<ApiResponse<serde_json::Value>>> {
    Ok(Json(ApiResponse::ok(serde_json::json!({ "status": "ok" }))))
}

/// POST /api/auth/login —— 本机口令登录或代理 drafftink-id 统一身份登录。
async fn login(
    State(auth): State<Arc<AuthService>>,
    Json(input): Json<LoginRequest>,
) -> AppResult<Json<ApiResponse<LoginResponse>>> {
    Ok(Json(ApiResponse::ok(auth.login(input).await?)))
}

/// GET /api/auth/me —— 返回当前令牌对应的身份与鉴权模式（同时可用于校验令牌）。
async fn me(
    State(auth): State<Arc<AuthService>>,
    Extension(actor): Extension<Actor>,
) -> AppResult<Json<ApiResponse<MeResponse>>> {
    Ok(Json(ApiResponse::ok(MeResponse {
        actor,
        mode: auth.mode(),
    })))
}

/// 公开路由：探活与登录免鉴权。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/auth/login", post(login))
}

/// 业务路由：由 build_router 统一包上 Bearer 验签中间件。
pub fn business_router() -> Router<AppState> {
    Router::new()
        .route("/api/auth/me", get(me))
        .route(
            "/api/templates",
            get(templates::list).post(templates::create),
        )
        .route(
            "/api/templates/{id}",
            get(templates::get_by_id).put(templates::update),
        )
        .route(
            "/api/templates/{id}/versions",
            get(templates::list_versions),
        )
        .route("/api/templates/{id}/derive", post(templates::derive))
        .route("/api/align", post(align::align))
        .route("/api/align/async", post(align::align_async))
        .route("/api/tasks/{id}", get(align::get_task))
        .merge(marking::router())
        .merge(students::router())
        .merge(statistics::router())
        .merge(publish::router())
        .merge(exchange::router())
}
