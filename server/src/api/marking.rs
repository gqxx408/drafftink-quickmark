//! 阅卷 API（文档 §6.1）：考试/标准答案、选择题识别、存疑复核、主观题给分。
//! 客观题仅选择题（§4.3，用户约定）；主观题键盘流工作台（§4.4）。

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::error::{AppError, AppResult};
use crate::marking::objective::recognize_choices_with_count;
use crate::template::{Block, TemplateDefinition};

use super::{ApiResponse, AppState};

// ── 请求/响应模型 ─────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct CreateExam {
    pub name: String,
    pub subject: String,
    pub template_id: i64,
    pub template_version: i32,
    pub held_at: Option<chrono::NaiveDate>,
}

#[derive(Debug, Deserialize)]
pub struct AnswerItem {
    pub question_no: i32,
    pub q_type: String, // objective / subjective
    pub answer: Option<String>,
    pub full_score: f64,
}

#[derive(Debug, Deserialize)]
pub struct BulkAnswers {
    pub answers: Vec<AnswerItem>,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct AnswerItemOut {
    pub question_no: i32,
    pub q_type: String,
    pub answer: Option<String>,
    pub full_score: f64,
}

#[derive(Debug, Serialize)]
pub struct Exam {
    pub id: i64,
    pub name: String,
    pub subject: String,
    pub template_id: i64,
    pub template_version: i32,
    pub status: String,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct UncertainItem {
    pub sheet_id: i64,
    pub question_no: i32,
    /// 识别最高项，供复核参考
    pub detected: Option<String>,
    /// 选择题区块图（老师据此人工确认）
    pub image_path: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ConfirmItem {
    pub sheet_id: i64,
    pub question_no: i32,
    pub answer: String, // 老师确认的最终选项
}

#[derive(Debug, Deserialize)]
pub struct ConfirmBulk {
    pub items: Vec<ConfirmItem>,
}

#[derive(Debug, Serialize)]
pub struct MarkingSlice {
    pub sheet_id: i64,
    pub question_no: i32,
    pub full_score: f64,
    pub image_path: String,
    /// 已给的分（若有），供撤销时参考
    pub existing_score: Option<f64>,
    pub existing_comment: Option<String>,
    /// 纸张页眉展示（参考工作台）
    pub student_no: Option<String>,
    pub student_name: Option<String>,
    pub class_id: Option<String>,
    /// 本场主观题进度：已给分题数 / 应给分题数
    pub marked_count: i64,
    pub total_count: i64,
}

#[derive(Debug, Deserialize)]
pub struct ScoreSubmit {
    pub sheet_id: i64,
    pub question_no: i32,
    pub score: f64,
    pub comment: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ScoreBulk {
    pub scores: Vec<ScoreSubmit>,
}

#[derive(Debug, Deserialize)]
pub struct PageQuery {
    #[serde(default = "default_page")]
    pub page: i64,
    #[serde(default = "default_size")]
    pub size: i64,
}
fn default_page() -> i64 {
    1
}
fn default_size() -> i64 {
    50
}

// ── 考试与标准答案 ────────────────────────────────────────────

/// POST /api/exams —— 创建考试，绑定模板与版本（§6.1）
pub async fn create_exam(
    State(pool): State<PgPool>,
    Json(payload): Json<CreateExam>,
) -> AppResult<Json<ApiResponse<Exam>>> {
    if payload.name.trim().is_empty() {
        return Err(AppError::BadRequest("考试名不能为空".into()));
    }
    let id: i64 = sqlx::query_scalar(
        r#"
        INSERT INTO exams (name, subject, template_id, template_version, held_at)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING id
        "#,
    )
    .bind(&payload.name)
    .bind(&payload.subject)
    .bind(payload.template_id)
    .bind(payload.template_version)
    .bind(payload.held_at)
    .fetch_one(&pool)
    .await?;
    Ok(Json(ApiResponse::ok(Exam {
        id,
        name: payload.name,
        subject: payload.subject,
        template_id: payload.template_id,
        template_version: payload.template_version,
        status: "draft".into(),
    })))
}

/// 关键操作自动推进考试状态（不回退，仅向前）
pub(crate) async fn advance_status(pool: &PgPool, exam_id: i64, target: &str) {
    let _ = sqlx::query(
        r#"
        UPDATE exams SET status = $2
        WHERE id = $1 AND CASE status
            WHEN 'draft' THEN $2 IN ('scanning','marking','published')
            WHEN 'scanning' THEN $2 IN ('marking','published')
            WHEN 'marking' THEN $2 = 'published'
            ELSE FALSE END
        "#,
    )
    .bind(exam_id)
    .bind(target)
    .execute(pool)
    .await;
}

/// 考试状态合法流转：draft → scanning → marking → published（允许停在任意阶段）
fn can_transition(from: &str, to: &str) -> bool {
    let order = |s: &str| match s {
        "draft" => 0,
        "scanning" => 1,
        "marking" => 2,
        "published" => 3,
        _ => -1,
    };
    let (a, b) = (order(from), order(to));
    a >= 0 && b >= 0 && b >= a
}

/// POST /api/exams/{id}/status —— 显式推进考试状态（不回退）
#[derive(Debug, Deserialize)]
pub struct StatusChange {
    pub status: String,
}

pub async fn change_status(
    State(pool): State<PgPool>,
    Path(exam_id): Path<i64>,
    Json(payload): Json<StatusChange>,
) -> AppResult<Json<ApiResponse<serde_json::Value>>> {
    let current: String = sqlx::query_scalar("SELECT status FROM exams WHERE id = $1")
        .bind(exam_id)
        .fetch_optional(&pool)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("考试 {exam_id} 不存在")))?;
    if !can_transition(&current, &payload.status) {
        return Err(AppError::BadRequest(format!(
            "非法状态流转：{current} → {}（仅允许 draft→scanning→marking→published）",
            payload.status
        )));
    }
    sqlx::query("UPDATE exams SET status = $2 WHERE id = $1")
        .bind(exam_id)
        .bind(&payload.status)
        .execute(&pool)
        .await?;
    Ok(Json(ApiResponse::ok(serde_json::json!({
        "exam_id": exam_id,
        "status": payload.status,
    }))))
}

/// GET /api/exams —— 考试列表
pub async fn list_exams(
    State(pool): State<PgPool>,
) -> AppResult<Json<ApiResponse<Vec<Exam>>>> {
    let rows = sqlx::query_as!(
        Exam,
        r#"SELECT id, name, subject, template_id, template_version, status FROM exams ORDER BY id DESC"#
    )
    .fetch_all(&pool)
    .await?;
    Ok(Json(ApiResponse::ok(rows)))
}

/// 从 objective 区块灰度图裁出某题的选项行（含上下 1/8 行余量）。
/// 返回 None 表示越界；调用方把结果保存为复核图。
pub fn question_row_crop(
    block: &image::GrayImage,
    question_no: i32,
    start: i32,
    questions: usize,
) -> Option<image::GrayImage> {
    if questions == 0 || question_no < start || question_no >= start + questions as i32 {
        return None;
    }
    let row = (question_no - start) as u32;
    let row_h = block.height() / questions as u32;
    if row_h == 0 {
        return None;
    }
    let y0 = row.saturating_mul(row_h).saturating_sub(row_h / 8);
    let y1 = ((row + 1) * row_h + row_h / 8).min(block.height());
    if y1 <= y0 {
        return None;
    }
    Some(image::imageops::crop_imm(block, 0, y0, block.width(), y1 - y0).to_image())
}

/// GET /api/exams/{id}/answers —— 读取已录入的标准答案，供编辑器回填
pub async fn get_answers(
    State(pool): State<PgPool>,
    Path(exam_id): Path<i64>,
) -> AppResult<Json<ApiResponse<Vec<AnswerItemOut>>>> {
    let rows: Vec<AnswerItemOut> = sqlx::query_as(
        r#"
        SELECT question_no, q_type, answer, full_score::float8 AS full_score
        FROM exam_answers WHERE exam_id = $1 ORDER BY question_no
        "#,
    )
    .bind(exam_id)
    .fetch_all(&pool)
    .await?;
    Ok(Json(ApiResponse::ok(rows)))
}

/// POST /api/exams/{id}/answers —— 批量写标准答案（§6.1）
pub async fn put_answers(
    State(pool): State<PgPool>,
    Path(exam_id): Path<i64>,
    Json(payload): Json<BulkAnswers>,
) -> AppResult<Json<ApiResponse<serde_json::Value>>> {
    if payload.answers.is_empty() {
        return Err(AppError::BadRequest("答案清单不能为空".into()));
    }
    let mut tx = pool.begin().await?;
    for a in &payload.answers {
        if a.question_no <= 0 || !(0.0..=1000.0).contains(&a.full_score) {
            return Err(AppError::BadRequest(format!(
                "题号或满分非法: q{}",
                a.question_no
            )));
        }
        sqlx::query(
            r#"
            INSERT INTO exam_answers (exam_id, question_no, q_type, answer, full_score)
            VALUES ($1, $2, $3, $4, $5)
            ON CONFLICT (exam_id, question_no)
            DO UPDATE SET q_type = EXCLUDED.q_type, answer = EXCLUDED.answer, full_score = EXCLUDED.full_score
            "#,
        )
        .bind(exam_id)
        .bind(a.question_no)
        .bind(&a.q_type)
        .bind(&a.answer)
        .bind(a.full_score)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(Json(ApiResponse::ok(serde_json::json!({
        "exam_id": exam_id,
        "count": payload.answers.len()
    }))))
}

// ── 选择题识别 ────────────────────────────────────────────────

/// 取考试的模板定义（绑定创建时的版本，保证可复现）
async fn exam_definition(pool: &PgPool, exam_id: i64) -> AppResult<TemplateDefinition> {
    let def: serde_json::Value = sqlx::query_scalar(
        r#"
        SELECT t.definition FROM exams e
        JOIN templates t ON t.name = (
            SELECT name FROM templates WHERE id = e.template_id
        ) AND t.version = e.template_version
        WHERE e.id = $1
        "#,
    )
    .bind(exam_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("考试 {exam_id} 的模板版本不存在")))?;
    let parsed: TemplateDefinition = serde_json::from_value(def)
        .map_err(|e| AppError::Internal(format!("模板定义解析失败: {e}")))?;
    Ok(parsed)
}

#[derive(Debug, Serialize)]
pub struct RecognizeSummary {
    pub total_sheets: i64,
    pub recognized: usize,
    pub uncertain: usize,
}

/// POST /api/exams/{id}/recognize —— 对已配准的选择题区块批量识别并入库（§4.3）
pub async fn recognize(
    State(pool): State<PgPool>,
    Path(exam_id): Path<i64>,
) -> AppResult<Json<ApiResponse<RecognizeSummary>>> {
    advance_status(&pool, exam_id, "marking").await;
    let def = exam_definition(&pool, exam_id).await?;
    let objective_blocks: Vec<(usize, String, Vec<String>, i32, usize)> = def
        .blocks
        .iter()
        .enumerate()
        .filter_map(|(idx, b)| match b {
            Block::Objective {
                options,
                questions,
                start,
                ..
            } => Some((
                idx,
                format!("objective_{idx}"),
                options.clone(),
                *start as i32,
                *questions as usize,
            )),
            _ => None,
        })
        .collect();
    if objective_blocks.is_empty() {
        return Err(AppError::BadRequest("模板没有选择题区块".into()));
    }

    // 取该考试配准完成的答题卡
    let sheets: Vec<(i64, String)> = sqlx::query_as(
        r#"SELECT id, image_path FROM answer_sheets WHERE exam_id = $1 AND align_status IN ('ok','fallback') ORDER BY id"#,
    )
    .bind(exam_id)
    .fetch_all(&pool)
    .await?;

    let mut recognized = 0usize;
    let mut uncertain_count = 0usize;
    let review_dir = std::path::Path::new("data/review");
    if std::fs::create_dir_all(review_dir).is_err() {
        tracing::warn!("无法创建复核裁剪图目录 {:?}", review_dir);
    }

    for (sheet_id, _sheet_path) in &sheets {
        for (idx, _, options, start, questions) in &objective_blocks {
            // 取该区块切图路径
            let block_path: Option<String> = sqlx::query_scalar(
                r#"
                SELECT image_path FROM sheet_blocks
                WHERE sheet_id = $1 AND block_type = 'objective' AND block_index = $2
                LIMIT 1
                "#,
            )
            .bind(sheet_id)
            .bind(*idx as i32)
            .fetch_optional(&pool)
            .await?;
            let block_path = match block_path {
                Some(p) => p,
                None => continue, // 该 sheet 未切出此区块，跳过
            };
            let img = match image::open(&block_path) {
                Ok(im) => im.to_luma8(),
                Err(_) => continue,
            };
            let answers = recognize_choices_with_count(&img, options, *start, *questions, None);

            for a in answers {
                // 查标准答案判定得分；uncertain 得分留空待复核
                let standard: Option<(Option<String>, f64)> = sqlx::query_as(
                    // NUMERIC 需 ::float8 才能解码到 Rust f64
                    "SELECT answer, full_score::float8 FROM exam_answers WHERE exam_id = $1 AND question_no = $2",
                )
                .bind(exam_id)
                .bind(a.question_no)
                .fetch_optional(&pool)
                .await?;
                let score = match (&standard, &a.detected, a.uncertain) {
                    (Some((Some(std), full)), Some(det), false) => {
                        Some(if std == det { *full } else { 0.0 })
                    }
                    _ => None,
                };
                // 存疑项：从 objective 区块图按题行裁出「该题全部选项」供复核页直观查看
                let review_image = if a.uncertain {
                    question_row_crop(&img, a.question_no, *start, *questions).and_then(|crop| {
                        let p = review_dir.join(format!("s{}_q{}.png", sheet_id, a.question_no));
                        crop.save(&p).ok().map(|()| p.to_string_lossy().into_owned())
                    })
                } else {
                    None
                };
                sqlx::query(
                    r#"
                    INSERT INTO objective_answers (sheet_id, question_no, detected, uncertain, score, review_image_path)
                    VALUES ($1, $2, $3, $4, $5, $6)
                    ON CONFLICT (sheet_id, question_no)
                    DO UPDATE SET detected = EXCLUDED.detected, uncertain = EXCLUDED.uncertain,
                                  score = EXCLUDED.score, review_image_path = EXCLUDED.review_image_path
                    "#,
                )
                .bind(sheet_id)
                .bind(a.question_no)
                .bind(&a.detected)
                .bind(a.uncertain)
                .bind(score)
                .bind(&review_image)
                .execute(&pool)
                .await?;
                recognized += 1;
                if a.uncertain {
                    uncertain_count += 1;
                }
            }
        }
    }

    Ok(Json(ApiResponse::ok(RecognizeSummary {
        total_sheets: sheets.len() as i64,
        recognized,
        uncertain: uncertain_count,
    })))
}

/// GET /api/exams/{id}/uncertain —— 存疑复核队列（§6.1，分页）
pub async fn uncertain_queue(
    State(pool): State<PgPool>,
    Path(exam_id): Path<i64>,
    Query(page): Query<PageQuery>,
) -> AppResult<Json<ApiResponse<Vec<UncertainItem>>>> {
    let size = page.size.clamp(1, 200);
    let offset = (page.page - 1).max(0) * size;
    let rows: Vec<UncertainItem> = sqlx::query_as(
        r#"
        SELECT o.sheet_id, o.question_no, o.detected,
               COALESCE(o.review_image_path, sb.image_path, a.image_path) AS image_path
        FROM objective_answers o
        JOIN answer_sheets a ON a.id = o.sheet_id
        LEFT JOIN sheet_blocks sb ON sb.sheet_id = o.sheet_id AND sb.block_type = 'objective'
        WHERE a.exam_id = $1 AND o.uncertain = TRUE AND o.confirmed IS NULL
        ORDER BY o.sheet_id, o.question_no
        LIMIT $2 OFFSET $3
        "#,
    )
    .bind(exam_id)
    .bind(size)
    .bind(offset)
    .fetch_all(&pool)
    .await?;
    Ok(Json(ApiResponse::ok(rows)))
}

/// POST /api/review/objective —— 批量确认存疑项（§6.1）
pub async fn review_objective(
    State(pool): State<PgPool>,
    Json(payload): Json<ConfirmBulk>,
) -> AppResult<Json<ApiResponse<serde_json::Value>>> {
    if payload.items.is_empty() {
        return Err(AppError::BadRequest("确认清单不能为空".into()));
    }
    let mut tx = pool.begin().await?;
    for item in &payload.items {
        // 取标准答案与满分算分
        let rule: Option<(Option<String>, f64)> = sqlx::query_as(
            r#"
            SELECT ea.answer, ea.full_score::float8 FROM exam_answers ea
            JOIN answer_sheets a ON a.exam_id = ea.exam_id
            WHERE a.id = $1 AND ea.question_no = $2
            "#,
        )
        .bind(item.sheet_id)
        .bind(item.question_no)
        .fetch_optional(&mut *tx)
        .await?;
        let score = match rule {
            Some((Some(std), full)) if std == item.answer => Some(full),
            Some(_) => Some(0.0),
            None => None,
        };
        sqlx::query(
            r#"
            UPDATE objective_answers
            SET confirmed = $3, score = COALESCE($4, score), uncertain = FALSE
            WHERE sheet_id = $1 AND question_no = $2
            "#,
        )
        .bind(item.sheet_id)
        .bind(item.question_no)
        .bind(&item.answer)
        .bind(score)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(Json(ApiResponse::ok(serde_json::json!({ "confirmed": payload.items.len() }))))
}

// ── 主观题阅卷 ────────────────────────────────────────────────

/// 组装单个主观题切片（含学生信息、已给分、全场进度），供 next 与按题定位复用。
async fn build_slice(
    pool: &PgPool,
    exam_id: i64,
    sheet_id: i64,
    qno: i32,
    image_path: String,
    full_score: f64,
) -> AppResult<MarkingSlice> {
    let existing: Option<(Option<f64>, Option<String>)> = sqlx::query_as(
        "SELECT score, comment FROM subjective_scores WHERE sheet_id = $1 AND question_no = $2",
    )
    .bind(sheet_id)
    .bind(qno)
    .fetch_optional(pool)
    .await?;

    let student: Option<(Option<String>, Option<String>, Option<String>)> = sqlx::query_as(
        r#"
        SELECT st.student_no, st.name, st.class_id
        FROM answer_sheets a LEFT JOIN students st ON st.id = a.student_id
        WHERE a.id = $1
        "#,
    )
    .bind(sheet_id)
    .fetch_optional(pool)
    .await?;
    let (student_no, student_name, class_id) = student.unwrap_or((None, None, None));

    let marked_count: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*) FROM subjective_scores ss
        JOIN answer_sheets a ON a.id = ss.sheet_id
        WHERE a.exam_id = $1
        "#,
    )
    .bind(exam_id)
    .fetch_one(pool)
    .await?;
    let total_count: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*) FROM sheet_blocks sb
        JOIN answer_sheets a ON a.id = sb.sheet_id
        WHERE a.exam_id = $1 AND sb.block_type = 'subjective'
        "#,
    )
    .bind(exam_id)
    .fetch_one(pool)
    .await?;

    Ok(MarkingSlice {
        sheet_id,
        question_no: qno,
        full_score,
        image_path,
        existing_score: existing.as_ref().and_then(|e| e.0),
        existing_comment: existing.as_ref().and_then(|e| e.1.clone()),
        student_no,
        student_name,
        class_id,
        marked_count,
        total_count,
    })
}

