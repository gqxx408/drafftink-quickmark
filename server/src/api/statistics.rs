//! 成绩统计（文档 §4.5 / §6.1）：PG 窗口函数算排名与得分率，预聚合缓存到 exam_statistics。
//! 整页一次返回，禁止逐学生请求（§4.5 / §6.2）。

use axum::extract::{Path, State};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use sqlx::PgPool;

use crate::error::{AppError, AppResult};

use super::{ApiResponse, AppState};

#[derive(Debug, Serialize)]
pub struct Statistics {
    pub exam_id: i64,
    pub student_count: i64,
    pub class_avg: f64,
    pub max_total: f64,
    pub min_total: f64,
    /// 分数段分布：[{"bucket":"0-59","count":3}, ...]
    pub distribution: Vec<Bucket>,
    /// 每题得分率：[{"question_no":1,"avg":1.8,"full_score":2,"rate":0.9}]
    pub questions: Vec<QuestionRate>,
    /// 学生明细（含 RANK）/ 已按 rank 排序
    pub students: Vec<StudentRow>,
}

#[derive(Debug, Serialize, Deserialize, FromRow)]
pub struct Bucket {
    pub bucket: String,
    pub count: i64,
}

#[derive(Debug, Serialize, Deserialize, FromRow)]
pub struct QuestionRate {
    pub question_no: i32,
    pub avg: f64,
    pub full_score: f64,
    pub rate: f64,
}

#[derive(Debug, Serialize, Deserialize, FromRow)]
pub struct StudentRow {
    pub student_id: i64,
    pub student_no: String,
    pub name: String,
    pub total: f64,
    pub class_rank: i32,
    pub percentile: f64,
}

/// 把 M3 的 answer_sheets.total_score / objective_answers / subjective_scores
/// 展开为 score_details，并用 RANK()/PERCENT_RANK() 窗口函数刷新 scores。
/// 未绑定学生的答题卡跳过（统计只针对已绑定名册的学生）。
pub(crate) async fn refresh_aggregates(pool: &PgPool, exam_id: i64) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM score_details WHERE exam_id = $1")
        .bind(exam_id)
        .execute(&mut *tx)
        .await?;

    // 展开客观题得分（复核后 score 可能为空，视为 0）
    // 主观题与客观题题号可能重叠（如各有 1、2 题），用 upsert 避免主键冲突
    sqlx::query(
        r#"
        INSERT INTO score_details (exam_id, student_id, question_no, q_type, score)
        SELECT a.exam_id, a.student_id, o.question_no, 'objective', COALESCE(o.score, 0)
        FROM answer_sheets a
        JOIN objective_answers o ON o.sheet_id = a.id
        WHERE a.exam_id = $1 AND a.student_id IS NOT NULL
        ON CONFLICT (exam_id, student_id, question_no)
        DO UPDATE SET score = EXCLUDED.score, q_type = EXCLUDED.q_type
        "#,
    )
    .bind(exam_id)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        r#"
        INSERT INTO score_details (exam_id, student_id, question_no, q_type, score)
        SELECT a.exam_id, a.student_id, ss.question_no, 'subjective', ss.score
        FROM answer_sheets a
        JOIN subjective_scores ss ON ss.sheet_id = a.id
        WHERE a.exam_id = $1 AND a.student_id IS NOT NULL
        ON CONFLICT (exam_id, student_id, question_no)
        DO UPDATE SET score = EXCLUDED.score, q_type = EXCLUDED.q_type
        "#,
    )
    .bind(exam_id)
    .execute(&mut *tx)
    .await?;

    // 窗口函数：RANK + PERCENT_RANK（§4.5）
    sqlx::query(
        r#"
        WITH per_student AS (
            SELECT student_id, SUM(score) AS total
            FROM score_details
            WHERE exam_id = $1 AND student_id IS NOT NULL
            GROUP BY student_id
        ), ranked AS (
            SELECT student_id, total,
                   RANK() OVER (ORDER BY total DESC)::int AS class_rank,
                   PERCENT_RANK() OVER (ORDER BY total DESC) AS percentile
            FROM per_student
        )
        INSERT INTO scores (exam_id, student_id, total, class_rank)
        SELECT $1, student_id, total, class_rank
        FROM ranked
        ON CONFLICT (exam_id, student_id)
        DO UPDATE SET total = EXCLUDED.total, class_rank = EXCLUDED.class_rank, updated_at = now()
        "#,
    )
    .bind(exam_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(())
}

