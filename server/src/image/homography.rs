//! 透视变换（文档 §4.2.1 步骤 4-5）：3×3 单应矩阵求解 + 逆映射双线性采样。
//! 不依赖 OpenCV，纯 Rust 解 8 元线性方程组（高斯消元 + 主元选取）。

use super::corners::Point;

/// 行主序 3×3 单应矩阵，h[8] 恒为 1。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Homography {
    pub h: [f64; 9],
}

impl Homography {
    /// 把源点映射到目标点。
    pub fn transform(&self, p: Point) -> Point {
        let (x, y) = (p.x, p.y);
        let h = &self.h;
        let w = h[6] * x + h[7] * y + h[8];
        if w.abs() < 1e-12 {
            return Point::new(f64::NAN, f64::NAN);
        }
        Point::new(
            (h[0] * x + h[1] * y + h[2]) / w,
            (h[3] * x + h[4] * y + h[5]) / w,
        )
    }

    /// 求逆矩阵；用于反向 warp（目标像素反查源像素，避免空洞）。
    pub fn inverse(&self) -> Option<Homography> {
        let h = &self.h;
        let det = h[0] * (h[4] * h[8] - h[5] * h[7])
            - h[1] * (h[3] * h[8] - h[5] * h[6])
            + h[2] * (h[3] * h[7] - h[4] * h[6]);
        if det.abs() < 1e-12 {
            return None;
        }
        let inv_det = 1.0 / det;
        let mut out = [0.0f64; 9];
        out[0] = (h[4] * h[8] - h[5] * h[7]) * inv_det;
        out[1] = (h[2] * h[7] - h[1] * h[8]) * inv_det;
        out[2] = (h[1] * h[5] - h[2] * h[4]) * inv_det;
        out[3] = (h[5] * h[6] - h[3] * h[8]) * inv_det;
        out[4] = (h[0] * h[8] - h[2] * h[6]) * inv_det;
        out[5] = (h[2] * h[3] - h[0] * h[5]) * inv_det;
        out[6] = (h[3] * h[7] - h[4] * h[6]) * inv_det;
        out[7] = (h[1] * h[6] - h[0] * h[7]) * inv_det;
        out[8] = (h[0] * h[4] - h[1] * h[3]) * inv_det;
        // 齐次矩阵可整体缩放：除以 out[8] 使 h33 = 1（不能直接赋 1）
        let scale = out[8];
        if scale.abs() < 1e-12 {
            return None;
        }
        for v in &mut out {
            *v /= scale;
        }
        Some(Homography { h: out })
    }
}

/// 高斯消元解 A·x = b，A 为 8×8。返回 None 表示矩阵奇异。
fn solve_linear_system(mut a: [[f64; 8]; 8], mut b: [f64; 8]) -> Option<[f64; 8]> {
    for col in 0..8 {
        let mut pivot = col;
        for row in (col + 1)..8 {
            if a[row][col].abs() > a[pivot][col].abs() {
                pivot = row;
            }
        }
        if a[pivot][col].abs() < 1e-10 {
            return None;
        }
        if pivot != col {
            a.swap(col, pivot);
            b.swap(col, pivot);
        }
        let pv = a[col][col];
        for v in a[col].iter_mut().skip(col) {
            *v /= pv;
        }
        b[col] /= pv;
        for row in 0..8 {
            if row == col {
                continue;
            }
            let factor = a[row][col];
            if factor.abs() < 1e-14 {
                continue;
            }
            let pivot_row = a[col];
            let pivot_tail: Vec<f64> = pivot_row[col..].to_vec();
            for (cell, &pv) in a[row].iter_mut().skip(col).zip(pivot_tail.iter()) {
                *cell -= factor * pv;
            }
            b[row] -= factor * b[col];
        }
    }
    Some(b)
}

/// 由 4 组对应点求单应矩阵 H，使 dst ≈ H(src)。
/// 对应点顺序必须一致（本模块统一 TL,TR,BR,BL）。
pub fn solve_homography(src: &[Point; 4], dst: &[Point; 4]) -> Option<Homography> {
    let mut a = [[0.0f64; 8]; 8];
    let mut b = [0.0f64; 8];
    for i in 0..4 {
        let (x, y) = (src[i].x, src[i].y);
        let (u, v) = (dst[i].x, dst[i].y);
        a[i * 2] = [x, y, 1.0, 0.0, 0.0, 0.0, -x * u, -y * u];
        b[i * 2] = u;
        a[i * 2 + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -x * v, -y * v];
        b[i * 2 + 1] = v;
    }
    let x = solve_linear_system(a, b)?;
    Some(Homography {
        h: [x[0], x[1], x[2], x[3], x[4], x[5], x[6], x[7], 1.0],
    })
}

