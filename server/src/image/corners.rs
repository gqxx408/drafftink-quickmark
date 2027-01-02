//! 四角定位（文档 §4.2.1 步骤 3 / §4.2.2 方法 A）。
//! 针对「标准矩形答题卡，有外框/定位黑块」：
//! 去孤立噪点 → 优先取边缘带深色像素（避开中央文字/表格） → 凸包求四边形 → 几何合理性校验。
//! 失败时返回明确错误，交由上层走四角人工校正兜底（§4.2.4）。

use serde::{Deserialize, Serialize};

use super::preprocess::Binary;

/// 浮点像素坐标（凸包顶点为亚像素插值结果）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    fn dist2(self, other: Self) -> f64 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        dx * dx + dy * dy
    }
}

/// 定位失败原因（用于 align_status=failed 与四角人工校正兜底）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectError {
    TooFewDarkPixels,
    DegenerateHull,
    ImplausibleFrame,
}

impl std::error::Error for DetectError {}

impl std::fmt::Display for DetectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DetectError::TooFewDarkPixels => write!(f, "深色像素过少，无法定位外框"),
            DetectError::DegenerateHull => write!(f, "外框凸包退化，无法确定四角"),
            DetectError::ImplausibleFrame => write!(f, "外框几何不合理，请拖动四角校正"),
        }
    }
}

/// Andrew monotone chain 凸包，返回逆时针顶点序列。
fn convex_hull(points: &[Point]) -> Vec<Point> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut pts = points.to_vec();
    pts.sort_by(|a, b| {
        a.x.partial_cmp(&b.x)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal))
    });
    pts.dedup_by(|a, b| (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9);
    if pts.len() < 3 {
        return pts;
    }

    fn cross(o: Point, a: Point, b: Point) -> f64 {
        (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x)
    }

    let mut lower = Vec::new();
    for &p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper = Vec::new();
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// 点到直线的有符号距离（直线由 a→b 定义）。
fn signed_distance(p: Point, a: Point, b: Point) -> f64 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-9 {
        return 0.0;
    }
    (dx * (p.y - a.y) - dy * (p.x - a.x)) / len
}

/// 去掉边上的近共线点：扫描图边缘经 Bresenham 取整会产生 1px 台阶，
/// 这些点进入凸包后会被误当作角点。迭代删除到线段距离 < eps 的中间点。
fn simplify_collinear(hull: &[Point], eps: f64) -> Vec<Point> {
    let mut pts = hull.to_vec();
    if pts.len() <= 4 {
        return pts;
    }
    loop {
        if pts.len() <= 4 {
            break;
        }
        let mut remove = None;
        for i in 0..pts.len() {
            let prev = pts[(i + pts.len() - 1) % pts.len()];
            let curr = pts[i];
            let next = pts[(i + 1) % pts.len()];
            let d = signed_distance(curr, prev, next).abs();
            if d < eps {
                remove = Some(i);
                break;
            }
        }
        match remove {
            Some(i) => {
                pts.remove(i);
            }
            None => break,
        }
    }
    pts
}

/// 从凸包求四边形。
///
/// 思路：候选对角线 (i,j) 把凸包分成两侧，取两侧各自的最大高度 pos/neg；
/// 真正的对角线会让两侧都「厚」，故用 min(pos, -neg) 作为打分，取最大者。
/// 注意不能用「最长点对」——共线的边点会让最长点对落在同一条边上（梯形下底）。
fn quadrilateral_from_hull(hull: &[Point]) -> Result<[Point; 4], DetectError> {
    if hull.len() < 4 {
        return Err(DetectError::DegenerateHull);
    }
    let mut best_pair: Option<(usize, usize, usize, usize, f64)> = None;
    for i in 0..hull.len() {
        for j in (i + 1)..hull.len() {
            if hull[i].dist2(hull[j]) < 100.0 {
                continue;
            }
            let mut b = None;
            let mut d = None;
            let mut pos = 0.0f64;
            let mut neg = 0.0f64; // 存正值：-min(signed)
            for (idx, &p) in hull.iter().enumerate() {
                if idx == i || idx == j {
                    continue;
                }
                let s = signed_distance(p, hull[i], hull[j]);
                if s > pos {
                    pos = s;
                    b = Some(idx);
                }
                if -s > neg {
                    neg = -s;
                    d = Some(idx);
                }
            }
            let (Some(b), Some(d)) = (b, d) else { continue };
            let score = pos.min(neg);
            if best_pair.is_none_or(|(_, _, _, _, old)| score > old) {
                best_pair = Some((i, j, b, d, score));
            }
        }
    }
    let (a, c, b, d, score) = best_pair.ok_or(DetectError::DegenerateHull)?;
    if score < 8.0 {
        return Err(DetectError::DegenerateHull);
    }
    Ok([hull[a], hull[b], hull[c], hull[d]])
}

