//! 模板 API（技术文档 §4.1 / §6.1）：jsonb 定义 + 不可变版本管理。
//!
//! 版本语义（§4.1.3）：历史考试绑定创建时的版本，保证可复现。
//! 因此更新/派生一律 INSERT 新行，绝不原地修改既有版本。

use axum::extract::{Path, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use sqlx::types::Json as SqlxJson;
use sqlx::PgPool;

use crate::error::{AppError, AppResult};
use crate::template::parse_and_validate;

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

#[derive(Debug, Deserialize)]
pub struct DeriveTemplate {
    /// 派生模板的新名字；缺省为「源名字 副本」。
    pub name: Option<String>,
    /// 可选覆盖 definition；缺省完全复制源版本。
    pub definition: Option<serde_json::Value>,
    pub base_image_path: Option<String>,
}

/// GET /api/templates —— 列表。每个名字只返回最新版本（避免历史版本刷屏）。
pub async fn list(State(pool): State<PgPool>) -> AppResult<Json<ApiResponse<Vec<Template>>>> {
    let rows = sqlx::query_as!(
        Template,
        r#"
        SELECT DISTINCT ON (name) id, name, version, definition, base_image_path, created_at
        FROM templates
        ORDER BY name, version DESC
        "#
    )
    .fetch_all(&pool)
    .await?;
    Ok(Json(ApiResponse::ok(rows)))
}

/// GET /api/templates/{id} —— 指定版本详情。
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

/// GET /api/templates/{id}/versions —— 同一模板的全部版本（按版本升序）。
pub async fn list_versions(
    State(pool): State<PgPool>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<Vec<Template>>>> {
    let source = sqlx::query_scalar::<_, String>("SELECT name FROM templates WHERE id = $1")
        .bind(id)
        .fetch_optional(&pool)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("模板 {id} 不存在")))?;

    let rows = sqlx::query_as!(
        Template,
        r#"
        SELECT id, name, version, definition, base_image_path, created_at
        FROM templates
        WHERE name = $1
        ORDER BY version
        "#,
        source
    )
    .fetch_all(&pool)
    .await?;
    Ok(Json(ApiResponse::ok(rows)))
}

/// 计算同名模板的下一个版本号；无同名记录时返回 1。
async fn next_version(pool: &PgPool, name: &str) -> AppResult<i32> {
    let max: Option<i32> =
        sqlx::query_scalar("SELECT MAX(version) FROM templates WHERE name = $1")
            .bind(name)
            .fetch_one(pool)
            .await?;
    Ok(max.unwrap_or(0) + 1)
}

/// POST /api/templates —— 新建模板（version = 1）。
pub async fn create(
    State(pool): State<PgPool>,
    Json(payload): Json<CreateTemplate>,
) -> AppResult<Json<ApiResponse<Template>>> {
    if payload.name.trim().is_empty() {
        return Err(AppError::BadRequest("模板名不能为空".into()));
    }
    parse_and_validate(&payload.definition)?;

    let version = next_version(&pool, &payload.name).await?;
    if version > 1 {
        return Err(AppError::BadRequest(format!(
            "模板「{}」已存在（当前 v{}），请通过更新派生新版本",
            payload.name,
            version - 1
        )));
    }
    let def = SqlxJson(payload.definition);
    let row = sqlx::query_as!(
        Template,
        r#"
        INSERT INTO templates (name, version, definition, base_image_path)
        VALUES ($1, $2, $3, $4)
        RETURNING id, name, version, definition, base_image_path, created_at
        "#,
        payload.name,
        version,
        def as _,
        payload.base_image_path
    )
    .fetch_one(&pool)
    .await?;
    Ok(Json(ApiResponse::ok(row)))
}

/// PUT /api/templates/{id} —— 保存为新版本（不可变：旧版本原样保留）。
pub async fn update(
    State(pool): State<PgPool>,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateTemplate>,
) -> AppResult<Json<ApiResponse<Template>>> {
    let source_name: Option<String> =
        sqlx::query_scalar("SELECT name FROM templates WHERE id = $1")
            .bind(id)
            .fetch_optional(&pool)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("模板 {id} 不存在")))?;
    let source_name = source_name.unwrap();
    if payload.name.trim().is_empty() {
        return Err(AppError::BadRequest("模板名不能为空".into()));
    }
    // 版本挂载在名字上：改名会断开与历史考试的关联。
    if payload.name != source_name {
        return Err(AppError::BadRequest(format!(
            "更新不能改名（原名为「{source_name}」）；如需改名请使用复制派生"
        )));
    }
    parse_and_validate(&payload.definition)?;

    let version = next_version(&pool, &payload.name).await?;
    let def = SqlxJson(payload.definition);
    let row = sqlx::query_as!(
        Template,
        r#"
        INSERT INTO templates (name, version, definition, base_image_path)
        VALUES ($1, $2, $3, $4)
        RETURNING id, name, version, definition, base_image_path, created_at
        "#,
        payload.name,
        version,
        def as _,
        payload.base_image_path
    )
    .fetch_one(&pool)
    .await?;
    Ok(Json(ApiResponse::ok(row)))
}

/// POST /api/templates/{id}/derive —— 复制模板派生（§4.1.2「从上一场考试派生，只改差异」）。
/// 新模板 version 从 1 起；若目标名与源名相同，则视为新版本。
pub async fn derive(
    State(pool): State<PgPool>,
    Path(id): Path<i64>,
    Json(payload): Json<DeriveTemplate>,
) -> AppResult<Json<ApiResponse<Template>>> {
    let source = sqlx::query_as!(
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

    let name = payload.name.unwrap_or_else(|| format!("{} 副本", source.name));
    if name.trim().is_empty() {
        return Err(AppError::BadRequest("派生模板名不能为空".into()));
    }
    let definition = payload.definition.unwrap_or(source.definition);
    parse_and_validate(&definition)?;

    let version = next_version(&pool, &name).await?;
    let base_image_path = payload.base_image_path.unwrap_or(source.base_image_path);
    let def = SqlxJson(definition);
    let row = sqlx::query_as!(
        Template,
        r#"
        INSERT INTO templates (name, version, definition, base_image_path)
        VALUES ($1, $2, $3, $4)
        RETURNING id, name, version, definition, base_image_path, created_at
        "#,
        name,
        version,
        def as _,
        base_image_path
    )
    .fetch_one(&pool)
    .await?;
    Ok(Json(ApiResponse::ok(row)))
}
