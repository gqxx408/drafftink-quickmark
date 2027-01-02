<script setup lang="ts">
/**
 * 批量配准视图（技术文档 §4.2 / §4.2.4 四角人工校正兜底）。
 * 原生目录选择 → 自动列图 → 图上拖动四角校正 → 以校正参数配准整批。
 */
import { computed, ref } from "vue";
import { convertFileSrc } from "@tauri-apps/api/core";
import ThemeToggle from "./ThemeToggle.vue";
import {
  alignScans,
  alignScansAsync,
  getTask,
  pickScanFolder,
  listImagesInFolder,
  type AlignSummary,
  type Corner,
  type Template,
} from "../api";

const props = defineProps<{ templates: Template[] }>();
const emit = defineEmits<{ back: [] }>();

const templateId = ref<number | null>(props.templates[0]?.id ?? null);
const folder = ref("");
const imagePaths = ref<string[]>([]);
const manualPath = ref("");
const busy = ref(false);
const error = ref("");
const status = ref("");
const summary = ref<AlignSummary | null>(null);
const showPrior = ref(false);

// 四角校正（0~1 相对坐标），按 TL,TR,BR,BL
const prior = ref<Corner[]>([
  { x: 0.05, y: 0.05 },
  { x: 0.95, y: 0.05 },
  { x: 0.95, y: 0.95 },
  { x: 0.05, y: 0.95 },
]);
const previewPath = ref("");
const dragging = ref<number | null>(null);
const previewBox = ref<HTMLDivElement | null>(null);

const previewSrc = computed(() => {
  const p = previewPath.value;
  if (!p) return "";
  if (typeof window !== "undefined" && "__TAURI_INTERNALS__" in window) {
    return convertFileSrc(p);
  }
  return p;
});
const polygonPoints = computed(() =>
  prior.value.map((p) => `${(p.x * 100).toFixed(2)},${(p.y * 100).toFixed(2)}`).join(" "),
);

async function chooseFolder() {
  error.value = "";
  status.value = "";
  const picked = await pickScanFolder();
  if (!picked) return;
  folder.value = picked;
  try {
    imagePaths.value = await listImagesInFolder(picked);
    previewPath.value = imagePaths.value[0] ?? "";
    status.value = `已从目录读取 ${imagePaths.value.length} 张扫描图`;
    if (previewPath.value) await detectCorners();
  } catch (e) {
    error.value = String(e);
  }
}

function addManualPath() {
  const p = manualPath.value.trim();
  if (!p) return;
  if (!imagePaths.value.includes(p)) imagePaths.value.push(p);
  if (!previewPath.value) previewPath.value = p;
  manualPath.value = "";
}

function removePath(i: number) {
  imagePaths.value.splice(i, 1);
  if (previewPath.value === imagePaths.value[i]) {
    previewPath.value = imagePaths.value[0] ?? "";
  }
}

async function selectPreview(p: string) {
  previewPath.value = p;
  await detectCorners();
}

/** 自动检测所选预览图的四角，结果回填到可拖动手柄 */
async function detectCorners() {
  if (!previewPath.value || templateId.value === null) return;
  busy.value = true;
  error.value = "";
  try {
    const r = await alignScans({
      template_id: templateId.value,
      image_paths: [previewPath.value],
    });
    const s = r.sheets[0];
    if (s && s.corners.length === 4) {
      prior.value = s.corners.map((c) => ({ x: c.x, y: c.y }));
      showPrior.value = true;
      status.value = s.align_status === "ok"
        ? "已自动检测四角，可在下方拖动微调后配准整批"
        : "自动检测失败，请拖动四角对齐答题卡外框";
    }
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}

function relPos(e: PointerEvent): Corner {
  const el = previewBox.value;
  if (!el) return { x: 0, y: 0 };
  const r = el.getBoundingClientRect();
  return {
    x: Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)),
    y: Math.min(1, Math.max(0, (e.clientY - r.top) / r.height)),
  };
}