/// GET /api/exams/{id}/marking/next —— 取下一份待阅主观题切片（§6.1，预取下一张）
pub async fn marking_next(
    State(pool): State<PgPool>,
    Path(exam_id): Path<i64>,
) -> AppResult<Json<ApiResponse<Option<MarkingSlice>>>> {
    let def = exam_definition(&pool, exam_id).await?;
    let subjective: Vec<(i32, f64)> = def
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Subjective { id, full_score, .. } => Some((*id as i32, *full_score)),
            _ => None,
        })
        .collect();
    if subjective.is_empty() {
        return Ok(Json(ApiResponse::ok(None)));
    }

    // 找第一张存在未给分主观题的答题卡
    let sheet_id: Option<i64> = sqlx::query_scalar(
        r#"
        SELECT a.id FROM answer_sheets a
        WHERE a.exam_id = $1 AND a.align_status IN ('ok','fallback')
          AND EXISTS (
            SELECT 1 FROM sheet_blocks sb
            WHERE sb.sheet_id = a.id AND sb.block_type = 'subjective'
              AND NOT EXISTS (
                SELECT 1 FROM subjective_scores ss
                WHERE ss.sheet_id = a.id AND ss.question_no = sb.question_no
              )
          )
        ORDER BY a.id
        LIMIT 1
        "#,
    )
    .bind(exam_id)
    .fetch_optional(&pool)
    .await?;

    let Some(sheet_id) = sheet_id else {
        return Ok(Json(ApiResponse::ok(None)));
    };

    // 取该 sheet 第一道未给分主观题
    let (qno, image_path): (i32, String) = sqlx::query_as(
        r#"
        SELECT sb.question_no, sb.image_path FROM sheet_blocks sb
        WHERE sb.sheet_id = $1 AND sb.block_type = 'subjective'
          AND NOT EXISTS (
            SELECT 1 FROM subjective_scores ss
            WHERE ss.sheet_id = sb.sheet_id AND ss.question_no = sb.question_no
          )
        ORDER BY sb.question_no
        LIMIT 1
        "#,
    )
    .bind(sheet_id)
    .fetch_one(&pool)
    .await?;

    let full_score = subjective
        .iter()
        .find(|(q, _)| *q == qno)
        .map(|(_, f)| *f)
        .unwrap_or(10.0);
    let slice = build_slice(&pool, exam_id, sheet_id, qno, image_path, full_score).await?;
    Ok(Json(ApiResponse::ok(Some(slice))))
}