/// 把四点统一成 [左上, 右上, 右下, 左下]：按质心极角排序后，
/// 旋转到 x+y 最小者开头（近似左上）。
fn order_corners(mut quad: [Point; 4]) -> [Point; 4] {
    let cx = quad.iter().map(|p| p.x).sum::<f64>() / 4.0;
    let cy = quad.iter().map(|p| p.y).sum::<f64>() / 4.0;
    quad.sort_by(|a, b| {
        let aa = (a.y - cy).atan2(a.x - cx);
        let bb = (b.y - cy).atan2(b.x - cx);
        aa.partial_cmp(&bb).unwrap_or(std::cmp::Ordering::Equal)
    });
    let start = quad
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            (a.x + a.y)
                .partial_cmp(&(b.x + b.y))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(i, _)| i)
        .unwrap_or(0);
    quad.rotate_left(start);
    quad
}

/// 判定深色像素是否属于「有邻域延续的线条」：孤立噪点（3×3 内无其他深色像素）
/// 直接丢弃，避免扫描颗粒/阴影斑点把凸包拉偏；1px 细边框沿线仍有邻居，会被保留。
fn is_structured_dark(binary: &Binary, x: u32, y: u32) -> bool {
    let (w, h) = (binary.width(), binary.height());
    let x0 = x.saturating_sub(1);
    let y0 = y.saturating_sub(1);
    let x1 = (x + 1).min(w - 1);
    let y1 = (y + 1).min(h - 1);
    for ny in y0..=y1 {
        for nx in x0..=x1 {
            if (nx != x || ny != y) && binary.get_pixel(nx, ny)[0] > 127 {
                return true;
            }
        }
    }
    false
}

/// 四边形合理性校验：面积占比、四角分布、边长。
/// 真实扫描的阴影/桌面边缘常导致「凸包很大但根本不是答题卡」的误判，
/// 这里宁可判失败走人工拖动校正，也不给出错误配准（§4.2.4）。
fn validate_quad(quad: &[Point; 4], w: u32, h: u32) -> Result<(), DetectError> {
    let area = (0..4)
        .map(|i| {
            let p = quad[i];
            let q = quad[(i + 1) % 4];
            p.x * q.y - q.x * p.y
        })
        .sum::<f64>()
        .abs()
        / 2.0;
    let ratio = area / (w as f64 * h as f64);
    if !(0.20..=0.99).contains(&ratio) {
        return Err(DetectError::ImplausibleFrame);
    }
    // 外框必须基本包裹整页：若只覆盖中央一小块（如纯文字区），应判失败走人工校正
    let xs: Vec<f64> = quad.iter().map(|p| p.x).collect();
    let ys: Vec<f64> = quad.iter().map(|p| p.y).collect();
    let span_x = (xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
        - xs.iter().cloned().fold(f64::INFINITY, f64::min)) / w as f64;
    let span_y = (ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
        - ys.iter().cloned().fold(f64::INFINITY, f64::min)) / h as f64;
    if span_x < 0.55 || span_y < 0.55 {
        return Err(DetectError::ImplausibleFrame);
    }
    let min_side = w.min(h) as f64 * 0.15;
    for i in 0..4 {
        if quad[i].dist2(quad[(i + 1) % 4]).sqrt() < min_side {
            return Err(DetectError::ImplausibleFrame);
        }
    }
    // 四角应分别落在质心的四个象限（允许轻微旋转）
    let cx = quad.iter().map(|p| p.x).sum::<f64>() / 4.0;
    let cy = quad.iter().map(|p| p.y).sum::<f64>() / 4.0;
    let mut quadrants = std::collections::HashSet::new();
    for p in quad {
        quadrants.insert((p.x >= cx, p.y >= cy));
    }
    if quadrants.len() != 4 {
        return Err(DetectError::ImplausibleFrame);
    }
    Ok(())
}

