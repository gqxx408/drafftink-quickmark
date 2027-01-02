//! 学生名册与答题卡绑定（M4 前置）：统计与查询包需要 student_id 关联。

use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::error::{AppError, AppResult};

use super::{ApiResponse, AppState};

#[derive(Debug, Serialize)]
pub struct Student {
    pub id: i64,
    pub student_no: String,
    pub name: String,
    pub class_id: String,
    pub active: bool,
}

#[derive(Debug, Deserialize)]
pub struct StudentItem {
    pub student_no: String,
    pub name: String,
    pub class_id: String,
}

#[derive(Debug, Deserialize)]
pub struct RosterImport {
    pub students: Vec<StudentItem>,
}

#[derive(Debug, Deserialize)]
pub struct BindRequest {
    /// 答题卡 id -> 学号
    pub bindings: Vec<Binding>,
}

#[derive(Debug, Deserialize)]
pub struct Binding {
    pub sheet_id: i64,
    pub student_no: String,
}

/// POST /api/students —— 批量导入名册（upsert by student_no）
pub async fn import_roster(
    State(pool): State<PgPool>,
    Json(payload): Json<RosterImport>,
) -> AppResult<Json<ApiResponse<serde_json::Value>>> {
    if payload.students.is_empty() {
        return Err(AppError::BadRequest("名册不能为空".into()));
    }
    let mut tx = pool.begin().await?;
    for s in &payload.students {
        if s.student_no.trim().is_empty() || s.name.trim().is_empty() {
            return Err(AppError::BadRequest("学号与姓名不能为空".into()));
        }
        sqlx::query(
            r#"
            INSERT INTO students (student_no, name, class_id, active)
            VALUES ($1, $2, $3, TRUE)
            ON CONFLICT (student_no)
            DO UPDATE SET name = EXCLUDED.name, class_id = EXCLUDED.class_id, active = TRUE
            "#,
        )
        .bind(&s.student_no)
        .bind(&s.name)
        .bind(&s.class_id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(Json(ApiResponse::ok(serde_json::json!({
        "imported": payload.students.len()
    }))))
}

/// GET /api/students —— 列出名册
pub async fn list_students(
    State(pool): State<PgPool>,
) -> AppResult<Json<ApiResponse<Vec<Student>>>> {
    let rows = sqlx::query_as!(
        Student,
        r#"SELECT id, student_no, name, class_id, active FROM students ORDER BY student_no"#
    )
    .fetch_all(&pool)
    .await?;
    Ok(Json(ApiResponse::ok(rows)))
}

/// POST /api/exams/{id}/bind —— 批量把答题卡绑定到学生（按学号，§6.2 批量优先）
pub async fn bind_sheets(
    State(pool): State<PgPool>,
    Path(exam_id): Path<i64>,
    Json(payload): Json<BindRequest>,
) -> AppResult<Json<ApiResponse<serde_json::Value>>> {
    if payload.bindings.is_empty() {
        return Err(AppError::BadRequest("绑定清单不能为空".into()));
    }
    let mut tx = pool.begin().await?;
    let mut bound = 0usize;
    for b in &payload.bindings {
        let student_id: Option<i64> =
            sqlx::query_scalar("SELECT id FROM students WHERE student_no = $1 AND active = TRUE")
                .bind(&b.student_no)
                .fetch_optional(&mut *tx)
                .await?;
        let Some(student_id) = student_id else { continue };
        let updated = sqlx::query(
            r#"
            UPDATE answer_sheets SET student_id = $1
            WHERE id = $2 AND exam_id = $3
            "#,
        )
        .bind(student_id)
        .bind(b.sheet_id)
        .bind(exam_id)
        .execute(&mut *tx)
        .await?;
        if updated.rows_affected() > 0 {
            bound += 1;
        }
    }
    tx.commit().await?;
    Ok(Json(ApiResponse::ok(serde_json::json!({ "bound": bound }))))
}

/// GET /api/exams/{id}/sheets —— 答题卡列表（含绑定状态），供绑定 UI 使用
pub async fn list_sheets(
    State(pool): State<PgPool>,
    Path(exam_id): Path<i64>,
) -> AppResult<Json<ApiResponse<Vec<SheetInfo>>>> {
    let rows = sqlx::query_as!(
        SheetInfo,
        r#"
        SELECT a.id, a.student_id, s.student_no, s.name AS student_name,
               a.align_status, a.total_score::float8 AS "total_score!"
        FROM answer_sheets a
        LEFT JOIN students s ON s.id = a.student_id
        WHERE a.exam_id = $1
        ORDER BY a.id
        "#,
        exam_id
    )
    .fetch_all(&pool)
    .await?;
    Ok(Json(ApiResponse::ok(rows)))
}

#[derive(Debug, Serialize)]
pub struct SheetInfo {
    pub id: i64,
    pub student_id: Option<i64>,
    pub student_no: Option<String>,
    pub student_name: Option<String>,
    pub align_status: String,
    pub total_score: f64,
}

/// 提取字符串中所有连续数字段（长度 >= 4），用于从扫描文件名识别学号。
fn digit_runs(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() {
            cur.push(c);
        } else if !cur.is_empty() {
            if cur.len() >= 4 {
                out.push(std::mem::take(&mut cur));
            } else {
                cur.clear();
            }
        }
    }
    if cur.len() >= 4 {
        out.push(cur);
    }
    out
}

/// POST /api/exams/{id}/bind/auto —— 按扫描图文件名中的学号自动绑定名册。
/// 只绑定当前未绑定的答题卡，不覆盖老师手动绑定；不做按序号猜测，避免错绑。
pub async fn auto_bind_sheets(
    State(pool): State<PgPool>,
    Path(exam_id): Path<i64>,
) -> AppResult<Json<ApiResponse<serde_json::Value>>> {
    let students: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, student_no FROM students WHERE active = TRUE")
            .fetch_all(&pool)
            .await?;
    let sheets: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, image_path FROM answer_sheets WHERE exam_id = $1 AND student_id IS NULL ORDER BY id",
    )
    .bind(exam_id)
    .fetch_all(&pool)
    .await?;

    let mut tx = pool.begin().await?;
    let mut bound = 0usize;
    let mut unmatched = Vec::new();
    for (sheet_id, image_path) in sheets {
        let stem = std::path::Path::new(&image_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        let runs = digit_runs(stem);
        // 优先精确匹配数字段；其次匹配长度 >= 6 的学号作为子串
        let matched = students.iter().find(|(_, no)| runs.iter().any(|r| r == no))
            .or_else(|| {
                students.iter().find(|(_, no)| {
                    no.len() >= 6 && (stem.contains(no.as_str()) || runs.iter().any(|r| r.ends_with(no)))
                })
            });
        if let Some((sid, _)) = matched {
            sqlx::query("UPDATE answer_sheets SET student_id = $1 WHERE id = $2")
                .bind(sid)
                .bind(sheet_id)
                .execute(&mut *tx)
                .await?;
            bound += 1;
        } else {
            unmatched.push(sheet_id);
        }
    }
    tx.commit().await?;
    Ok(Json(ApiResponse::ok(serde_json::json!({
        "bound": bound,
        "unmatched": unmatched.len(),
        "unmatched_sheet_ids": unmatched,
    }))))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/students", get(list_students).post(import_roster))
        .route("/api/exams/{id}/bind", post(bind_sheets))
        .route("/api/exams/{id}/bind/auto", post(auto_bind_sheets))
        .route("/api/exams/{id}/sheets", get(list_sheets))
}

#[cfg(test)]
mod tests {
    use super::digit_runs;

    #[test]
    fn extracts_student_no_from_common_scan_names() {
        assert_eq!(digit_runs("202601001_1"), vec!["202601001"]);
        assert_eq!(digit_runs("六(1)班-202601002-第03题"), vec!["202601002"]);
        assert_eq!(digit_runs("sheet_001.png"), Vec::<String>::new());
    }
}
