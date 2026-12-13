//! 客观题 = 选择题填涂识别（技术文档 §4.3）。
//!
//! 用户约定：**客观题仅包括选择题**（A/B/C/D 等填涂），不含判断题/填空题。
//! 流程：区块二值化 → questions × options 网格 → 每格填涂度 = 深色像素占比 →
//! 单填(唯一超过阈值) → 答案；多填/空填/两框接近 → uncertain 进复核队列。

use crate::image::preprocess::{binarize, otsu_threshold};

/// 绝对填涂下限：低于此占比基本可判定为未填（噪声/印刷底纹）。
pub const MIN_FILL: f64 = 0.08;
/// 单填判据：最高格填涂度至少是次高格的这个倍数，才算「明显单填」。
/// 用相对判据而非固定阈值，可抵抗配准残差导致的填涂度上下漂移（§4.3 阈值自适应）。
pub const DOMINANCE_RATIO: f64 = 1.5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DetectKind {
    /// 单填：detected = 选项标签
    Single,
    /// 空填：无任何格子超过阈值
    Empty,
    /// 多填：≥2 格超过阈值
    Multi,
    /// 两框接近：最高与次高填涂度接近
    Close,
}

impl DetectKind {
    pub fn is_uncertain(self) -> bool {
        !matches!(self, DetectKind::Single)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChoiceAnswer {
    /// 题号（含 start 偏移）
    pub question_no: i32,
    /// 识别出的选项标签；不确定时仍给出最高填涂项供复核参考
    pub detected: Option<String>,
    pub uncertain: bool,
    pub kind: DetectKind,
    /// 每格填涂度（0~1），按 options 顺序，供复核页展示与阈值学习
    pub fill_ratios: Vec<f64>,
}

/// 识别一个 objective（选择题）区块。
///
/// - `block`: 已从 warp 后图像按模板相对坐标切出的区块灰度图
/// - `options`: 选项标签（如 ["A","B","C","D"]）
/// - `start`: 起始题号
/// - `questions`: 题目数（模板 definition 中的 `questions`）
/// - `min_fill`: 绝对填涂下限，传 None 用默认值；相对判据不依赖固定阈值
pub fn recognize_choices_with_count(
    block: &image::GrayImage,
    options: &[String],
    start: i32,
    questions: usize,
    min_fill: Option<f64>,
) -> Vec<ChoiceAnswer> {
    if options.is_empty() || questions == 0 {
        return Vec::new();
    }
    let min_fill = min_fill.unwrap_or(MIN_FILL);
    let gray = image::imageops::blur(block, 0.8);
    let binary = binarize(&gray, otsu_threshold(&gray));

    let (bw, bh) = (binary.width(), binary.height());
    let cell_w = bw / options.len() as u32;
    let cell_h = bh / questions as u32;
    if cell_w == 0 || cell_h == 0 {
        return Vec::new();
    }

    let mut results = Vec::with_capacity(questions);
    for q in 0..questions {
        let mut ratios = Vec::with_capacity(options.len());
        for o in 0..options.len() {
            let x0 = o as u32 * cell_w;
            let y0 = q as u32 * cell_h;
            // 每格内缩 10%，避开网格线/印刷框对填涂度的污染
            let inset_x = (cell_w as f64 * 0.1).round() as u32;
            let inset_y = (cell_h as f64 * 0.1).round() as u32;
            let sx = x0 + inset_x;
            let sy = y0 + inset_y;
            let ex = (x0 + cell_w).saturating_sub(inset_x).min(bw);
            let ey = (y0 + cell_h).saturating_sub(inset_y).min(bh);
            let (mut dark, mut total) = (0u32, 0u32);
            for y in sy..ey {
                for x in sx..ex {
                    total += 1;
                    if binary.get_pixel(x, y)[0] > 127 {
                        dark += 1;
                    }
                }
            }
            let ratio = if total == 0 {
                0.0
            } else {
                dark as f64 / total as f64
            };
            ratios.push(ratio);
        }

        let mut order: Vec<usize> = (0..options.len()).collect();
        order.sort_by(|&a, &b| {
            ratios[b]
                .partial_cmp(&ratios[a])
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let top = order[0];
        let second = order.get(1).copied().unwrap_or(top);
        let top_ratio = ratios[top];
        let second_ratio = ratios[second];
        let (kind, uncertain, detected) = if top_ratio < min_fill {
            (DetectKind::Empty, true, None)
        } else if second_ratio > min_fill {
            // ≥2 格达到填涂下限 → 多填，进复核队列
            (DetectKind::Multi, true, Some(options[top].clone()))
        } else if second_ratio > 0.0 && top_ratio / second_ratio < DOMINANCE_RATIO {
            // 仅一格过下限，但次高不算小 → 两框接近，存疑
            (DetectKind::Close, true, Some(options[top].clone()))
        } else {
            (DetectKind::Single, false, Some(options[top].clone()))
        };
        results.push(ChoiceAnswer {
            question_no: start + q as i32,
            detected,
            uncertain,
            kind,
            fill_ratios: ratios,
        });
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Luma;

    fn block_with_fills(w: u32, h: u32, questions: usize, cols: usize, fills: &[(usize, usize)]) -> image::GrayImage {
        let mut img = image::GrayImage::from_pixel(w, h, Luma([255]));
        let cw = w / cols as u32;
        let ch = h / questions as u32;
        for &(q, o) in fills {
            for y in (q as u32 * ch + 4)..((q + 1) as u32 * ch - 4) {
                for x in (o as u32 * cw + 4)..((o + 1) as u32 * cw - 4) {
                    img.put_pixel(x, y, Luma([0]));
                }
            }
        }
        img
    }

    fn opts() -> Vec<String> {
        ["A", "B", "C", "D"].iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn single_fill_yields_answer() {
        let img = block_with_fills(400, 300, 3, 4, &[(0, 1), (1, 0), (2, 3)]);
        let got = recognize_choices_with_count(&img, &opts(), 1, 3, None);
        assert_eq!(got.len(), 3);
        assert!(!got[0].uncertain);
        assert_eq!(got[0].detected.as_deref(), Some("B"));
        assert_eq!(got[1].detected.as_deref(), Some("A"));
        assert_eq!(got[2].detected.as_deref(), Some("D"));
    }

    #[test]
    fn empty_fill_is_uncertain() {
        let img = block_with_fills(400, 300, 1, 4, &[]);
        let got = recognize_choices_with_count(&img, &opts(), 6, 1, None);
        assert!(got[0].uncertain);
        assert_eq!(got[0].kind, DetectKind::Empty);
        assert_eq!(got[0].detected, None);
        assert_eq!(got[0].question_no, 6);
    }

    #[test]
    fn multi_fill_is_uncertain() {
        let img = block_with_fills(400, 300, 1, 4, &[(0, 0), (0, 2)]);
        let got = recognize_choices_with_count(&img, &opts(), 1, 1, None);
        assert!(got[0].uncertain);
        assert_eq!(got[0].kind, DetectKind::Multi);
    }

    #[test]
    fn question_numbers_respect_start_offset() {
        let img = block_with_fills(400, 300, 2, 4, &[(0, 0), (1, 1)]);
        let got = recognize_choices_with_count(&img, &opts(), 11, 2, None);
        assert_eq!(got[0].question_no, 11);
        assert_eq!(got[1].question_no, 12);
    }
}
