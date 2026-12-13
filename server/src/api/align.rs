//! 批量配准 API（文档 §4.2 / §6.1）。
//! 长任务在 spawn_blocking 中执行，内部 rayon 并行，不阻塞异步运行时。

use axum::extract::State;
use axum::Json;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::error::{AppError, AppResult};
use crate::image::corners::Point;
use crate::image::pipeline::{align_one, AlignOutcome};
use crate::template::parse_and_validate;
use crate::template::TemplateDefinition;

use super::ApiResponse;

#[derive(Debug, Deserialize)]
pub struct AlignRequest {
    /// 模板版本 id（绑定创建时的版本，保证可复现）
    pub template_id: i64,
    /// 扫描图绝对路径清单（服务端可访问，对应 §6.1 路径清单登记）
    pub image_paths: Vec<String>,
    /// 可选：四角人工校正先验（0~1 相对坐标，TL,TR,BR,BL）
    pub corner_prior: Option<[Point; 4]>,
    /// 可选： exam id；提供时把配准结果落库
    pub exam_id: Option<i64>,
    /// 区块图像输出目录；缺省不落盘
    pub output_dir: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SheetResult {
    pub image_path: String,
    pub align_status: String,
    /// 归一化四角；status=fallback 时前端展示并允许拖动校正
    pub corners: Vec<Point>,
    pub blocks: Vec<crate::image::pipeline::ExtractedBlock>,
    pub error: Option<String>,
    pub sheet_id: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct AlignSummary {
    pub total: usize,
    pub ok: usize,
    pub fallback: usize,
    pub failed: usize,
    pub sheets: Vec<SheetResult>,
}

/// 把 warp 后的区块按 bbox 切成 PNG 落盘（§4.2.1 步骤 6「区块图像落盘」）。
/// 返回与 outcome.blocks 同序的相对文件路径列表。
fn save_block_images(
    aligned: &image::GrayImage,
    outcome: &AlignOutcome,
    dir: &std::path::Path,
    stem: &str,
) -> AppResult<Vec<String>> {
    std::fs::create_dir_all(dir)
        .map_err(|e| AppError::Internal(format!("创建区块目录失败: {e}")))?;
    let mut paths = Vec::with_capacity(outcome.blocks.len());
    for (i, block) in outcome.blocks.iter().enumerate() {
        let b = &block.bbox;
        let crop = image::imageops::crop_imm(aligned, b.x, b.y, b.w.max(1), b.h.max(1));
        let name = format!("{stem}_block{:02}_{}.png", i + 1, block.block_type);
        let path = dir.join(&name);
        // crop_imm 返回的是视图，需 to_image 得到拥有数据的图像再保存
        crop.to_image()
            .save(&path)
            .map_err(|e| AppError::Internal(format!("保存区块图失败 {name}: {e}")))?;
        paths.push(path.to_string_lossy().into_owned());
    }
    Ok(paths)
}

/// 落库：answer_sheets + sheet_blocks（§5.2），含配准矩阵与区块 bbox。
async fn persist_sheet(
    pool: &PgPool,
    exam_id: i64,
    image_path: &str,
    outcome: &AlignOutcome,
    batch_id: i64,
    block_paths: &[String],
) -> AppResult<i64> {
    let homography: serde_json::Value = outcome
        .homography
        .as_ref()
        .map(|h| serde_json::to_value(h).unwrap_or(serde_json::Value::Null))
        .unwrap_or(serde_json::Value::Null);
    let sheet_id: i64 = sqlx::query_scalar(
        r#"
        INSERT INTO answer_sheets (exam_id, batch_id, image_path, align_status, homography)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING id
        "#,
    )
    .bind(exam_id)
    .bind(batch_id)
    .bind(image_path)
    .bind(&outcome.align_status)
    .bind(&homography)
    .fetch_one(pool)
    .await?;

    for (i, block) in outcome.blocks.iter().enumerate() {
        let bbox: serde_json::Value =
            serde_json::to_value(&block.bbox).unwrap_or(serde_json::Value::Null);
        let block_image = block_paths.get(i).map(String::as_str).unwrap_or(image_path);
        sqlx::query(
            r#"
            INSERT INTO sheet_blocks (sheet_id, block_type, question_no, image_path, bbox, block_index)
            VALUES ($1, $2, $3, $4, $5, $6)
            "#,
        )
        .bind(sheet_id)
        .bind(&block.block_type)
        .bind(block.question_no)
        .bind(block_image)
        .bind(&bbox)
        .bind(i as i32)
        .execute(pool)
        .await?;
    }
    Ok(sheet_id)
}

/// POST /api/align —— 批量配准。
pub async fn align(
    State(pool): State<PgPool>,
    Json(payload): Json<AlignRequest>,
) -> AppResult<Json<ApiResponse<AlignSummary>>> {
    if payload.image_paths.is_empty() {
        return Err(AppError::BadRequest("扫描图清单不能为空".into()));
    }
    if payload.image_paths.len() > 200 {
        return Err(AppError::BadRequest("单次批量上限 200 张（§6.2）".into()));
    }

    // 取模板定义（编译期校验 SQL）
    let row = sqlx::query_as!(
        TemplateRow,
        r#"SELECT definition FROM templates WHERE id = $1"#,
        payload.template_id
    )
    .fetch_optional(&pool)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("模板 {} 不存在", payload.template_id)))?;

