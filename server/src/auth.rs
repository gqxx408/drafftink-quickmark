//! Bearer token 鉴权：统一走 drafftink-id 的 JWKS 公钥验签（P0 身份收敛）。
//! 与 netdisk / examgen 同一口径：验签逻辑只在 `drafftink-id-client` 一处，
//! 本模块只负责 HTTP 层的取头、注入与错误映射。

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::header::AUTHORIZATION;
use axum::middleware::Next;
use axum::response::Response;
use drafftink_id_client::JwksVerifier;

use crate::error::{AppError, AppResult};

/// 中间件：解析 `Authorization: Bearer <token>` 并验签（受众由验签器构造时绑定）。
/// 验签成功后把 `drafftink_contracts::Actor` 写入请求扩展，供 handler 取用。
pub async fn require_actor(
    State(auth): State<Arc<JwksVerifier>>,
    mut req: Request,
    next: Next,
) -> AppResult<Response> {
    let raw = req
        .headers()
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::Unauthorized("缺少 Bearer 令牌".into()))?;
    let actor = auth
        .verify_access(raw)
        .await
        .map_err(|_| AppError::Unauthorized("令牌无效".into()))?;
    req.extensions_mut().insert(actor);
    Ok(next.run(req).await)
}
