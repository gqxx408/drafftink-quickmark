//! 稳定错误码（技术文档用户约定 §5）：code 0 成功，非 0 为业务错误。
//! 错误信息不打印学生姓名与分数（§10 数据脱敏）。

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("参数错误: {0}")]
    BadRequest(String),

    #[error("资源不存在: {0}")]
    NotFound(String),

    #[error("未授权: {0}")]
    Unauthorized(String),

    #[error("数据库错误")]
    Database(#[from] sqlx::Error),

    #[error("内部错误")]
    Internal(String),
}

impl AppError {
    pub fn code(&self) -> i32 {
        match self {
            AppError::BadRequest(_) => 40001,
            AppError::NotFound(_) => 40401,
            AppError::Unauthorized(_) => 40101,
            AppError::Database(_) => 50001,
            AppError::Internal(_) => 50000,
        }
    }

    fn http_status(&self) -> StatusCode {
        match self {
            AppError::BadRequest(_) => StatusCode::BAD_REQUEST,
            AppError::NotFound(_) => StatusCode::NOT_FOUND,
            AppError::Unauthorized(_) => StatusCode::UNAUTHORIZED,
            AppError::Database(_) | AppError::Internal(_) => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = self.http_status();
        let code = self.code();
        // 数据库底层错误不回显细节，避免泄露连接串 / 表结构
        let message = match &self {
            AppError::Database(e) => {
                tracing::error!(error = %e, "database error");
                "数据库错误".to_string()
            }
            other => other.to_string(),
        };
        (status, Json(json!({ "code": code, "data": null, "message": message }))).into_response()
    }
}

pub type AppResult<T> = Result<T, AppError>;