    let def: TemplateDefinition = parse_and_validate(&row.definition)?;

    let paths = payload.image_paths.clone();
    let prior = payload.corner_prior;
    let def_for_task = def.clone();

    // CPU 密集：丢进 blocking 线程池，内部 rayon 并行
    type OneOutcome = (String, Result<(AlignOutcome, image::GrayImage), String>);
    let outcomes: Vec<OneOutcome> =
        tokio::task::spawn_blocking(move || {
            use rayon::prelude::*;
            paths
                .par_iter()
                .map(|p| {
                    let result = image::open(p)
                        .map_err(|e| format!("读取 {p} 失败: {e}"))
                        .and_then(|img| {
                            align_one(&img, &def_for_task, prior.as_ref())
                                .map_err(|e| format!("配准 {p} 失败: {e}"))
                        });
                    (p.clone(), result)
                })
                .collect()
        })
        .await
        .map_err(|e| AppError::Internal(format!("配准任务失败: {e}")))?;

    // 可选落库：创建 scan_batch，逐张写 answer_sheets
    let batch_id = match payload.exam_id {
        Some(exam_id) => {
            let bid: i64 = sqlx::query_scalar(
                "INSERT INTO scan_batches (exam_id, label) VALUES ($1, $2) RETURNING id",
            )
            .bind(exam_id)
            .bind(format!("align-{}", chrono::Utc::now().timestamp()))
            .fetch_one(&pool)
            .await?;
            Some((exam_id, bid))
        }
        None => None,
    };

    let mut ok = 0usize;
    let mut fallback = 0usize;
    let mut failed = 0usize;
    let mut sheets = Vec::with_capacity(outcomes.len());

    for (path, result) in outcomes {
        match result {
            Ok((outcome, aligned)) => {
                match outcome.align_status.as_str() {
                    "ok" => ok += 1,
                    "fallback" => fallback += 1,
                    _ => failed += 1,
                }
                // 区块切图落盘：仅在需要落库或显式给 output_dir 时执行
                let block_paths = if batch_id.is_some() || payload.output_dir.is_some() {
                    let base = payload
                        .output_dir
                        .as_deref()
                        .unwrap_or("data/scans/blocks");
                    let dir = std::path::Path::new(base);
                    let stem = std::path::Path::new(&path)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("sheet");
                    save_block_images(&aligned, &outcome, dir, stem)?
                } else {
                    Vec::new()
                };
                let sheet_id = if let Some((exam_id, bid)) = batch_id {
                    Some(
                        persist_sheet(&pool, exam_id, &path, &outcome, bid, &block_paths).await?,
                    )
                } else {
                    None
                };
                sheets.push(SheetResult {
                    image_path: path,
                    align_status: outcome.align_status,
                    corners: outcome.corners,
                    blocks: outcome.blocks,
                    error: outcome.error,
                    sheet_id,
                });
            }
            Err(e) => {
                failed += 1;
                sheets.push(SheetResult {
                    image_path: path,
                    align_status: "failed".into(),
                    corners: vec![],
                    blocks: vec![],
                    error: Some(e),
                    sheet_id: None,
                });
            }
        }
    }

    Ok(Json(ApiResponse::ok(AlignSummary {
        total: sheets.len(),
        ok,
        fallback,
        failed,
        sheets,
    })))
}

#[derive(sqlx::FromRow)]
struct TemplateRow {
    definition: serde_json::Value,
}