function startDrag(i: number, e: PointerEvent) {
  dragging.value = i;
  showPrior.value = true;
  previewBox.value?.setPointerCapture(e.pointerId);
  e.preventDefault();
}

function onDrag(e: PointerEvent) {
  if (dragging.value === null) return;
  prior.value[dragging.value] = relPos(e);
}

function endDrag(e: PointerEvent) {
  if (dragging.value === null) return;
  dragging.value = null;
  try { previewBox.value?.releasePointerCapture(e.pointerId); } catch { /* ignore */ }
}

function nudge(index: number, axis: "x" | "y", delta: number) {
  const p = prior.value[index];
  p[axis] = Math.min(1, Math.max(0, Number((p[axis] + delta).toFixed(3))));
  showPrior.value = true;
}

const taskId = ref("");
const taskDone = ref(0);
const taskTotal = ref(0);

async function pollTask(id: string) {
  for (let i = 0; i < 600; i++) {
    const t = await getTask(id);
    taskDone.value = t.done;
    taskTotal.value = t.total;
    if (t.status === "done") {
      summary.value = t.result ?? summary.value;
      status.value = t.message ?? "配准完成";
      return;
    }
    if (t.status === "failed") {
      throw new Error(t.message ?? "配准任务失败");
    }
    await new Promise((r) => setTimeout(r, 300));
  }
  throw new Error("任务超时，请查看服务端日志");
}