/// 检测答题卡外框四角。深色像素过少或几何不合理时返回错误（交由上层走人工校正）。
pub fn detect_four_corners(binary: &Binary, sample_step: u32) -> Result<[Point; 4], DetectError> {
    let (w, h) = (binary.width(), binary.height());
    let step = sample_step.max(1);
    // 边缘带：答题卡外框通常靠近图像边缘；限定此带可排除中央文字与表格线
    let margin = (w.min(h) as f64 * 0.28).round() as u32;
    let mut band = Vec::new();
    let mut all = Vec::new();
    for y in (0..h).step_by(step as usize) {
        for x in (0..w).step_by(step as usize) {
            if binary.get_pixel(x, y)[0] > 127 && is_structured_dark(binary, x, y) {
                let p = Point::new(x as f64, y as f64);
                all.push(p);
                if x < margin || x + margin > w || y < margin || y + margin > h {
                    band.push(p);
                }
            }
        }
    }
    // 带内候选足够则只用带内（抗中央干扰）；否则退回全图（兼容外框缩进较深的版式）
    let pts = if band.len() >= 12 { &band } else { &all };
    if pts.len() < 12 {
        return Err(DetectError::TooFewDarkPixels);
    }
    let hull = convex_hull(pts);
    let simplified = simplify_collinear(&hull, 2.0);
    let quad = quadrilateral_from_hull(&simplified)?;
    let quad = order_corners(quad);
    validate_quad(&quad, w, h)?;
    Ok(quad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hull_of_rectangle_is_ordered() {
        let pts = vec![
            Point::new(10.0, 10.0),
            Point::new(90.0, 10.0),
            Point::new(90.0, 50.0),
            Point::new(10.0, 50.0),
            Point::new(50.0, 30.0), // 内部点，不应进入凸包
        ];
        let hull = convex_hull(&pts);
        assert_eq!(hull.len(), 4);
    }

    #[test]
    fn detects_trapezoid_corners_in_tl_tr_br_bl_order() {
        // 合成透视梯形（上窄下宽）
        let mut bin = Binary::new(200, 100);
        let corners: [(f64, f64); 4] = [
            (40.0, 15.0),
            (160.0, 15.0),
            (190.0, 85.0),
            (10.0, 85.0),
        ];
        // 画四条边（Bresenham 简化版：线性插值）
        for pair in [(0usize, 1usize), (1, 2), (2, 3), (3, 0)] {
            let (x0, y0) = corners[pair.0];
            let (x1, y1) = corners[pair.1];
            let steps = ((x1 - x0).abs().max((y1 - y0).abs())).ceil() as i32;
            for i in 0..=steps {
                let t = i as f64 / steps.max(1) as f64;
                let x = (x0 + (x1 - x0) * t).round() as u32;
                let y = (y0 + (y1 - y0) * t).round() as u32;
                bin.put_pixel(x, y, image::Luma([255]));
            }
        }
        let got = detect_four_corners(&bin, 1).unwrap();
        let expected = [
            Point::new(40.0, 15.0),
            Point::new(160.0, 15.0),
            Point::new(190.0, 85.0),
            Point::new(10.0, 85.0),
        ];
        for (g, e) in got.iter().zip(expected.iter()) {
            assert!(
                g.dist2(*e) < 25.0,
                "corner mismatch: got {g:?}, expected {e:?}"
            );
        }
    }

    #[test]
    fn reports_too_few_dark_pixels() {
        let bin = Binary::new(50, 50);
        assert_eq!(detect_four_corners(&bin, 1), Err(DetectError::TooFewDarkPixels));
    }
}
