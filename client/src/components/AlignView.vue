<script setup lang="ts">
/**
 * 批量配准视图（技术文档 §4.2 / §4.2.4 四角人工校正兜底）
 */
import { ref } from "vue";
import ThemeToggle from "./ThemeToggle.vue";
import { alignScans, type AlignSummary, type Corner, type Template } from "../api";

const props = defineProps<{ templates: Template[] }>();
const emit = defineEmits<{ back: [] }>();

const templateId = ref<number | null>(props.templates[0]?.id ?? null);
const pathsText = ref("");
const busy = ref(false);
const error = ref("");
const summary = ref<AlignSummary | null>(null);
const showPrior = ref(false);

// 四角校正（0~1 相对坐标），按 TL,TR,BR,BL
const prior = ref<Corner[]>([
  { x: 0.05, y: 0.05 },
  { x: 0.95, y: 0.05 },
  { x: 0.95, y: 0.95 },
  { x: 0.05, y: 0.95 },
]);

function parsePaths(): string[] {
  return pathsText.value
    .split(/[\r\n,]/)
    .map((s) => s.trim())
    .filter(Boolean);
}

async function run() {
  error.value = "";
  summary.value = null;
  if (templateId.value === null) {
    error.value = "请先选择模板";
    return;
  }
  const imagePaths = parsePaths();
  if (!imagePaths.length) {
    error.value = "请填写至少一张扫描图路径";
    return;
  }
  busy.value = true;
  try {
    summary.value = await alignScans({
      template_id: templateId.value,
      image_paths: imagePaths,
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
  <div class="align">
    <header>
      <h2>批量配准 · 自动切区块</h2>
      <div style="display:flex;gap:8px">
        <ThemeToggle />
        <button class="ghost" @click="emit('back')">返回</button>
      </div>
    </header>
    <p class="muted">
      扫描图经预处理 → 四角定位 → 透视拉正 → 按模板相对坐标自动切块；配准失败可拖动四角一次校正，
      参数作为同批次先验（§4.2.4）。
    </p>

    <div class="form">
      <label>
        模板版本
        <select v-model.number="templateId">
          <option v-for="t in props.templates" :key="t.id" :value="t.id">
            {{ t.name }} · v{{ t.version }}
          </option>
        </select>
      </label>
      <label class="grow">
        扫描图路径（每行一个，或逗号分隔）
        <textarea v-model="pathsText" rows="4" placeholder="data/scans/sheet_001.png" />
      </label>
      <label class="check">
        <input v-model="showPrior" type="checkbox" />
        使用人工校正四角（同批次先验）
      </label>
    </div>

    <div v-if="showPrior" class="corner-editor">
      <div v-for="(p, i) in prior" :key="i" class="corner-row">
        <span class="mono">{{ ["左上", "右上", "右下", "左下"][i] }}</span>
        <button @click="nudge(i, 'x', -0.01)">x−</button>
        <button @click="nudge(i, 'x', 0.01)">x+</button>
        <button @click="nudge(i, 'y', -0.01)">y−</button>
        <button @click="nudge(i, 'y', 0.01)">y+</button>
        <span class="mono">{{ p.x.toFixed(2) }}, {{ p.y.toFixed(2) }}</span>
      </div>
    </div>

    <button class="primary" :disabled="busy" @click="run">
      {{ busy ? "配准中…" : "开始配准" }}
    </button>
    <p v-if="error" class="error">{{ error }}</p>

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
          <span
            class="status"
            :class="s.align_status === 'ok' ? 'ok' : s.align_status === 'fallback' ? 'warn' : 'bad'"
          >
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
header { display: flex; justify-content: space-between; align-items: center; }
h2 { font-size: 20px; margin: 0; }
h3 { font-size: 15px; }
.form { display: flex; gap: 12px; align-items: flex-end; flex-wrap: wrap; margin: 16px 0; }
label { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--muted); }
.grow { flex: 1; min-width: 240px; }
.check { flex-direction: row; align-items: center; gap: 6px; }
select, textarea {
  background: var(--input); color: var(--fg); border: 1px solid var(--line);
  border-radius: 5px; padding: 6px 8px; font: inherit;
}
.corner-editor { display: grid; gap: 6px; margin-bottom: 12px; }
.corner-row { display: flex; gap: 8px; align-items: center; font-size: 12px; }
.corner-row button { padding: 3px 8px; font-size: 12px; }
.result { margin-top: 20px; display: grid; gap: 8px; }
.sheet { padding: 10px 12px; }
.sheet-head { display: flex; justify-content: space-between; gap: 12px; font-size: 12px; }
.status { font-weight: 600; }
.ok { color: var(--green); }
.warn { color: var(--amber); }
.bad { color: var(--red); }
.error { color: var(--red); }
.ghost { background: transparent; border: 1px solid var(--line); }
.primary { min-width: 140px; }
</style>
