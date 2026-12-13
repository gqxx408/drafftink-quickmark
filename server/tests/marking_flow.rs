//! M3 端到端（不依赖 HTTP/PG）：合成带填涂的选择题区块 → 识别 → 判分逻辑验证。
//! 用户约定：客观题仅选择题。

use image::{GrayImage, Luma};
use quickmark_server::marking::objective::{recognize_choices_with_count, DetectKind};

fn options() -> Vec<String> {
    ["A", "B", "C", "D"].iter().map(|s| s.to_string()).collect()
}

/// 合成 objective 区块：3 题 × 4 选项，按 fills 填涂（题索引, 选项索引）
fn choice_block(fills: &[(usize, usize)]) -> GrayImage {
    let (w, h, q, o) = (400u32, 300u32, 3usize, 4usize);
    let mut img = GrayImage::from_pixel(w, h, Luma([255]));
    let (cw, ch) = (w / o as u32, h / q as u32);
    for &(qi, oi) in fills {
        for y in (qi as u32 * ch + 6)..((qi + 1) as u32 * ch - 6) {
            for x in (oi as u32 * cw + 6)..((oi + 1) as u32 * cw - 6) {
                img.put_pixel(x, y, Luma([0]));
            }
        }
    }
    img
}

#[test]
fn full_marking_flow_scores_and_flags_uncertain() {
    // 学生作答：Q1=B, Q2 空填(存疑), Q3 多填 A+C(存疑)
    let block = choice_block(&[(0, 1), (2, 0), (2, 2)]);
    let answers = recognize_choices_with_count(&block, &options(), 1, 3, None);
    assert_eq!(answers.len(), 3);

    // 标准答案：Q1=B, Q2=A, Q3=D
    let standard = ["B", "A", "D"];
    let full_score = 2.0f64;
    let mut total = 0.0f64;
    let mut uncertain = 0usize;

    for (i, a) in answers.iter().enumerate() {
        if a.uncertain {
            uncertain += 1;
            continue; // 存疑项不自动给分，进复核队列
        }
        let det = a.detected.as_deref().unwrap();
        if det == standard[i] {
            total += full_score;
        }
    }
    // Q1 答对得 2 分，Q2/Q3 存疑
    assert_eq!(total, 2.0);
    assert_eq!(uncertain, 2);
    assert_eq!(answers[0].kind, DetectKind::Single);
    assert_eq!(answers[1].kind, DetectKind::Empty);
    assert_eq!(answers[2].kind, DetectKind::Multi);
}

#[test]
fn all_correct_yields_full_score() {
    let block = choice_block(&[(0, 1), (1, 0), (2, 3)]); // B, A, D
    let answers = recognize_choices_with_count(&block, &options(), 1, 3, None);
    let standard = ["B", "A", "D"];
    let total: f64 = answers
        .iter()
        .zip(standard.iter())
        .filter(|(a, s)| !a.uncertain && a.detected.as_deref() == Some(*s))
        .map(|_| 2.0)
        .sum();
    assert_eq!(total, 6.0);
    assert!(answers.iter().all(|a| !a.uncertain));
}
