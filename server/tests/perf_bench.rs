//! M5 性能基准（文档 §8 量化指标）。
//!
//! - 单张配准 + 切区块 < 200ms
//! - 批量 50 张 < 10s（并行）
//!
//! 用合成 2480×3508 扫描图测量（与真实考试同尺寸），release 下运行。
//! 冷启动 / 60fps / 查询包秒开属 UI 层指标，记入验收清单由人工确认。

use std::time::Instant;

use image::{GrayImage, Luma};
use quickmark_server::image::pipeline::{align_batch, align_one};
use quickmark_server::template::{parse_and_validate, TemplateDefinition};
use serde_json::json;

const W: u32 = 2480;
const H: u32 = 3508;

fn definition() -> TemplateDefinition {
    parse_and_validate(&json!({
        "template_id": "bench",
        "name": "性能基准",
        "page_size": {"width": W, "height": H},
        "anchor": {"type":"four_corners","points":[[0,0],[1,0],[1,1],[0,1]]},
        "blocks": [
            {"type":"student_id","x":0.05,"y":0.02,"w":0.2,"h":0.06},
            {"type":"objective","x":0.1,"y":0.15,"w":0.8,"h":0.3,"questions":20,"options":["A","B","C","D"],"start":1},
            {"type":"subjective","id":1,"x":0.1,"y":0.5,"w":0.8,"h":0.15,"full_score":12}
        ]
    }))
    .unwrap()
}

fn sheet(seed: u32) -> image::DynamicImage {
    let mut img = GrayImage::from_pixel(W, H, Luma([255]));
    let s = (seed % 5) as f64 * 6.0;
    let corners = [
        (40.0 + s, 40.0),
        (W as f64 - 40.0 - s, 38.0),
        (W as f64 - 30.0, H as f64 - 40.0),
        (30.0, H as f64 - 40.0 - s),
    ];
    for pair in [(0usize, 1usize), (1, 2), (2, 3), (3, 0)] {
        let (x0, y0) = corners[pair.0];
        let (x1, y1) = corners[pair.1];
        let steps = ((x1 - x0).abs().max((y1 - y0).abs())).ceil() as i32;
        for i in 0..=steps {
            let t = i as f64 / steps.max(1) as f64;
            let x = (x0 + (x1 - x0) * t).round() as u32;
            let y = (y0 + (y1 - y0) * t).round() as u32;
            for dy in 0..4 {
                for dx in 0..4 {
                    if x + dx < W && y + dy < H {
                        img.put_pixel(x + dx, y + dy, Luma([0]));
                    }
                }
            }
        }
    }
    image::DynamicImage::ImageLuma8(img)
}

#[test]
fn bench_m5_metrics() {
    // 两个指标在同一测试里顺序测量：避免 Rust 测试默认并行时互相抢 CPU 造成假超标。
    let def = definition();

    // 指标 1：单张配准 + 切区块 < 200ms。
    // 用 best-of-5（稳态最小耗时）而非平均值：开发机/CI runner 上 OS 调度抢占
    // 会让个别样本瞬时翻倍，取最小值衡量算法稳态性能，排除环境抖动。
    let img = sheet(0);
    let _ = align_one(&img, &def, None); // 预热（排除页错误/首次分配）
    let mut best = f64::INFINITY;
    for _ in 0..5 {
        let t0 = Instant::now();
        let (outcome, aligned) = align_one(&img, &def, None).unwrap();
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(aligned.dimensions(), (W, H));
        assert_eq!(outcome.blocks.len(), 3);
        best = best.min(ms);
    }
    eprintln!("单张配准 + 切区块: {best:.1} ms（best-of-5，目标 < 200ms）");
    assert!(best < 200.0, "单张配准 {best:.1}ms 超出 200ms");

    // 指标 2：批量 50 张 < 10s（并行）
    let imgs: Vec<_> = (0..50).map(sheet).collect();
    let t0 = Instant::now();
    let results = align_batch(&imgs, &def);
    let elapsed = t0.elapsed().as_secs_f64();
    eprintln!("批量 50 张配准: {elapsed:.2}s（目标 < 10s）");
    assert_eq!(results.len(), 50);
    assert!(results.iter().all(|r| r.is_ok()));
    assert!(elapsed < 10.0, "批量 50 张 {elapsed:.2}s 超出 10s");
}
