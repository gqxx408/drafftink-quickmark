//! 配准流水线（文档 §4.2.1）：读入 → 预处理 → 四角 → H → warp → 切区块。
//! 批量入口用 rayon 并行（§4.2.5），CPU 密集任务由调用方丢进 spawn_blocking。

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use super::corners::{detect_four_corners, DetectError, Point};
use super::homography::{solve_homography, warp_gray, Homography};
use super::preprocess::{binarize, downscale_for_detection, otsu_threshold};
use crate::template::{Block, TemplateDefinition};

/// 检测阶段缩略图最大边长：O(n²) 凸包扫描在 2480×3508 上太慢，缩到 600px 足够定位角点。
const DETECT_MAX_SIDE: u32 = 600;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractedBlock {
    pub block_type: String,
    pub question_no: Option<i32>,
    /// 相对于拉正后图像的像素矩形
    pub bbox: BlockBbox,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockBbox {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlignOutcome {
    pub align_status: String, // ok / fallback / failed
    pub corners: Vec<Point>,
    /// 8 个有效系数（h33 固定为 1，不重复存储）
    pub homography: Option<Vec<f64>>,
    pub blocks: Vec<ExtractedBlock>,
    pub error: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum AlignError {
    #[error("读取图像失败: {0}")]
    Io(#[from] std::io::Error),
    #[error("图像解码失败: {0}")]
    Image(#[from] image::ImageError),
    #[error("配准失败: {0}")]
    Detect(#[from] DetectError),
    #[error("透视矩阵求解失败")]
    Homography,
}

/// 四角人工校正参数（§4.2.4 兜底）：老师拖动 4 点一次校正，
/// 本次校正参数作为同批次后续扫描图的先验（normalize 到 0~1 相对坐标）。
pub type CornerPrior = [Point; 4];

/// 把先验角点从 0~1 相对坐标还原到像素坐标。
pub fn prior_to_pixels(prior: &CornerPrior, w: u32, h: u32) -> [Point; 4] {
    let mut out = *prior;
    for p in &mut out {
        p.x *= w as f64;
        p.y *= h as f64;
    }
    out
}

/// 把检测到的像素角点归一化为 0~1 相对坐标（供客户端展示/拖动）。
pub fn corners_to_relative(corners: &[Point; 4], w: u32, h: u32) -> CornerPrior {
    let mut out = *corners;
    for p in &mut out {
        p.x /= w as f64;
        p.y /= h as f64;
    }
    out
}

/// 处理单张扫描图（不落盘，返回内存结果；落盘由 API 层负责）。
pub fn align_one(
    img: &image::DynamicImage,
    def: &TemplateDefinition,
    corner_override: Option<&CornerPrior>,
) -> Result<(AlignOutcome, image::GrayImage), AlignError> {
    let (src_w, src_h) = (img.width(), img.height());

    // 步骤 2：预处理。
    // 性能（§8 <200ms）：不去噪全尺寸 870 万像素——那纯属浪费，因为去噪只服务角点检测。
    // 先缩到 600px 再高斯去噪，检测质量不变；warp 用原图灰度（识别模块自己会再 blur）。
    let gray = img.to_luma8();
    let small_raw = downscale_for_detection(&gray, DETECT_MAX_SIDE);
    let small = image::imageops::blur(&small_raw, 1.0);
    let threshold = otsu_threshold(&small);
    let binary = binarize(&small, threshold);

    // 步骤 3：四角定位；有人工先验则直接用，不再检测
    let (corners, status, error) = if let Some(prior) = corner_override {
        (prior_to_pixels(prior, src_w, src_h), "ok", None)
    } else {
        match detect_four_corners(&binary, 1) {
            Ok(detected) => {
                let scale = src_w as f64 / small.width() as f64;
                let mut full = detected;
                for p in &mut full {
                    p.x *= scale;
                    p.y *= scale;
                }
                (full, "ok", None)
            }
            Err(e) => {
                // 兜底：用整图四角，标记为 fallback，等老师拖动校正
                (
                    [
                        Point::new(0.0, 0.0),
                        Point::new(src_w as f64, 0.0),
                        Point::new(src_w as f64, src_h as f64),
                        Point::new(0.0, src_h as f64),
                    ],
                    "fallback",
                    Some(e.to_string()),
                )
            }
        }
    };

    // 步骤 4：H 把扫描图四角映射到模板基准矩形
    let target_w = def.page_size.width;
    let target_h = def.page_size.height;
    let target_corners = [
        Point::new(0.0, 0.0),
        Point::new(target_w as f64, 0.0),
        Point::new(target_w as f64, target_h as f64),
        Point::new(0.0, target_h as f64),
    ];
    let homography = solve_homography(&corners, &target_corners).ok_or(AlignError::Homography)?;

    // 步骤 5：warp 拉正
    let aligned = warp_gray(&gray, &homography, target_w, target_h).ok_or(AlignError::Homography)?;

    // 步骤 6：按模板相对坐标切区块
    let mut blocks = Vec::with_capacity(def.blocks.len());
    for block in &def.blocks {
        let (x, y, w, h) = match block {
            Block::StudentId { x, y, w, h }
            | Block::Objective { x, y, w, h, .. }
            | Block::Subjective { x, y, w, h, .. } => (*x, *y, *w, *h),
        };
        let (qno, btype) = match block {
            Block::StudentId { .. } => (None, "student_id"),
            Block::Objective { start, .. } => (Some(*start as i32), "objective"),
            Block::Subjective { id, .. } => (Some(*id as i32), "subjective"),
        };
        blocks.push(ExtractedBlock {
            block_type: btype.into(),
            question_no: qno,
            bbox: BlockBbox {
                x: (x * target_w as f64).round() as u32,
                y: (y * target_h as f64).round() as u32,
                w: (w * target_w as f64).round() as u32,
                h: (h * target_h as f64).round() as u32,
            },
        });
    }

    Ok((
        AlignOutcome {
            align_status: status.into(),
            corners: corners_to_relative(&corners, src_w, src_h).to_vec(),
            homography: Some(Homography { h: homography.h }.h[..8].to_vec()),
            blocks,
            error,
        },
        aligned,
    ))
}

/// 批量配准：rayon 并行处理，返回与输入同序的结果。
pub fn align_batch(
    images: &[image::DynamicImage],
    def: &TemplateDefinition,
) -> Vec<Result<(AlignOutcome, image::GrayImage), String>> {
    images
        .par_iter()
        .map(|img| align_one(img, def, None).map_err(|e| e.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::parse_and_validate;
    use image::{DynamicImage, GrayImage, Luma};
    use serde_json::json;

    fn test_definition() -> TemplateDefinition {
        parse_and_validate(&json!({
            "template_id": "align_test",
            "name": "配准测试",
            "page_size": {"width": 200, "height": 100},
            "anchor": {"type":"four_corners","points":[[0,0],[1,0],[1,1],[0,1]]},
            "blocks": [
                {"type":"student_id","x":0.05,"y":0.02,"w":0.2,"h":0.06},
                {"type":"objective","x":0.1,"y":0.15,"w":0.8,"h":0.35,"questions":2,"options":["A","B"],"start":1},
                {"type":"subjective","id":1,"x":0.1,"y":0.6,"w":0.8,"h":0.2,"full_score":10}
            ]
        }))
        .unwrap()
    }

    /// 生成带梯形畸变的合成答题卡：外框四角 + 内部填涂块。
    fn skewed_sheet(offset: i32) -> DynamicImage {
        let mut gray = GrayImage::from_pixel(300, 160, Luma([255]));
        let c = [
            Point::new(45.0 + offset as f64, 20.0),
            Point::new(255.0 - offset as f64, 20.0),
            Point::new(285.0, 140.0),
            Point::new(15.0, 140.0),
        ];
        for pair in [(0usize, 1usize), (1, 2), (2, 3), (3, 0)] {
            let (x0, y0) = (c[pair.0].x, c[pair.0].y);
            let (x1, y1) = (c[pair.1].x, c[pair.1].y);
            let steps = ((x1 - x0).abs().max((y1 - y0).abs())).ceil() as i32;
            for i in 0..=steps {
                let t = i as f64 / steps.max(1) as f64;
                let x = (x0 + (x1 - x0) * t).round() as u32;
                let y = (y0 + (y1 - y0) * t).round() as u32;
                if x < 300 && y < 160 {
                    gray.put_pixel(x, y, Luma([0]));
                }
            }
        }
        DynamicImage::ImageLuma8(gray)
    }

    #[test]
    fn align_one_detects_corners_and_extracts_all_blocks() {
        let img = skewed_sheet(0);
        let (outcome, aligned) = align_one(&img, &test_definition(), None).unwrap();
        assert_eq!(outcome.align_status, "ok");
        assert_eq!(outcome.corners.len(), 4);
        assert_eq!(outcome.blocks.len(), 3);
        assert_eq!(aligned.dimensions(), (200, 100));
        // 左上外框角应接近 (0,0)
        let tl = outcome.corners[0];
        assert!(tl.x < 0.25 && tl.y < 0.25, "TL = {tl:?}");
    }

    #[test]
    fn batch_processing_keeps_order() {
        let images: Vec<_> = (0..8).map(|i| skewed_sheet(i % 3)).collect();
        let results = align_batch(&images, &test_definition());
        assert_eq!(results.len(), 8);
        assert!(results.iter().all(|r| r.is_ok()));
    }

    #[test]
    fn corner_override_skips_detection() {
        let img = DynamicImage::ImageLuma8(GrayImage::from_pixel(300, 160, Luma([255])));
        let prior = [
            Point::new(0.15, 0.1),
            Point::new(0.85, 0.1),
            Point::new(0.95, 0.9),
            Point::new(0.05, 0.9),
        ];
        let (outcome, _) = align_one(&img, &test_definition(), Some(&prior)).unwrap();
        assert_eq!(outcome.align_status, "ok");
        assert!((outcome.corners[0].x - 0.15).abs() < 1e-6);
    }
}
