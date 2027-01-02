//! 离线查询包发布（文档 §4.6 / §6.1）：PBKDF2+AES-GCM 加密 → tera 单文件 HTML → sha256 落库。

use axum::extract::{Path, State};
use axum::routing::post;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sha2::Digest;
use sqlx::PgPool;

use crate::error::{AppError, AppResult};
use crate::package::crypto::{encrypt_record, random_salt, seal_records, PBKDF2_ITERATIONS};
use crate::package::template::render;

use super::{ApiResponse, AppState};

#[derive(Debug, Deserialize)]
pub struct PublishRequest {
    /// 老师设置的查询码：与学号拼接作为解密口令（§4.6.2）
    pub query_code: String,
}

#[derive(Debug, Serialize)]
pub struct PublishResult {
    pub package_id: i64,
    pub file_name: String,
    pub file_path: String,
    pub sha256: String,
    pub student_count: usize,
    pub size_bytes: usize,
}

/// 学生逐题数据（解密后前端展示）
#[derive(Debug, Serialize, sqlx::FromRow)]
struct QuestionRow {
    question_no: i32,
    q_type: String,
    score: f64,
    comment: Option<String>,
    max_score: f64,
}

/// POST /api/exams/{id}/publish —— 生成离线查询包
pub async fn publish(
    State(pool): State<PgPool>,
    Path(exam_id): Path<i64>,
    Json(payload): Json<PublishRequest>,
) -> AppResult<Json<ApiResponse<PublishResult>>> {
    if payload.query_code.is_empty() {
        return Err(AppError::BadRequest("查询码不能为空".into()));
    }
    super::marking::advance_status(&pool, exam_id, "published").await;

    // 1. 取班级整体统计（与 /statistics 同源）
    let summary: serde_json::Value = sqlx::query_scalar(
        r#"
        SELECT jsonb_build_object(
            'student_count', COUNT(*),
            'class_avg', COALESCE(AVG(total)::float8, 0),
            'max_total', COALESCE(MAX(total)::float8, 0)
        ) FROM scores WHERE exam_id = $1
        "#,
    )
    .bind(exam_id)
    .fetch_one(&pool)
    .await?;
    let student_count = summary["student_count"].as_i64().unwrap_or(0);
    let class_avg = summary["class_avg"].as_f64().unwrap_or(0.0);
    if student_count == 0 {
        return Err(AppError::BadRequest(
            "暂无成绩：请先完成统计（GET /statistics）并确保答题卡已绑定学生".into(),
        ));
    }

    // 2. 逐学生装配明文（含错题与批注）
    let rows: Vec<(i64, String, String, f64, i32)> = sqlx::query_as(
        r#"
        SELECT sc.student_id, st.student_no, st.name, sc.total::float8, sc.class_rank
        FROM scores sc JOIN students st ON st.id = sc.student_id
        WHERE sc.exam_id = $1
        ORDER BY st.student_no
        "#,
    )
    .bind(exam_id)
    .fetch_all(&pool)
    .await?;

    let salt = random_salt();
    let mut records = Vec::with_capacity(rows.len());
    let mut student_nos = Vec::with_capacity(rows.len());

    for (sid, student_no, name, total, rank) in rows {
        let qs: Vec<QuestionRow> = sqlx::query_as(
            r#"
            SELECT d.question_no, d.q_type, d.score::float8,
                   MAX(a.full_score)::float8 AS max_score,
                   MAX(ss.comment) AS comment
            FROM score_details d
            JOIN exam_answers a ON a.exam_id = d.exam_id AND a.question_no = d.question_no
            LEFT JOIN subjective_scores ss ON ss.sheet_id = (
                SELECT id FROM answer_sheets WHERE exam_id = d.exam_id AND student_id = d.student_id LIMIT 1
            ) AND ss.question_no = d.question_no
            WHERE d.exam_id = $1 AND d.student_id = $2
            GROUP BY d.question_no, d.q_type, d.score
            ORDER BY d.question_no
            "#,
        )
        .bind(exam_id)
        .bind(sid)
        .fetch_all(&pool)
        .await?;

        // 百分位：超过多少比例的同学（排名越靠前比例越高）
        let percentile = if student_count > 1 {
            (student_count - rank.max(1) as i64) as f64 / (student_count - 1) as f64
        } else {
            1.0
        };
        let questions: Vec<serde_json::Value> = qs
            .iter()
            .map(|q| {
                serde_json::json!({
                    "question_no": q.question_no,
                    "type": q.q_type,
                    "score": q.score,
                    "full_score": q.max_score,
                    "comment": q.comment,
                })
            })
            .collect();
        let plain = serde_json::json!({
            "student_no": student_no,
            "name": name,
            "total": total,
            "class_rank": rank,
            "student_count": student_count,
            "percentile": percentile,
            "class_avg": class_avg,
            "questions": questions,
        });
        let bytes = serde_json::to_vec(&plain).map_err(|e| AppError::Internal(e.to_string()))?;
        let password = format!("{}{}", student_no, payload.query_code);
        records.push(
            encrypt_record(&password, &salt, &bytes)
                .map_err(|e| AppError::Internal(format!("加密失败: {e}")))?,
        );
        student_nos.push(student_no);
    }

    let seal = seal_records(&salt, &mut records, &student_nos)
        .map_err(|e| AppError::Internal(format!("封装失败: {e}")))?;
    let exam: String = sqlx::query_scalar("SELECT name FROM exams WHERE id = $1")
        .bind(exam_id)
        .fetch_one(&pool)
        .await?;
    let html = render(&exam, &seal, PBKDF2_ITERATIONS)
        .map_err(|e| AppError::Internal(format!("模板渲染失败: {e}")))?;

    // 3. 落盘 + 摘要 + 记录
    let dir = std::path::Path::new("data/packages");
    std::fs::create_dir_all(dir).map_err(|e| AppError::Internal(format!("创建目录失败: {e}")))?;
    let safe_name: String = exam
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let stamp = chrono::Utc::now().format("%Y%m%d_%H%M%S");
    let file_name = format!("成绩查询_{safe_name}_{stamp}.html");
    let path = dir.join(&file_name);
    std::fs::write(&path, html.as_bytes())
        .map_err(|e| AppError::Internal(format!("写入查询包失败: {e}")))?;
    let digest = hex::encode(sha2::Sha256::digest(html.as_bytes()));

    let package_id: i64 = sqlx::query_scalar(
        r#"
        INSERT INTO query_packages (exam_id, file_name, sha256)
        VALUES ($1, $2, $3) RETURNING id
        "#,
    )
    .bind(exam_id)
    .bind(&file_name)
    .bind(&digest)
    .fetch_one(&pool)
    .await?;

    Ok(Json(ApiResponse::ok(PublishResult {
        package_id,
        file_name,
        file_path: path.to_string_lossy().into_owned(),
        sha256: digest,
        student_count: student_nos.len(),
        size_bytes: html.len(),
    })))
}

/// GET /api/exams/{id}/packages —— 发布记录
pub async fn list_packages(
    State(pool): State<PgPool>,
    Path(exam_id): Path<i64>,
) -> AppResult<Json<ApiResponse<Vec<PackageInfo>>>> {
    let rows = sqlx::query_as!(
        PackageInfo,
        r#"
        SELECT id, file_name, sha256, created_at
        FROM query_packages WHERE exam_id = $1 ORDER BY id DESC
        "#,
        exam_id
    )
    .fetch_all(&pool)
    .await?;
    Ok(Json(ApiResponse::ok(rows)))
}

#[derive(Debug, Serialize)]
pub struct PackageInfo {
    pub id: i64,
    pub file_name: String,
    pub sha256: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/exams/{id}/publish", post(publish))
        .route("/api/exams/{id}/packages", axum::routing::get(list_packages))
}