/// GET /api/exams/{id}/marking/slice?sheet_id=&question_no= —— 按学生/题号定位切片（回看/改分）
pub async fn marking_slice(
    State(pool): State<PgPool>,
    Path(exam_id): Path<i64>,
    Query(q): Query<SliceQuery>,
) -> AppResult<Json<ApiResponse<Option<MarkingSlice>>>> {
    let (qno, image_path, full_score): (i32, String, f64) = sqlx::query_as(
        r#"
        SELECT sb.question_no, sb.image_path,
               COALESCE(ea.full_score::float8, 10.0) AS full_score
        FROM sheet_blocks sb
        JOIN answer_sheets a ON a.id = sb.sheet_id
        LEFT JOIN exam_answers ea ON ea.exam_id = a.exam_id AND ea.question_no = sb.question_no
        WHERE sb.sheet_id = $1 AND sb.question_no = $2 AND a.exam_id = $3
          AND sb.block_type = 'subjective'
        LIMIT 1
        "#,
    )
    .bind(q.sheet_id)
    .bind(q.question_no)
    .bind(exam_id)
    .fetch_optional(&pool)
    .await?
    .ok_or_else(|| AppError::NotFound("主观题切片不存在".into()))?;
    let slice = build_slice(&pool, exam_id, q.sheet_id, qno, image_path, full_score).await?;
    Ok(Json(ApiResponse::ok(Some(slice))))
}