/// 预聚合常用统计到 exam_statistics（§4.5）
pub(crate) async fn cache_statistics(pool: &PgPool, exam_id: i64) -> AppResult<()> {
    // summary: 人数/平均/最高/最低
    let summary: serde_json::Value = sqlx::query_scalar(
        r#"
        SELECT jsonb_build_object(
            'student_count', COUNT(*),
            'class_avg', COALESCE(AVG(total)::float8, 0),
            'max_total', COALESCE(MAX(total)::float8, 0),
            'min_total', COALESCE(MIN(total)::float8, 0)
        )
        FROM scores WHERE exam_id = $1
        "#,
    )
    .bind(exam_id)
    .fetch_one(pool)
    .await?;

    // distribution: 分数段（按满分 100 归一化到 60/70/80/90 段）
    let distribution: serde_json::Value = sqlx::query_scalar(
        r#"
        SELECT COALESCE(jsonb_agg(jsonb_build_object('bucket', bucket, 'count', cnt) ORDER BY bucket), '[]'::jsonb)
        FROM (
            SELECT CASE
                     WHEN pct < 0.6 THEN '0-59'
                     WHEN pct < 0.7 THEN '60-69'
                     WHEN pct < 0.8 THEN '70-79'
                     WHEN pct < 0.9 THEN '80-89'
                     ELSE '90-100'
                   END AS bucket,
                   COUNT(*) AS cnt
            FROM (
                SELECT total / NULLIF((SELECT SUM(full_score) FROM exam_answers WHERE exam_id = $1), 0) AS pct
                FROM scores WHERE exam_id = $1
            ) t
            GROUP BY bucket
        ) d
        "#,
    )
    .bind(exam_id)
    .fetch_one(pool)
    .await?;

    // question: 每题平均分/满分/得分率
    let questions: serde_json::Value = sqlx::query_scalar(
        r#"
        SELECT COALESCE(jsonb_agg(jsonb_build_object(
            'question_no', q.question_no,
            'avg', ROUND((q.avg_score)::numeric, 2)::float8,
            'full_score', q.full_score::float8,
            'rate', ROUND((q.avg_score / NULLIF(q.full_score, 0))::numeric, 4)::float8
        ) ORDER BY q.question_no), '[]'::jsonb)
        FROM (
            SELECT d.question_no, AVG(d.score)::float8 AS avg_score,
                   MAX(a.full_score)::float8 AS full_score
            FROM score_details d
            JOIN exam_answers a ON a.exam_id = d.exam_id AND a.question_no = d.question_no
            WHERE d.exam_id = $1
            GROUP BY d.question_no
        ) q
        "#,
    )
    .bind(exam_id)
    .fetch_one(pool)
    .await?;

    for (key, value) in [
        ("summary", summary),
        ("distribution", distribution),
        ("questions", questions),
    ] {
        sqlx::query(
            r#"
            INSERT INTO exam_statistics (exam_id, stat_key, stat_value)
            VALUES ($1, $2, $3)
            ON CONFLICT (exam_id, stat_key)
            DO UPDATE SET stat_value = EXCLUDED.stat_value, updated_at = now()
            "#,
        )
        .bind(exam_id)
        .bind(key)
        .bind(&value)
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// GET /api/exams/{id}/statistics —— 一次返回整页统计（§6.1）
pub async fn statistics(
    State(pool): State<PgPool>,
    Path(exam_id): Path<i64>,
) -> AppResult<Json<ApiResponse<Statistics>>> {
    // 每次请求刷新聚合（首版规模小；M5 可改为发布时触发缓存）
    refresh_aggregates(&pool, exam_id).await?;
    cache_statistics(&pool, exam_id).await?;

    let summary: serde_json::Value = sqlx::query_scalar(
        "SELECT stat_value FROM exam_statistics WHERE exam_id = $1 AND stat_key = 'summary'",
    )
    .bind(exam_id)
    .fetch_optional(&pool)
    .await?
    .unwrap_or(serde_json::json!({}));

    let distribution: Vec<Bucket> = serde_json::from_value(
        sqlx::query_scalar::<_, serde_json::Value>(
            "SELECT stat_value FROM exam_statistics WHERE exam_id = $1 AND stat_key = 'distribution'",
        )
        .bind(exam_id)
        .fetch_optional(&pool)
        .await?
        .unwrap_or(serde_json::json!([])),
    )
    .unwrap_or_default();

    let questions: Vec<QuestionRate> = serde_json::from_value(
        sqlx::query_scalar::<_, serde_json::Value>(
            "SELECT stat_value FROM exam_statistics WHERE exam_id = $1 AND stat_key = 'questions'",
        )
        .bind(exam_id)
        .fetch_optional(&pool)
        .await?
        .unwrap_or(serde_json::json!([])),
    )
    .unwrap_or_default();

    // 学生明细：scores JOIN students，percentile 用 CUME_DIST 再算一次（窗口函数，§4.5）
    let students: Vec<StudentRow> = sqlx::query_as(
        r#"
        SELECT sc.student_id, st.student_no, st.name,
               sc.total::float8 AS total, sc.class_rank,
               (1.0 - PERCENT_RANK() OVER (ORDER BY sc.total DESC)) AS percentile
        FROM scores sc
        JOIN students st ON st.id = sc.student_id
        WHERE sc.exam_id = $1
        ORDER BY sc.class_rank, st.student_no
        "#,
    )
    .bind(exam_id)
    .fetch_all(&pool)
    .await?;

    if students.is_empty() {
        return Err(AppError::BadRequest(
            "暂无统计数据：请先导入名册并将答题卡绑定到学生，且完成阅卷".into(),
        ));
    }

    Ok(Json(ApiResponse::ok(Statistics {
        exam_id,
        student_count: students.len() as i64,
        class_avg: summary["class_avg"].as_f64().unwrap_or(0.0),
        max_total: summary["max_total"].as_f64().unwrap_or(0.0),
        min_total: summary["min_total"].as_f64().unwrap_or(0.0),
        distribution,
        questions,
        students,
    })))
}

pub fn router() -> Router<AppState> {
    Router::new().route("/api/exams/{id}/statistics", get(statistics))
}
