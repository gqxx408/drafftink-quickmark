//! 模板 API（技术文档 §4.1 / §6.1）：jsonb 定义 + 版本管理。

use axum::extract::{Path, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use sqlx::types::Json as SqlxJson;
use sqlx::PgPool;

use crate::error::{AppError, AppResult};

use super::ApiResponse;

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct Template {
    pub id: i64,
    pub name: String,
    pub version: i32,
    pub definition: serde_json::Value,
    pub base_image_path: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Deserialize)]
pub struct CreateTemplate {
    pub name: String,
    pub definition: serde_json::Value,
    pub base_image_path: String,
}

#[derive(Debug, Deserialize)]
pub struct UpdateTemplate {
    pub name: String,
    pub definition: serde_json::Value,
    pub base_image_path: String,
}

/// GET /api/templates —— 列表（分页见 §6.2，M0 先返回全量，首版规模很小）。
pub async fn list(State(pool): State<PgPool>) -> AppResult<Json<ApiResponse<Vec<Template>>>> {
    let rows = sqlx::query_as!(
        Template,
        r#"
        SELECT id, name, version, definition, base_image_path, created_at
        FROM templates
        ORDER BY id
        "#
    )
    .fetch_all(&pool)
    .await?;
    Ok(Json(ApiResponse::ok(rows)))
}

/// GET /api/templates/{id} —— 详情。
pub async fn get_by_id(
    State(pool): State<PgPool>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<Template>>> {
    let row = sqlx::query_as!(
        Template,
        r#"
        SELECT id, name, version, definition, base_image_path, created_at
        FROM templates
        WHERE id = $1
        "#,
        id
    )
    .fetch_optional(&pool)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("模板 {id} 不存在")))?;
    Ok(Json(ApiResponse::ok(row)))
}

/// POST /api/templates —— 新建（version 默认 1，由 UNIQUE(name, version) 约束去重）。
pub async fn create(
    State(pool): State<PgPool>,
    Json(payload): Json<CreateTemplate>,
) -> AppResult<Json<ApiResponse<Template>>> {
    if payload.name.trim().is_empty() {
        return Err(AppError::BadRequest("模板名不能为空".into()));
    }
    let def = SqlxJson(payload.definition);
    let row = sqlx::query_as!(
        Template,
        r#"
        INSERT INTO templates (name, version, definition, base_image_path)
        VALUES ($1, 1, $2, $3)
        RETURNING id, name, version, definition, base_image_path, created_at
        "#,
        payload.name,
        def as _,
        payload.base_image_path
    )
    .fetch_one(&pool)
    .await?;
    Ok(Json(ApiResponse::ok(row)))
}

/// PUT /api/templates/{id} —— 更新并递增 version（§6.1「生成新 version」）。
pub async fn update(
    State(pool): State<PgPool>,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateTemplate>,
) -> AppResult<Json<ApiResponse<Template>>> {
    let def = SqlxJson(payload.definition);
    let row = sqlx::query_as!(
        Template,
        r#"
        UPDATE templates
        SET name = $2, definition = $3, base_image_path = $4, version = version + 1
        WHERE id = $1
        RETURNING id, name, version, definition, base_image_path, created_at
        "#,
        id,
        payload.name,
        def as _,
        payload.base_image_path
    )
    .fetch_optional(&pool)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("模板 {id} 不存在")))?;
    Ok(Json(ApiResponse::ok(row)))
}
