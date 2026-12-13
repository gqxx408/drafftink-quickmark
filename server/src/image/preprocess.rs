//! 预处理（文档 §4.2.1 步骤 2）：灰度 → 高斯去噪 → 二值化。
//! 纯 Rust 实现：Otsu 全局阈值足以应对「有外框/定位黑块」的标准答题卡；
//! 自适应阈值留给后续进阶（文档 §12 污渍/折痕风险项）。

use image::imageops::{blur, FilterType};
use image::{DynamicImage, GrayImage, Luma};

/// 二值图：true = 深色（填涂/边框）。
pub type Binary = image::ImageBuffer<Luma<u8>, Vec<u8>>;

/// 灰度 + 高斯去噪。sigma 取 1.0：去除扫描噪点但不糊掉边框角点。
pub fn to_denoised_gray(img: &DynamicImage) -> GrayImage {
    let gray = img.to_luma8();
    blur(&gray, 1.0)
}

/// Otsu 全局阈值。返回 0..=255 的阈值，像素 <= 阈值视为深色。
pub fn otsu_threshold(gray: &GrayImage) -> u8 {
    let mut hist = [0u32; 256];
    for p in gray.pixels() {
        hist[p[0] as usize] += 1;
    }
    let total: u32 = hist.iter().sum();
    if total == 0 {
        return 128;
    }
    let mut sum_all = 0u64;
    for (t, &n) in hist.iter().enumerate() {
        sum_all += t as u64 * n as u64;
    }
    let mut w_bg = 0u32;
    let mut sum_bg = 0u64;
    let mut best_var = 0.0f64;
    let mut best_t = 128u8;
    for (t, &n) in hist.iter().enumerate() {
        w_bg += n;
        if w_bg == 0 {
            continue;
        }
        let w_fg = total - w_bg;
        if w_fg == 0 {
            break;
        }
        sum_bg += t as u64 * n as u64;
        let m_bg = sum_bg as f64 / w_bg as f64;
        let m_fg = (sum_all - sum_bg) as f64 / w_fg as f64;
        let between = w_bg as f64 * w_fg as f64 * (m_bg - m_fg) * (m_bg - m_fg);
        if between > best_var {
            best_var = between;
            best_t = t as u8;
        }
    }
    best_t
}

pub fn binarize(gray: &GrayImage, threshold: u8) -> Binary {
    GrayImage::from_fn(gray.width(), gray.height(), |x, y| {
        if gray.get_pixel(x, y)[0] <= threshold {
            Luma([255])
        } else {
            Luma([0])
        }
    })
}

/// 生成用于角点检测的缩略灰度图，降低 O(n²) 轮廓扫描成本。
pub fn downscale_for_detection(gray: &GrayImage, max_side: u32) -> GrayImage {
    let (w, h) = (gray.width(), gray.height());
    let longest = w.max(h);
    if longest <= max_side {
        return gray.clone();
    }
    let scale = max_side as f32 / longest as f32;
    let nw = (w as f32 * scale).round().max(1.0) as u32;
    let nh = (h as f32 * scale).round().max(1.0) as u32;
    image::imageops::resize(gray, nw, nh, FilterType::Triangle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn otsu_separates_bimodal_image() {
        let mut gray = GrayImage::new(20, 20);
        for y in 0..20 {
            for x in 0..20 {
                let v = if x < 10 { 30 } else { 220 };
                gray.put_pixel(x, y, Luma([v]));
            }
        }
        let t = otsu_threshold(&gray);
        assert!((30..220).contains(&t), "threshold = {t}");
        let bin = binarize(&gray, t);
        assert_eq!(bin.get_pixel(0, 0)[0], 255);
        assert_eq!(bin.get_pixel(19, 19)[0], 0);
    }

    #[test]
    fn downscale_keeps_aspect_bounds() {
        let gray = GrayImage::new(1000, 500);
        let small = downscale_for_detection(&gray, 500);
        assert_eq!(small.width(), 500);
        assert_eq!(small.height(), 250);
    }
}
