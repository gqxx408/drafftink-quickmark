<script setup lang="ts">
/**
 * 答题卡模板编辑器（技术文档 §4.1.2）
 * - 基准图自适应画布
 * - 鼠标拖拽创建矩形区块
 * - 属性面板设置类型 / 题号 / 满分 / 选项数
 * - 相对坐标实时显示，方向键 ±0.001 微调
 * - 保存前校验（与 server/src/template.rs 同规则）
 */
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { convertFileSrc } from "@tauri-apps/api/core";
import {
  blockLabel,
  createEmptyDefinition,
  rectOf,
  validateDefinition,
  type Block,
  type TemplateDefinition,
} from "../definition";
import { createTemplate, deriveTemplate, updateTemplate, pickTemplateImage } from "../api";

const props = defineProps<{
  /** 编辑已有模板时传入；新建时不传 */
  source?: {
    id?: number;
    name: string;
    definition: Record<string, unknown>;
    base_image_path: string;
  };
  /** 派生模式：保存走 derive 接口 */
  derive?: boolean;
}>();

const emit = defineEmits<{
  saved: [];
  cancel: [];
}>();

const def = reactive<TemplateDefinition>(normalizeDef());
const baseImagePath = ref(props.source?.base_image_path ?? "");
const selected = ref<number | null>(null);
const saving = ref(false);
const saveError = ref("");
const validationErrors = ref<string[]>([]);

const canvas = ref<HTMLDivElement | null>(null);
const dragStart = ref<{ x: number; y: number } | null>(null);
const draft = ref<{ x: number; y: number; w: number; h: number } | null>(null);

function normalizeDef(): TemplateDefinition {
  if (props.source) {
    return structuredClone(props.source.definition) as unknown as TemplateDefinition;
  }
  return createEmptyDefinition();
}

const aspect = computed(() => def.page_size.width / def.page_size.height);
const currentBlock = computed(() =>
  selected.value === null ? null : def.blocks[selected.value],
);

/** 把本地绝对路径转成 asset:// 预览 URL（assetProtocol 已在 tauri.conf 开启） */
const imageSrc = computed(() => {
  const p = baseImagePath.value.trim();
  if (!p) return "";
  if (typeof window !== "undefined" && "__TAURI_INTERNALS__" in window) {
    return convertFileSrc(p);
  }
  return p; // 浏览器预览兜底
});

async function chooseBaseImage() {
  const picked = await pickTemplateImage();
  if (!picked) return;
  baseImagePath.value = picked;
  def.base_image = picked;
}

/** 图片加载后按真实像素同步页面尺寸，相对坐标才与基准图一致 */
function onImageLoad(e: Event) {
  const img = e.target as HTMLImageElement;
  if (img.naturalWidth > 0 && img.naturalHeight > 0) {
    def.page_size.width = img.naturalWidth;
    def.page_size.height = img.naturalHeight;
  }
}

watch(
  () => def,
  () => {
    validationErrors.value = validateDefinition(def);
  },
  { deep: true },
);

function clamp(v: number): number {
  return Math.min(1, Math.max(0, v));
}

function relPos(e: PointerEvent): { x: number; y: number } {
  const el = canvas.value;
  if (!el) return { x: 0, y: 0 };
  const r = el.getBoundingClientRect();
  return {
    x: clamp((e.clientX - r.left) / r.width),
    y: clamp((e.clientY - r.top) / r.height),
  };
}

function onPointerDown(e: PointerEvent) {
  if (e.button !== 0) return;
  // 点击已存在区块时选中它，由区块自身的 handler 处理
  if ((e.target as HTMLElement).dataset.block !== undefined) return;
  const p = relPos(e);
  dragStart.value = p;
  draft.value = { ...p, w: 0, h: 0 };
  canvas.value?.setPointerCapture(e.pointerId);
}

