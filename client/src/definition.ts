//! 答题卡模板定义（对应 server/src/template.rs）。
//! 前端做同款校验以便即时反馈；服务端仍为权威校验。

export interface PageSize {
  width: number;
  height: number;
}

export interface Anchor {
  type: string;
  points: [number, number][];
}

export type Block =
  | { type: "student_id"; x: number; y: number; w: number; h: number }
  | {
      type: "objective";
      x: number;
      y: number;
      w: number;
      h: number;
      questions: number;
      options: string[];
      start?: number;
    }
  | {
      type: "subjective";
      id: number;
      x: number;
      y: number;
      w: number;
      h: number;
      full_score: number;
    };

export interface TemplateDefinition {
  template_id: string;
  name: string;
  base_image?: string;
  page_size: PageSize;
  anchor: Anchor;
  blocks: Block[];
}

const MIN_CELL_PX = 12;
const EPS = 1e-6;

export function createEmptyDefinition(name = "新模板"): TemplateDefinition {
  return {
    template_id: `tpl_${Date.now()}`,
    name,
    page_size: { width: 2480, height: 3508 },
    anchor: {
      type: "four_corners",
      points: [
        [0, 0],
        [1, 0],
        [1, 1],
        [0, 1],
      ],
    },
    blocks: [],
  };
}

export function rectOf(block: Block): { x: number; y: number; w: number; h: number } {
  return { x: block.x, y: block.y, w: block.w, h: block.h };
}

export function blockLabel(block: Block, index: number): string {
  switch (block.type) {
    case "student_id":
      return "学号区";
    case "objective":
      return `客观题 ${block.start ?? 1}-${(block.start ?? 1) + block.questions - 1}`;
    case "subjective":
      return `主观题 ${block.id}（${block.full_score}分）`;
    default:
      return `区块 #${index + 1}`;
  }
}

export function validateDefinition(def: TemplateDefinition): string[] {
  const errors: string[] = [];
  if (!def.template_id.trim()) errors.push("模板 ID 不能为空");
  if (!def.name.trim()) errors.push("模板名不能为空");
  if (def.page_size.width <= 0 || def.page_size.height <= 0) {
    errors.push("页面尺寸必须为正数");
  }
  if (def.anchor.type === "four_corners" && def.anchor.points.length !== 4) {
    errors.push("四角定位必须恰好 4 个角点");
  }
  if (def.blocks.length === 0) errors.push("模板至少需要一个区块");

  const subjectiveIds = new Set<number>();
  const objectiveRanges: [number, number][] = [];
  let studentIdCount = 0;

  def.blocks.forEach((block, idx) => {
    const label = `区块 #${idx + 1}`;
    const { x, y, w, h } = rectOf(block);
    if (![x, y, w, h].every(Number.isFinite)) {
      errors.push(`${label} 坐标必须是有限数字`);
      return;
    }
    if (w <= EPS || h <= EPS) errors.push(`${label} 宽高必须大于 0`);
    if (x < -EPS || y < -EPS || x + w > 1 + EPS || y + h > 1 + EPS) {
      errors.push(`${label} 越出画布（需 0<=x,y 且 x+w<=1, y+h<=1）`);
    }

    switch (block.type) {
      case "student_id":
        studentIdCount += 1;
        break;
      case "objective": {
        if (block.questions <= 0) errors.push(`${label} 客观题数量必须大于 0`);
        if (block.options.length < 2 || block.options.length > 8) {
          errors.push(`${label} 选项数需在 2~8 之间`);
        }
        const seen = new Set(block.options);
        if (seen.size !== block.options.length) errors.push(`${label} 选项标签重复`);
        const start = block.start ?? 1;
        if (start <= 0) errors.push(`${label} 起始题号必须大于 0`);
        objectiveRanges.push([start, start + block.questions - 1]);
        const needW = block.options.length * MIN_CELL_PX;
        const needH = block.questions * MIN_CELL_PX;
        const haveW = w * def.page_size.width;
        const haveH = h * def.page_size.height;
        if (haveW + EPS < needW || haveH + EPS < needH) {
          errors.push(
            `${label} 区域过小：${block.questions} 题 × ${block.options.length} 选项每格需 ≥${MIN_CELL_PX}px，当前约 ${Math.round(haveW)}×${Math.round(haveH)}px`,
          );
        }
        break;
      }
      case "subjective": {
        if (block.id <= 0) errors.push(`${label} 主观题题号必须大于 0`);
        if (subjectiveIds.has(block.id)) {
          errors.push(`${label} 主观题题号 ${block.id} 重复`);
        }
        subjectiveIds.add(block.id);
        if (!Number.isFinite(block.full_score) || block.full_score <= 0) {
          errors.push(`${label} 满分必须大于 0`);
        }
        break;
      }
    }
  });

  if (studentIdCount > 1) errors.push(`学号区块最多 1 个，当前 ${studentIdCount} 个`);

  objectiveRanges.sort((a, b) => a[0] - b[0]);
  for (let i = 0; i + 1 < objectiveRanges.length; i += 1) {
    const [aStart, aEnd] = objectiveRanges[i];
    const [bStart, bEnd] = objectiveRanges[i + 1];
    if (aEnd >= bStart) {
      errors.push(`客观题题号区间重叠：${aStart}-${aEnd} 与 ${bStart}-${bEnd}`);
    }
  }

  return errors;
}