async function run() {
  error.value = "";
  status.value = "";
  summary.value = null;
  taskId.value = "";
  if (templateId.value === null) {
    error.value = "请先选择模板";
    return;
  }
  if (!imagePaths.value.length) {
    error.value = "请先选择扫描图目录或添加至少一张扫描图";
    return;
  }
  busy.value = true;
  try {
    const payload = {
      template_id: templateId.value,
      image_paths: imagePaths.value,
      corner_prior: showPrior.value ? prior.value : null,
    };
    // 批量走异步任务接口，进度条实时更新，不阻塞 UI（§6.2）
    const t = await alignScansAsync(payload);
    taskId.value = t.task_id;
    taskTotal.value = t.total;
    taskDone.value = 0;
    await pollTask(t.task_id);
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <div class="view-card">
    <div class="view-head">
      <h2>批量配准 · 四角校正</h2>
      <span>预处理 → 四角定位 → 透视拉正 → 按模板相对坐标切块</span>
    </div>

    <div class="form-row">
      <label>
        模板版本
        <select v-model.number="templateId">
          <option v-for="t in props.templates" :key="t.id" :value="t.id">
            {{ t.name }} · v{{ t.version }}
          </option>
        </select>
      </label>
      <button class="btn-primary" style="width:auto;padding:9px 18px" :disabled="busy" @click="chooseFolder">
        选择扫描图目录
      </button>
      <label class="check">
        <input v-model="showPrior" type="checkbox" />
        使用四角校正参数（同批次先验）
      </label>
    </div>

    <div v-if="folder" class="folder-line muted mono">{{ folder }}</div>
    <p v-if="status" class="status">{{ status }}</p>
    <p v-if="error" class="error">{{ error }}</p>

    <!-- 扫描图清单 -->
    <div class="list-head">
      <div class="section-title">扫描图清单 <span class="hint-inline mono">{{ imagePaths.length }} 张</span></div>
      <div class="manual-add">
        <input v-model="manualPath" placeholder="或手动添加单张图片路径" @keydown.enter="addManualPath" />
        <button class="btn-ghost" style="flex:none" @click="addManualPath">添加</button>
      </div>
    </div>
    <div class="image-list">
      <div v-for="(p, i) in imagePaths" :key="p" class="image-row">
        <span class="mono idx">{{ String(i + 1).padStart(2, "0") }}</span>
        <span class="mono path" @click="selectPreview(p)" title="点击预览并检测四角">{{ p }}</span>
        <button class="btn-ghost" style="flex:none" @click="selectPreview(p)">校正</button>
        <button class="btn-ghost" style="flex:none" @click="removePath(i)">移除</button>
      </div>
      <p v-if="!imagePaths.length" class="muted">点击「选择扫描图目录」批量导入，或手动添加单张路径。</p>
    </div>

    <!-- 图上拖动四角校正（§4.2.4） -->
    <div v-if="previewSrc" class="corner-panel">
      <div class="corner-head">
        <div class="section-title">四角校正 <span class="hint-inline">拖动 4 个圆点对齐答题卡外框，参数作为整批先验</span></div>
        <button class="btn-ghost" style="flex:none" :disabled="busy" @click="detectCorners">重新自动检测</button>
      </div>
      <div class="preview-wrap">
        <div
          ref="previewBox"
          class="preview-box"
          @pointermove="onDrag"
          @pointerup="endDrag"
        >
          <img :src="previewSrc" alt="扫描图预览" draggable="false" />
          <svg class="corner-svg" viewBox="0 0 100 100" preserveAspectRatio="none">
            <polygon :points="polygonPoints" />
          </svg>
          <div
            v-for="(p, i) in prior"
            :key="i"
            class="handle"
            :class="{ dragging: dragging === i }"
            :style="{ left: (p.x * 100) + '%', top: (p.y * 100) + '%' }"
            @pointerdown.stop="startDrag(i, $event)"
          >
            <span>{{ ["TL", "TR", "BR", "BL"][i] }}</span>
          </div>
        </div>
        <div class="corner-values">
          <div v-for="(p, i) in prior" :key="i" class="corner-row">
            <span class="mono">{{ ["左上", "右上", "右下", "左下"][i] }}</span>
            <button @click="nudge(i, 'x', -0.005)">x−</button>
            <button @click="nudge(i, 'x', 0.005)">x+</button>
            <button @click="nudge(i, 'y', -0.005)">y−</button>
            <button @click="nudge(i, 'y', 0.005)">y+</button>
            <span class="mono">{{ p.x.toFixed(3) }}, {{ p.y.toFixed(3) }}</span>
          </div>
        </div>
      </div>
    </div>

    <div v-if="taskId" class="task-progress">
      <div class="section-title">任务进度 <span class="hint-inline mono">{{ taskDone }} / {{ taskTotal }}</span></div>
      <div class="bar-track"><div class="bar" :style="{ width: (taskTotal ? taskDone / taskTotal * 100 : 0) + '%' }"></div></div>
    </div>

    <div class="submit-bar">
      <button class="btn-primary" style="width:auto;padding:11px 28px" :disabled="busy || !imagePaths.length" @click="run">
        {{ busy ? "配准中…" : "开始配准整批" }}
      </button>
      <button class="btn-ghost" style="flex:none" @click="emit('back')">返回</button>
    </div>

    <section v-if="summary" class="result">
      <h3>
        完成：共 {{ summary.total }} 张 ·
        <span class="ok">成功 {{ summary.ok }}</span> ·
        <span class="warn">待校正 {{ summary.fallback }}</span> ·
        <span class="bad">失败 {{ summary.failed }}</span>
      </h3>
      <div v-for="(s, i) in summary.sheets" :key="i" class="sheet card">
        <div class="sheet-head">
          <span class="mono">{{ s.image_path }}</span>
          <span class="status" :class="s.align_status === 'ok' ? 'ok' : s.align_status === 'fallback' ? 'warn' : 'bad'">
            {{ s.align_status }}
          </span>
        </div>
        <p v-if="s.error" class="muted">{{ s.error }}</p>
        <p class="muted">切出 {{ s.blocks.length }} 个区块 · sheet_id {{ s.sheet_id ?? "—" }}</p>
      </div>
    </section>
  </div>
</template>

<style scoped>
.form-row { display: flex; gap: 14px; align-items: flex-end; flex-wrap: wrap; margin: 16px 0; }
label { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--text-3); }
.check { flex-direction: row; align-items: center; gap: 6px; }
select, input { background: var(--bg-3); color: var(--text); border: 1px solid var(--line); border-radius: 8px; padding: 7px 10px; font: inherit; }
.folder-line { font-size: 12px; margin: 4px 0 12px; }
.list-head { display: flex; justify-content: space-between; align-items: center; gap: 12px; flex-wrap: wrap; }
.manual-add { display: flex; gap: 6px; }
.manual-add input { min-width: 260px; font-size: 12px; }
.image-list { display: grid; gap: 4px; max-height: 210px; overflow: auto; border: 1px solid var(--line); border-radius: 8px; padding: 8px; margin-bottom: 14px; }
.image-row { display: flex; align-items: center; gap: 8px; padding: 5px 8px; border-radius: 6px; background: var(--bg-3); font-size: 12px; }
.image-row .idx { color: var(--text-3); width: 24px; }
.image-row .path { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; cursor: pointer; }
.image-row .path:hover { color: var(--accent); }
.corner-panel { padding: 14px; border: 1px solid var(--line); border-radius: 10px; background: var(--bg-3); margin-bottom: 14px; }
.corner-head { display: flex; justify-content: space-between; align-items: center; gap: 10px; flex-wrap: wrap; margin-bottom: 10px; }
.preview-wrap { display: grid; grid-template-columns: minmax(0, 1fr) 290px; gap: 16px; align-items: start; }
.preview-box { position: relative; width: 100%; max-height: 48vh; aspect-ratio: 2480 / 3508; margin: 0 auto; background: var(--bg); border: 1px solid var(--line); border-radius: 4px; overflow: hidden; touch-action: none; user-select: none; }
.preview-box img { width: 100%; height: 100%; object-fit: fill; pointer-events: none; }
.corner-svg { position: absolute; inset: 0; width: 100%; height: 100%; pointer-events: none; }
.corner-svg polygon { fill: rgba(56, 217, 169, .08); stroke: var(--accent); stroke-width: 0.4; stroke-dasharray: 1.2 0.8; vector-effect: non-scaling-stroke; }
.handle { position: absolute; width: 22px; height: 22px; margin-left: -11px; margin-top: -11px; border-radius: 50%; background: var(--accent); border: 2px solid #06231c; display: grid; place-items: center; cursor: grab; box-shadow: 0 2px 8px rgba(0,0,0,.4); }
.handle.dragging { cursor: grabbing; transform: scale(1.2); }
.handle span { font: 700 8px var(--mono); color: #06231c; }
.corner-values { display: grid; gap: 5px; }
.corner-row { display: flex; gap: 5px; align-items: center; font-size: 11.5px; flex-wrap: wrap; }
.corner-row button { padding: 2px 7px; font-size: 11px; background: var(--bg-2); border: 1px solid var(--line); border-radius: 5px; }
.corner-row .mono:first-child { width: 42px; }
.submit-bar { display: flex; gap: 10px; }
.task-progress { margin-bottom: 14px; }
.bar-track { height: 10px; background: var(--bg-3); border: 1px solid var(--line); border-radius: 6px; overflow: hidden; }
.bar { height: 100%; background: var(--accent); transition: width .2s; }
.result { margin-top: 20px; display: grid; gap: 8px; }
.result h3 { font-size: 15px; }
.sheet { padding: 10px 12px; }
.sheet-head { display: flex; justify-content: space-between; gap: 12px; font-size: 12px; }
.status { font-weight: 600; }
.ok { color: var(--accent); }
.warn { color: var(--warn); }
.bad { color: var(--danger); }
.error { color: var(--danger); }
@media (max-width: 900px) { .preview-wrap { grid-template-columns: 1fr; } }
</style>