function onPointerMove(e: PointerEvent) {
  if (!dragStart.value) return;
  const p = relPos(e);
  const s = dragStart.value;
  draft.value = {
    x: Math.min(s.x, p.x),
    y: Math.min(s.y, p.y),
    w: Math.abs(p.x - s.x),
    h: Math.abs(p.y - s.y),
  };
}

function onPointerUp(e: PointerEvent) {
  if (!dragStart.value || !draft.value) return;
  canvas.value?.releasePointerCapture(e.pointerId);
  const r = draft.value;
  dragStart.value = null;
  draft.value = null;
  if (r.w < 0.005 || r.h < 0.005) return; // 误点忽略

  // 默认新建主观题，题号取当前最大值 + 1
  const usedIds = def.blocks
    .filter((b): b is Extract<Block, { type: "subjective" }> => b.type === "subjective")
    .map((b) => b.id);
  const nextId = usedIds.length ? Math.max(...usedIds) + 1 : 1;
  def.blocks.push({
    type: "subjective",
    id: nextId,
    full_score: 10,
    ...r,
  });
  selected.value = def.blocks.length - 1;
}

function selectBlock(index: number) {
  selected.value = index;
}

function deleteSelected() {
  if (selected.value === null) return;
  def.blocks.splice(selected.value, 1);
  selected.value = null;
}

function changeType(type: Block["type"]) {
  if (selected.value === null) return;
  const old = def.blocks[selected.value];
  const rect = rectOf(old);
  let next: Block;
  switch (type) {
    case "student_id":
      next = { type: "student_id", ...rect };
      break;
    case "objective":
      next = {
        type: "objective",
        ...rect,
        questions: 20,
        options: ["A", "B", "C", "D"],
        start: 1,
      };
      break;
    case "subjective":
      next = { type: "subjective", ...rect, id: 1, full_score: 10 };
      break;
  }
  def.blocks[selected.value] = next;
}

function onKeydown(e: KeyboardEvent) {
  if (selected.value === null) return;
  const target = e.target as HTMLElement;
  if (target.tagName === "INPUT" || target.tagName === "SELECT") return;
  const step = e.shiftKey ? 0.01 : 0.001;
  const block = def.blocks[selected.value];
  const r = rectOf(block);
  switch (e.key) {
    case "ArrowLeft":
      r.x = clamp(r.x - step);
      break;
    case "ArrowRight":
      r.x = clamp(r.x + step);
      break;
    case "ArrowUp":
      r.y = clamp(r.y - step);
      break;
    case "ArrowDown":
      r.y = clamp(r.y + step);
      break;
    case "Delete":
    case "Backspace":
      deleteSelected();
      e.preventDefault();
      return;
    default:
      return;
  }
  Object.assign(block, r);
  e.preventDefault();
}

onMounted(() => window.addEventListener("keydown", onKeydown));
onBeforeUnmount(() => window.removeEventListener("keydown", onKeydown));

validationErrors.value = validateDefinition(def);

async function save() {
  if (validationErrors.value.length > 0) {
    saveError.value = "请先修正校验错误";
    return;
  }
  saving.value = true;
  saveError.value = "";
  try {
    def.base_image = baseImagePath.value.trim() || undefined;
    const payload = {
      name: def.name,
      definition: JSON.parse(JSON.stringify(def)) as Record<string, unknown>,
      base_image_path: baseImagePath.value,
    };
    if (props.derive && props.source?.id !== undefined) {
      await deriveTemplate(props.source.id, { name: def.name, definition: payload.definition });
    } else if (props.source?.id !== undefined) {
      await updateTemplate(props.source.id, payload);
    } else {
      await createTemplate(payload);
    }
    emit("saved");
  } catch (e) {
    saveError.value = String(e);
  } finally {
    saving.value = false;
  }
}

function pct(v: number): string {
  return (v * 100).toFixed(1) + "%";
}
</script>

