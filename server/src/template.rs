//! 答题卡模板定义与校验（技术文档 §4.1.1 / §4.1.2）。
//! 坐标全部是 0~1 相对值，适配不同扫描分辨率。

use serde::{Deserialize, Serialize};

use crate::error::AppError;

/// 客观题每格最小边长（像素）。用于校验「客观题区域与选项数可容纳」。
/// 12px 在 2480×3508 的 A4 300dpi 扫描图上约为 1mm，低于此值填涂框不可靠。
const MIN_CELL_PX: f64 = 12.0;

/// 浮点比较容差：相对坐标允许 1e-6 的边界误差。
const EPS: f64 = 1e-6;

fn default_one() -> u32 {
    1
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct PageSize {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct Anchor {
    #[serde(rename = "type")]
    pub anchor_type: String,
    pub points: Vec<[f64; 2]>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    StudentId {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
    Objective {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        questions: u32,
        options: Vec<String>,
        /// 起始题号，缺省为 1。用于跨区块查重。
        #[serde(default = "default_one")]
        start: u32,
    },
    Subjective {
        id: u32,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        full_score: f64,
    },
}

impl Block {
    fn rect(&self) -> (f64, f64, f64, f64) {
        match self {
            Block::StudentId { x, y, w, h }
            | Block::Objective { x, y, w, h, .. }
            | Block::Subjective { x, y, w, h, .. } => (*x, *y, *w, *h),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct TemplateDefinition {
    pub template_id: String,
    pub name: String,
    #[serde(default)]
    pub base_image: Option<String>,
    pub page_size: PageSize,
    pub anchor: Anchor,
    pub blocks: Vec<Block>,
}

/// 收集全部校验错误，便于编辑器一次展示（§4.1.2「保存前校验」）。
pub fn validate(def: &TemplateDefinition) -> Vec<String> {
    let mut errors = Vec::new();

    if def.template_id.trim().is_empty() {
        errors.push("模板 ID 不能为空".into());
    }
    if def.name.trim().is_empty() {
        errors.push("模板名不能为空".into());
    }
    if def.page_size.width == 0 || def.page_size.height == 0 {
        errors.push("页面尺寸必须为正数".into());
    }
    if def.anchor.anchor_type == "four_corners" && def.anchor.points.len() != 4 {
        errors.push("四角定位必须恰好 4 个角点".into());
    }
    if def.blocks.is_empty() {
        errors.push("模板至少需要一个区块".into());
    }

    let mut student_id_count = 0usize;
    let mut subjective_ids = std::collections::HashSet::new();
    // 客观题占用的题号区间 (start, end)，闭区间。
    let mut objective_ranges: Vec<(u32, u32)> = Vec::new();

    for (idx, block) in def.blocks.iter().enumerate() {
        let label = format!("区块 #{}", idx + 1);
        let (x, y, w, h) = block.rect();

        if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() {
            errors.push(format!("{label} 坐标必须是有限数字"));
            continue;
        }
        if w <= EPS || h <= EPS {
            errors.push(format!("{label} 宽高必须大于 0"));
        }
        if x < -EPS || y < -EPS || x + w > 1.0 + EPS || y + h > 1.0 + EPS {
            errors.push(format!("{label} 越出画布（需满足 0<=x,y 且 x+w<=1, y+h<=1）"));
        }

        match block {
            Block::StudentId { .. } => student_id_count += 1,
            Block::Objective {
                questions,
                options,
                start,
                ..
            } => {
                if *questions == 0 {
                    errors.push(format!("{label} 客观题数量必须大于 0"));
                }
                if !(2..=8).contains(&options.len()) {
                    errors.push(format!("{label} 选项数需在 2~8 之间"));
                }
                let mut seen = std::collections::HashSet::new();
                for opt in options {
                    if opt.trim().is_empty() {
                        errors.push(format!("{label} 选项标签不能为空"));
                    }
                    if !seen.insert(opt) {
                        errors.push(format!("{label} 选项标签「{opt}」重复"));
                    }
                }
                if *start == 0 {
                    errors.push(format!("{label} 起始题号必须大于 0"));
                }
                objective_ranges.push((*start, start.saturating_add(*questions).saturating_sub(1)));

                // 客观题区域与选项数可容纳：每格至少 MIN_CELL_PX。
                let need_w = options.len() as f64 * MIN_CELL_PX;
                let need_h = *questions as f64 * MIN_CELL_PX;
                let have_w = w * def.page_size.width as f64;
                let have_h = h * def.page_size.height as f64;
                if have_w + EPS < need_w || have_h + EPS < need_h {
                    errors.push(format!(
                        "{label} 区域过小：{questions} 题 × {} 选项每格需 ≥{MIN_CELL_PX:.0}px，当前约 {have_w:.0}×{have_h:.0}px",
                        options.len()
                    ));
                }
            }
            Block::Subjective {
                id,
                full_score,
                ..
            } => {
                if *id == 0 {
                    errors.push(format!("{label} 主观题题号必须大于 0"));
                }
                if !subjective_ids.insert(*id) {
                    errors.push(format!("{label} 主观题题号 {id} 重复"));
                }
                if !full_score.is_finite() || *full_score <= 0.0 {
                    errors.push(format!("{label} 满分必须大于 0"));
                }
            }
        }
    }

    if student_id_count > 1 {
        errors.push(format!("学号区块最多 1 个，当前 {student_id_count} 个"));
    }

    objective_ranges.sort_unstable();
    for pair in objective_ranges.windows(2) {
        if pair[0].1 >= pair[1].0 {
            errors.push(format!(
                "客观题题号区间重叠：{}-{} 与 {}-{}",
                pair[0].0, pair[0].1, pair[1].0, pair[1].1
            ));
        }
    }

    errors
}

/// 把原始 JSON 解析为强类型定义并校验；任何错误映射为稳定错误码 40001。
pub fn parse_and_validate(value: &serde_json::Value) -> Result<TemplateDefinition, AppError> {
    let def: TemplateDefinition = serde_json::from_value(value.clone())
        .map_err(|e| AppError::BadRequest(format!("模板定义格式错误: {e}")))?;
    let errors = validate(&def);
    if errors.is_empty() {
        Ok(def)
    } else {
        Err(AppError::BadRequest(errors.join("；")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn acceptance_definition() -> serde_json::Value {
        // §11 M1 验收：20 题客观 + 2 题主观
        json!({
            "template_id": "m1_acceptance",
            "name": "验收模板",
            "page_size": { "width": 2480, "height": 3508 },
            "anchor": { "type": "four_corners", "points": [[0.0,0.0],[1.0,0.0],[1.0,1.0],[0.0,1.0]] },
            "blocks": [
                { "type": "student_id", "x": 0.10, "y": 0.05, "w": 0.30, "h": 0.08 },
                { "type": "objective", "x": 0.10, "y": 0.15, "w": 0.80, "h": 0.30,
                  "questions": 20, "start": 1, "options": ["A","B","C","D"] },
                { "type": "subjective", "id": 1, "x": 0.10, "y": 0.50, "w": 0.80, "h": 0.15, "full_score": 12.0 },
                { "type": "subjective", "id": 2, "x": 0.10, "y": 0.70, "w": 0.80, "h": 0.20, "full_score": 18.0 }
            ]
        })
    }

    #[test]
    fn acceptance_template_is_valid() {
        let def = parse_and_validate(&acceptance_definition()).unwrap();
        assert_eq!(def.blocks.len(), 4);
    }

    #[test]
    fn seed_template_from_m0_is_valid() {
        // M0 种子定义没有 base_image / start 字段，缺省值必须可用。
        let seed = json!({
            "template_id": "midterm_2026_grade6_math",
            "name": "六年级数学期中答题卡",
            "page_size": { "width": 2480, "height": 3508 },
            "anchor": { "type": "four_corners", "points": [[0,0],[1,0],[1,1],[0,1]] },
            "blocks": [
                { "type": "student_id", "x": 0.10, "y": 0.05, "w": 0.30, "h": 0.08 },
                { "type": "objective", "x": 0.10, "y": 0.15, "w": 0.80, "h": 0.30, "questions": 20, "options": ["A","B","C","D"] },
                { "type": "subjective", "id": 1, "x": 0.10, "y": 0.50, "w": 0.80, "h": 0.15, "full_score": 12 },
                { "type": "subjective", "id": 2, "x": 0.10, "y": 0.70, "w": 0.80, "h": 0.20, "full_score": 18 }
            ]
        });
        assert!(parse_and_validate(&seed).is_ok());
    }

    #[test]
    fn rejects_out_of_bounds_block() {
        let mut value = acceptance_definition();
        value["blocks"][1]["x"] = json!(0.5);
        value["blocks"][1]["w"] = json!(0.8);
        let err = parse_and_validate(&value).unwrap_err();
        assert!(err.to_string().contains("越出画布"));
    }

    #[test]
    fn rejects_duplicate_subjective_id() {
        let mut value = acceptance_definition();
        value["blocks"][3]["id"] = json!(1);
        let err = parse_and_validate(&value).unwrap_err();
        assert!(err.to_string().contains("主观题题号 1 重复"));
    }

    #[test]
    fn rejects_too_small_objective_area() {
        let mut value = acceptance_definition();
        value["blocks"][1]["w"] = json!(0.01);
        value["blocks"][1]["h"] = json!(0.01);
        let err = parse_and_validate(&value).unwrap_err();
        assert!(err.to_string().contains("区域过小"));
    }

    #[test]
    fn rejects_overlapping_question_ranges() {
        let mut value = acceptance_definition();
        value["blocks"][1]["questions"] = json!(30); // 1..30
        value["blocks"].as_array_mut().unwrap().push(json!({
            "type": "objective", "x": 0.1, "y": 0.45, "w": 0.8, "h": 0.04,
            "questions": 5, "start": 25, "options": ["A","B"]
        }));
        let err = parse_and_validate(&value).unwrap_err();
        assert!(err.to_string().contains("题号区间重叠"));
    }

    #[test]
    fn rejects_duplicate_options() {
        let mut value = acceptance_definition();
        value["blocks"][1]["options"] = json!(["A", "B", "A", "D"]);
        let err = parse_and_validate(&value).unwrap_err();
        assert!(err.to_string().contains("重复"));
    }
}
