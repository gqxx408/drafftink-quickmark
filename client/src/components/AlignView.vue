<script setup lang="ts">
/**
 * 批量配准视图（技术文档 §4.2 / §4.2.4）。
 * 原生目录选择 → 自动列出扫描图 → 一键配准与切区块；失败可设四角先验。
 */
import { ref } from "vue";
import ThemeToggle from "./ThemeToggle.vue";
import {
  alignScans,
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

async function chooseFolder() {
  error.value = "";
  status.value = "";
  const picked = await pickScanFolder();
  if (!picked) return;
  folder.value = picked;
  try {
    imagePaths.value = await listImagesInFolder(picked);
    status.value = `已从目录读取 ${imagePaths.value.length} 张扫描图`;
  } catch (e) {
    error.value = String(e);
  }
}

function addManualPath() {
  const p = manualPath.value.trim();
  if (!p) return;
  if (!imagePaths.value.includes(p)) imagePaths.value.push(p);
  manualPath.value = "";
}

function removePath(i: number) {
  imagePaths.value.splice(i, 1);
}

async function run() {
  error.value = "";
  status.value = "";
  summary.value = null;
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
    summary.value = await alignScans({
      template_id: templateId.value,
      image_paths: imagePaths.value,
      corner_prior: showPrior.value ? prior.value : null,
    });
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}

function nudge(index: number, axis: "x" | "y", delta: number) {
  const p = prior.value[index];
  p[axis] = Math.min(1, Math.max(0, Number((p[axis] + delta).toFixed(3))));
}
</script>

<template>
  <div class="view-card">
    <div class="view-head">
      <h2>批量配准 · 自动切区块</h2>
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
        使用人工校正四角（同批次先验）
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
        <span class="mono path">{{ p }}</span>
        <button class="btn-ghost" style="flex:none" @click="removePath(i)">移除</button>
      </div>
      <p v-if="!imagePaths.length" class="muted">点击「选择扫描图目录」批量导入，或手动添加单张路径。</p>
    </div>

    <div v-if="showPrior" class="corner-editor">
      <div class="section-title">四角校正（0~1 相对坐标，同批次先验，§4.2.4）</div>
      <div v-for="(p, i) in prior" :key="i" class="corner-row">
        <span class="mono">{{ ["左上", "右上", "右下", "左下"][i] }}</span>
        <button @click="nudge(i, 'x', -0.01)">x−</button>
        <button @click="nudge(i, 'x', 0.01)">x+</button>
        <button @click="nudge(i, 'y', -0.01)">y−</button>
        <button @click="nudge(i, 'y', 0.01)">y+</button>
        <span class="mono">{{ p.x.toFixed(2) }}, {{ p.y.toFixed(2) }}</span>
      </div>
    </div>

    <div class="submit-bar">
      <button class="btn-primary" style="width:auto;padding:11px 28px" :disabled="busy || !imagePaths.length" @click="run">
        {{ busy ? "配准中…" : "开始配准" }}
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
.image-list { display: grid; gap: 4px; max-height: 260px; overflow: auto; border: 1px solid var(--line); border-radius: 8px; padding: 8px; margin-bottom: 14px; }
.image-row { display: flex; align-items: center; gap: 10px; padding: 5px 8px; border-radius: 6px; background: var(--bg-3); font-size: 12px; }
.image-row .idx { color: var(--text-3); width: 24px; }
.image-row .path { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.corner-editor { padding: 12px; border: 1px solid var(--line); border-radius: 10px; background: var(--bg-3); margin-bottom: 14px; }
.corner-row { display: flex; gap: 8px; align-items: center; font-size: 12px; margin-top: 6px; }
.corner-row button { padding: 3px 9px; font-size: 12px; background: var(--bg-2); border: 1px solid var(--line); border-radius: 6px; }
.submit-bar { display: flex; gap: 10px; }
.result { margin-top: 20px; display: grid; gap: 8px; }
.result h3 { font-size: 15px; }
.sheet { padding: 10px 12px; }
.sheet-head { display: flex; justify-content: space-between; gap: 12px; font-size: 12px; }
.status { font-weight: 600; }
.ok { color: var(--accent); }
.warn { color: var(--warn); }
.bad { color: var(--danger); }
.error { color: var(--danger); }
</style>