<template>
  <div class="editor">
    <header>
      <h2>{{ props.derive ? "复制派生模板" : props.source ? "编辑模板" : "新建模板" }}</h2>
      <button class="ghost" @click="emit('cancel')">返回</button>
    </header>

    <div class="grid">
      <!-- 左：画布 -->
      <section>
        <div class="meta">
          <label>模板名 <input v-model="def.name" /></label>
          <div class="base-picker">
            <label>基准图 <input v-model="baseImagePath" placeholder="选择空白答题卡基准图" /></label>
            <button class="btn-ghost" style="flex:none" @click="chooseBaseImage">选择图片</button>
          </div>
          <label>页面宽 <input v-model.number="def.page_size.width" type="number" min="1" /></label>
          <label>页面高 <input v-model.number="def.page_size.height" type="number" min="1" /></label>
        </div>

        <div
          ref="canvas"
          class="canvas"
          :style="{ aspectRatio: aspect }"
          @pointerdown="onPointerDown"
          @pointermove="onPointerMove"
          @pointerup="onPointerUp"
        >
          <img v-if="imageSrc" class="base-image" :src="imageSrc" alt="答题卡基准图" @load="onImageLoad" />
          <div
            v-for="(b, i) in def.blocks"
            :key="i"
            class="block"
            :class="[b.type, { selected: selected === i }]"
            :data-block="i"
            :style="{
              left: pct(rectOf(b).x), top: pct(rectOf(b).y),
              width: pct(rectOf(b).w), height: pct(rectOf(b).h),
            }"
            @pointerdown.stop="selectBlock(i)"
          >
            <span class="tag">{{ blockLabel(b, i) }}</span>
          </div>
          <div
            v-if="draft"
            class="block draft"
            :style="{
              left: pct(draft.x), top: pct(draft.y),
              width: pct(draft.w), height: pct(draft.h),
            }"
          />
        </div>
        <p class="muted hint">在画布上拖拽画出区块；点选区块后用方向键微调（Shift 加速），Delete 删除。</p>
      </section>

      <!-- 右：属性面板 -->
      <aside>
        <h3>区块列表 <span class="muted mono">{{ def.blocks.length }}</span></h3>
        <ul class="blocks">
          <li
            v-for="(b, i) in def.blocks"
            :key="i"
            :class="{ active: selected === i }"
            @click="selectBlock(i)"
          >
            {{ blockLabel(b, i) }}
            <span class="muted mono">{{ pct(rectOf(b).x) }},{{ pct(rectOf(b).y) }}</span>
          </li>
          <li v-if="!def.blocks.length" class="muted">尚未绘制区块</li>
        </ul>

        <template v-if="currentBlock">
          <h3>属性</h3>
          <div class="props">
            <label>
              类型
              <select :value="currentBlock.type" @change="changeType(($event.target as HTMLSelectElement).value as Block['type'])">
                <option value="student_id">学号区</option>
                <option value="objective">客观题</option>
                <option value="subjective">主观题</option>
              </select>
            </label>
            <div class="coords mono">
              x {{ pct(rectOf(currentBlock).x) }} · y {{ pct(rectOf(currentBlock).y) }}<br />
              w {{ pct(rectOf(currentBlock).w) }} · h {{ pct(rectOf(currentBlock).h) }}
            </div>
            <div class="nums">
              <label>x <input v-model.number="currentBlock.x" type="number" step="0.001" min="0" max="1" /></label>
              <label>y <input v-model.number="currentBlock.y" type="number" step="0.001" min="0" max="1" /></label>
              <label>w <input v-model.number="currentBlock.w" type="number" step="0.001" min="0" max="1" /></label>
              <label>h <input v-model.number="currentBlock.h" type="number" step="0.001" min="0" max="1" /></label>
            </div>

            <template v-if="currentBlock.type === 'objective'">
              <label>起始题号 <input v-model.number="currentBlock.start" type="number" min="1" /></label>
              <label>题目数 <input v-model.number="currentBlock.questions" type="number" min="1" /></label>
              <label>选项（逗号分隔） <input :value="currentBlock.options.join(',')" @input="currentBlock.options = ($event.target as HTMLInputElement).value.split(',').map(s=>s.trim()).filter(Boolean)" /></label>
            </template>
            <template v-else-if="currentBlock.type === 'subjective'">
              <label>题号 <input v-model.number="currentBlock.id" type="number" min="1" /></label>
              <label>满分 <input v-model.number="currentBlock.full_score" type="number" min="0" step="0.5" /></label>
            </template>
            <button class="ghost danger" @click="deleteSelected">删掉该区块</button>
          </div>
        </template>

        <div v-if="validationErrors.length" class="errors">
          <strong>校验未通过：</strong>
          <ul><li v-for="(err, i) in validationErrors" :key="i">{{ err }}</li></ul>
        </div>
        <p v-if="saveError" class="error">{{ saveError }}</p>

        <button class="primary" :disabled="saving || validationErrors.length > 0" @click="save">
          {{ saving ? "保存中…" : "保存模板" }}
        </button>
      </aside>
    </div>
  </div>