#[derive(Debug, Deserialize)]
pub struct SliceQuery {
    pub sheet_id: i64,
    pub question_no: i32,
}

/// GET /api/exams/{id}/marking/progress —— 全部主观题给分状态（按学生/题号回看定位）
pub async fn marking_progress(
    State(pool): State<PgPool>,
    Path(exam_id): Path<i64>,
) -> AppResult<Json<ApiResponse<Vec<MarkingProgressItem>>>> {
    let rows: Vec<MarkingProgressItem> = sqlx::query_as(
        r#"
        SELECT a.id AS sheet_id, st.student_no, st.name AS student_name,
               sb.question_no, sb.image_path,
               ss.score::float8 AS score, ss.comment,
               (ss.score IS NOT NULL) AS marked
        FROM sheet_blocks sb
        JOIN answer_sheets a ON a.id = sb.sheet_id
        LEFT JOIN students st ON st.id = a.student_id
        LEFT JOIN subjective_scores ss ON ss.sheet_id = a.id AND ss.question_no = sb.question_no
        WHERE a.exam_id = $1 AND sb.block_type = 'subjective'
        ORDER BY a.id, sb.question_no
        LIMIT 2000
        "#,
    )
    .bind(exam_id)
    .fetch_all(&pool)
    .await?;
    Ok(Json(ApiResponse::ok(rows)))
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct MarkingProgressItem {
    pub sheet_id: i64,
    pub student_no: Option<String>,
    pub student_name: Option<String>,
    pub question_no: i32,
    pub image_path: String,
    pub score: Option<f64>,
    pub comment: Option<String>,
    pub marked: bool,
}

/// DELETE /api/marking/subjective?sheet_id=&question_no= —— 打回重批（删除该题给分）
pub async fn reset_subjective(
    State(pool): State<PgPool>,
    Query(q): Query<SliceQuery>,
) -> AppResult<Json<ApiResponse<serde_json::Value>>> {
    let n = sqlx::query("DELETE FROM subjective_scores WHERE sheet_id = $1 AND question_no = $2")
        .bind(q.sheet_id)
        .bind(q.question_no)
        .execute(&pool)
        .await?
        .rows_affected();
    Ok(Json(ApiResponse::ok(serde_json::json!({ "reset": n }))))
}

/// POST /api/marking/subjective —— 提交给分与批注（§6.1，支持批量）
pub async fn submit_subjective(
    State(pool): State<PgPool>,
    Json(payload): Json<ScoreBulk>,
) -> AppResult<Json<ApiResponse<serde_json::Value>>> {
    if payload.scores.is_empty() {
        return Err(AppError::BadRequest("给分清单不能为空".into()));
    }
    if let Some(first) = payload.scores.first() {
        let exam_id: Option<i64> =
            sqlx::query_scalar("SELECT exam_id FROM answer_sheets WHERE id = $1")
                .bind(first.sheet_id)
                .fetch_optional(&pool)
                .await?;
        if let Some(exam_id) = exam_id {
            advance_status(&pool, exam_id, "marking").await;
        }
    }
    let mut tx = pool.begin().await?;
    for s in &payload.scores {
        if !(0.0..=1000.0).contains(&s.score) {
            return Err(AppError::BadRequest(format!("分数非法: {}", s.score)));
        }
        sqlx::query(
            r#"
            INSERT INTO subjective_scores (sheet_id, question_no, score, comment, marked_by)
            VALUES ($1, $2, $3, $4, NULL)
            ON CONFLICT (sheet_id, question_no)
            DO UPDATE SET score = EXCLUDED.score, comment = EXCLUDED.comment, marked_at = now()
            "#,
        )
        .bind(s.sheet_id)
        .bind(s.question_no)
        .bind(s.score)
        .bind(&s.comment)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(Json(ApiResponse::ok(serde_json::json!({ "saved": payload.scores.len() }))))
}

/// POST /api/exams/{id}/finalize —— 汇总单张总分到 answer_sheets.total_score
pub async fn finalize_scores(
    State(pool): State<PgPool>,
    Path(exam_id): Path<i64>,
) -> AppResult<Json<ApiResponse<serde_json::Value>>> {
    // 用相关子查询分别求和，避免 objective × subjective 的笛卡尔积导致重复计分
    sqlx::query(
        r#"
        UPDATE answer_sheets a
        SET total_score =
            COALESCE((SELECT SUM(o.score) FROM objective_answers o WHERE o.sheet_id = a.id), 0)
          + COALESCE((SELECT SUM(ss.score) FROM subjective_scores ss WHERE ss.sheet_id = a.id), 0)
        WHERE a.exam_id = $1
        "#,
    )
    .bind(exam_id)
    .execute(&pool)
    .await?;
    Ok(Json(ApiResponse::ok(serde_json::json!({ "exam_id": exam_id }))))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/exams", get(list_exams).post(create_exam))
        .route("/api/exams/{id}/status", post(change_status))
        .route(
            "/api/exams/{id}/answers",
            get(get_answers).post(put_answers),
        )
        .route("/api/exams/{id}/recognize", post(recognize))
        .route("/api/exams/{id}/uncertain", get(uncertain_queue))
        .route("/api/exams/{id}/marking/next", get(marking_next))
        .route("/api/exams/{id}/marking/slice", get(marking_slice))
        .route("/api/exams/{id}/marking/progress", get(marking_progress))
        .route("/api/exams/{id}/finalize", post(finalize_scores))
        .route("/api/review/objective", post(review_objective))
        .route("/api/marking/subjective", post(submit_subjective).delete(reset_subjective))
}

#[cfg(test)]
mod tests {
    use super::question_row_crop;
    use image::{GrayImage, Luma};

    #[test]
    fn exam_status_only_advances() {
        use super::can_transition;
        assert!(can_transition("draft", "scanning"));
        assert!(can_transition("scanning", "marking"));
        assert!(can_transition("marking", "published"));
        assert!(can_transition("draft", "published")); // 允许跳过（如交换包直入）
        assert!(!can_transition("published", "draft"));
        assert!(!can_transition("marking", "scanning"));
        assert!(!can_transition("draft", "unknown"));
    }

    #[test]
    fn crops_requested_question_row_with_margin() {
        // 4 题 × 40px 高，第 3 题（题号 13，start=11）应落在 y=80..120 附近
        let img = GrayImage::from_pixel(200, 160, Luma([255]));
        let crop = question_row_crop(&img, 13, 11, 4).unwrap();
        assert_eq!(crop.width(), 200);
        assert!(crop.height() >= 40 && crop.height() <= 50, "h={}", crop.height());
        assert!(question_row_crop(&img, 10, 11, 4).is_none());
        assert!(question_row_crop(&img, 15, 11, 4).is_none());
    }
}
