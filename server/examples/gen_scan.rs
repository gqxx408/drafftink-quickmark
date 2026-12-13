//! 开发辅助：生成一张符合 M0 种子模板的答题卡扫描图（带梯形歪斜 + 填涂）。
//! 用法：cargo run --release -p quickmark-server --example gen_scan -- <输出路径>
//! 种子模板：20 题客观(4 选项) @ (0.10,0.15,0.80,0.30) + 2 主观题。

use image::{GrayImage, Luma};

fn main() {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "data/scans/demo_sheet.png".into());
    let (w, h) = (2480u32, 3508u32);
    let mut img = GrayImage::from_pixel(w, h, Luma([255]));

    // 外框（轻微梯形）
    let frame = [
        (60.0, 60.0),
        (w as f64 - 60.0, 55.0),
        (w as f64 - 50.0, h as f64 - 60.0),
        (50.0, h as f64 - 55.0),
    ];
    draw_border(&mut img, &frame);

    // 客观题区：x=0.10..0.90, y=0.15..0.45，20 行 × 4 列
    let ox0 = (0.10 * w as f64) as u32;
    let oy0 = (0.15 * h as f64) as u32;
    let ow = (0.80 * w as f64) as u32;
    let oh = (0.30 * h as f64) as u32;
    let col_w = ow / 4;
    let row_h = oh / 20;
    // 作答：题 1..20 依次为 A,B,C,D 循环；题 5 空填、题 9 多填以产生存疑
    for q in 0..20usize {
        if q == 4 {
            continue; // 题 5 空填
        }
        let mut cols = vec![q % 4];
        if q == 8 {
            cols.push((q + 1) % 4); // 题 9 多填
        }
        for &c in &cols {
            fill_cell(&mut img, ox0, oy0, col_w, row_h, q, c);
        }
    }

    // 主观题区画几道横线示意作答
    for (fy, fh) in [(0.50f64, 0.15f64), (0.70, 0.20)] {
        let y0 = (fy * h as f64) as u32;
        let height = (fh * h as f64) as u32;
        for line in 0..6 {
            let y = y0 + (line + 1) * height / 7;
            for x in (ox0 + 20)..(ox0 + ow - 20) {
                img.put_pixel(x, y, Luma([200]));
            }
        }
    }

    img.save(&out).expect("save failed");
    println!("generated {}", out);
}

fn draw_border(img: &mut GrayImage, p: &[(f64, f64); 4]) {
    for pair in [(0usize, 1usize), (1, 2), (2, 3), (3, 0)] {
        let (x0, y0) = p[pair.0];
        let (x1, y1) = p[pair.1];
        let steps = ((x1 - x0).abs().max((y1 - y0).abs())).ceil() as i32;
        for i in 0..=steps {
            let t = i as f64 / steps.max(1) as f64;
            let x = (x0 + (x1 - x0) * t).round() as u32;
            let y = (y0 + (y1 - y0) * t).round() as u32;
            for dy in 0..6 {
                for dx in 0..6 {
                    if x + dx < img.width() && y + dy < img.height() {
                        img.put_pixel(x + dx, y + dy, Luma([0]));
                    }
                }
            }
        }
    }
}

fn fill_cell(img: &mut GrayImage, ox: u32, oy: u32, cw: u32, rh: u32, row: usize, col: usize) {
    let x0 = ox + col as u32 * cw + cw / 4;
    let x1 = ox + (col as u32 + 1) * cw - cw / 4;
    let y0 = oy + row as u32 * rh + rh / 4;
    let y1 = oy + (row as u32 + 1) * rh - rh / 4;
    for y in y0..y1 {
        for x in x0..x1 {
            img.put_pixel(x, y, Luma([10]));
        }
    }
}