</template>

<style scoped>
.editor header { display: flex; align-items: center; justify-content: space-between; }
h2 { font-size: 20px; margin: 0; }
h3 { font-size: 15px; margin: 20px 0 8px; }
.grid { display: grid; grid-template-columns: minmax(0, 1fr) 300px; gap: 24px; margin-top: 20px; }
.meta { display: grid; grid-template-columns: 1.5fr 2.2fr 0.8fr 0.8fr; gap: 8px; margin-bottom: 12px; align-items: end; }
.base-picker { display: flex; gap: 6px; align-items: end; }
.base-picker label { flex: 1; min-width: 0; }
label { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--muted); }
input, select {
  background: var(--input); color: var(--fg); border: 1px solid var(--line);
  border-radius: 5px; padding: 6px 8px; font: inherit; min-width: 0;
}
.canvas {
  position: relative; width: 100%; max-height: 62vh; margin: 0 auto;
  background: var(--fg); border: 1px solid var(--line); border-radius: 6px;
  overflow: hidden; touch-action: none; cursor: crosshair;
}
.base-image {
  position: absolute; inset: 0; width: 100%; height: 100%;
  object-fit: fill; pointer-events: none; user-select: none;
}
.block {
  position: absolute; box-sizing: border-box; border: 2px solid var(--blue);
  background: rgba(42, 109, 244, 0.14); cursor: pointer;
}
.block.student_id { border-color: var(--amber); background: rgba(210, 153, 34, 0.14); }
.block.objective { border-color: var(--blue); }
.block.subjective { border-color: var(--purple); background: rgba(163, 113, 247, 0.14); }
.block.selected { outline: 2px solid #fff; outline-offset: 1px; }
.block.draft { border-style: dashed; pointer-events: none; }
.tag {
  position: absolute; top: 0; left: 0; font-size: 11px; line-height: 1.2;
  background: var(--input); color: var(--fg); padding: 2px 5px; white-space: nowrap;
}
.blocks { list-style: none; margin: 0; padding: 0; display: grid; gap: 4px; }
.blocks li {
  padding: 6px 8px; border: 1px solid var(--line); border-radius: 5px;
  display: flex; justify-content: space-between; gap: 8px; cursor: pointer; font-size: 13px;
}
.blocks li.active { border-color: var(--blue); background: rgba(42, 109, 244, 0.12); }
.coords { font-size: 12px; line-height: 1.7; margin: 8px 0; }
.nums { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; margin: 8px 0; }
.props { display: grid; gap: 8px; }
.errors { margin-top: 16px; padding: 10px; border: 1px solid var(--red-bg); border-radius: 6px; color: var(--red-soft); font-size: 12px; }
.errors ul { margin: 6px 0 0; padding-left: 18px; }
.error { color: var(--red); }
.hint { font-size: 12px; }
.primary { margin-top: 16px; width: 100%; }
.ghost { background: transparent; border: 1px solid var(--line); }
.ghost.danger { color: var(--red); border-color: var(--red-bg); }
@media (max-width: 1000px) { .grid { grid-template-columns: 1fr; } }
</style>