/// 反向 warp：给定 src→dst 的单应，输出 dst 尺寸图像。
///
/// 性能（§8 <200ms）：8.7M 像素的内循环避免逐像素函数调用与 Point 构造，
/// 直接用逆矩阵系数增量累加坐标，原始字节缓冲索引采样。
pub fn warp_gray(
    src: &image::GrayImage,
    src_to_dst: &Homography,
    dst_w: u32,
    dst_h: u32,
) -> Option<image::GrayImage> {
    let inv = src_to_dst.inverse()?;
    let h = &inv.h;
    let (sw, sh) = (src.width(), src.height());
    let src_raw = src.as_raw();
    let mut out = image::GrayImage::new(dst_w, dst_h);
    let out_raw: &mut [u8] = out.as_mut();

    // f32 内循环：8.7M 像素下比 f64 少一半寄存器宽度，除法更快；精度足够（亚像素 1e-3）
    let hf = [h[0] as f32, h[1] as f32, h[2] as f32, h[3] as f32,
              h[4] as f32, h[5] as f32, h[6] as f32, h[7] as f32];
    let swf = sw as f32;
    let shf = sh as f32;
    let sw_usize = sw as usize;
    for y in 0..dst_h {
        let yf = y as f32;
        let base_num_x = hf[1] * yf + hf[2];
        let base_num_y = hf[4] * yf + hf[5];
        let base_w = hf[7] * yf + 1.0;
        let row_base = (y * dst_w) as usize;
        for x in 0..dst_w {
            let denom = base_w + hf[6] * x as f32;
            let idx = row_base + x as usize;
            if denom.abs() < 1e-9 {
                out_raw[idx] = 255;
                continue;
            }
            let inv_d = 1.0 / denom; // 一次除法，乘两次
            let sx = (base_num_x + hf[0] * x as f32) * inv_d;
            let sy = (base_num_y + hf[3] * x as f32) * inv_d;
            if sx < 0.0 || sy < 0.0 || sx >= swf - 1.0 || sy >= shf - 1.0 {
                out_raw[idx] = 255;
                continue;
            }
            let x0 = sx as u32;
            let y0 = sy as u32;
            let fx = sx - x0 as f32;
            let fy = sy - y0 as f32;
            let i00 = (y0 as usize) * sw_usize + x0 as usize;
            let p00 = src_raw[i00] as f32;
            let p10 = src_raw[i00 + 1] as f32;
            let p01 = src_raw[i00 + sw_usize] as f32;
            let p11 = src_raw[i00 + sw_usize + 1] as f32;
            let top = p00 + (p10 - p00) * fx;
            let bottom = p01 + (p11 - p01) * fx;
            // +0.5 实现四舍五入，结果必在 0..255（双线性插值），无需 clamp
            out_raw[idx] = (top + (bottom - top) * fy + 0.5) as u8;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_homography() {
        let src = [
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(10.0, 10.0),
            Point::new(0.0, 10.0),
        ];
        let h = solve_homography(&src, &src).unwrap();
        let got = h.transform(Point::new(3.0, 4.0));
        assert!((got.x - 3.0).abs() < 1e-9 && (got.y - 4.0).abs() < 1e-9);
    }

    #[test]
    fn solves_trapezoid_and_inverts() {
        let src = [
            Point::new(40.0, 15.0),
            Point::new(160.0, 15.0),
            Point::new(190.0, 85.0),
            Point::new(10.0, 85.0),
        ];
        let dst = [
            Point::new(0.0, 0.0),
            Point::new(200.0, 0.0),
            Point::new(200.0, 100.0),
            Point::new(0.0, 100.0),
        ];
        let h = solve_homography(&src, &dst).unwrap();
        for (s, d) in src.iter().zip(dst.iter()) {
            let got = h.transform(*s);
            assert!((got.x - d.x).abs() < 1e-6 && (got.y - d.y).abs() < 1e-6);
        }
        let inv = h.inverse().unwrap();
        let back = inv.transform(dst[2]);
        assert!((back.x - src[2].x).abs() < 1e-6);
    }

    #[test]
    fn warp_straightens_trapezoid() {
        // 构造灰度图：梯形边框 + 中心深色块；warp 后中心块应落在画布中心附近
        let mut src = image::GrayImage::from_pixel(200, 100, image::Luma([255]));
        let corners = [
            Point::new(40.0, 15.0),
            Point::new(160.0, 15.0),
            Point::new(190.0, 85.0),
            Point::new(10.0, 85.0),
        ];
        for p in &corners {
            src.put_pixel(p.x as u32, p.y as u32, image::Luma([0]));
        }
        for y in 40..60 {
            for x in 90..110 {
                src.put_pixel(x, y, image::Luma([0]));
            }
        }
        let dst = [
            Point::new(0.0, 0.0),
            Point::new(200.0, 0.0),
            Point::new(200.0, 100.0),
            Point::new(0.0, 100.0),
        ];
        let h = solve_homography(&corners, &dst).unwrap();
        let warped = warp_gray(&src, &h, 200, 100).unwrap();
        // 画布中心附近应为深色（原中心块经变换后落点）
        let center = warped.get_pixel(100, 50)[0];
        assert!(center < 128, "center pixel = {center}");
    }
}
