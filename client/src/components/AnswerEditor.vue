<script setup lang="ts">
/**
 * 标准答案编辑器（替换硬编码 seedAnswers）。
 * 按模板定义生成题目清单：客观题（选择题）逐题选答案、主观题设满分；
 * 支持 CSV 批量粘贴/导入（格式：题号,答案,满分）与回填已有答案。
 */
import { computed, onMounted, ref } from "vue";
import {
  fetchTemplate,
  getExamAnswers,
  putAnswers,
  pickRosterFile,
  readTextFile,
  type Exam,
} from "../api";

const props = defineProps<{ exam: Exam }>();
const emit = defineEmits<{ saved: [] }>();

interface Row {
  question_no: number;
  q_type: "objective" | "subjective";
  answer: string;
  full_score: number;
  options: string[];
}

const rows = ref<Row[]>([]);
const csvText = ref("");
const busy = ref(false);
const error = ref("");
const status = ref("");
const showBatch = ref(false);

const objectiveCount = computed(() => rows.value.filter((r) => r.q_type === "objective").length);
const subjectiveCount = computed(() => rows.value.filter((r) => r.q_type === "subjective").length);
const totalScore = computed(() => rows.value.reduce((a, r) => a + (Number(r.full_score) || 0), 0));

function buildFromTemplate(def: Record<string, unknown>): Row[] {
  const blocks = (def.blocks ?? []) as Array<Record<string, unknown>>;
  const out: Row[] = [];
  for (const b of blocks) {
    if (b.type === "objective") {
      const start = Number(b.start ?? 1);
      const count = Number(b.questions ?? 0);
      const opts = Array.isArray(b.options) ? (b.options as string[]) : ["A", "B", "C", "D"];
      for (let i = 0; i < count; i++) {
        out.push({
          question_no: start + i,
          q_type: "objective",
          answer: "",
          full_score: 2,
          options: opts,
        });
      }
    } else if (b.type === "subjective") {
      out.push({
        question_no: Number(b.id),
        q_type: "subjective",
        answer: "",
        full_score: Number(b.full_score ?? 10),
        options: [],
      });
    }
  }
  return out.sort((a, b) => a.question_no - b.question_no);
}

/** 解析 CSV：题号,答案,满分（忽略表头与空行） */
function applyCsv(text: string) {
  const lines = text.split(/[\r\n]/).map((s) => s.trim()).filter(Boolean);
  let applied = 0;
  for (const line of lines) {
    const parts = line.split(/[,，\t]/).map((s) => s.trim());
    const qno = Number(parts[0]);
    if (!Number.isInteger(qno) || qno <= 0) continue; // 跳过表头
    const row = rows.value.find((r) => r.question_no === qno);
    if (!row) continue;
    if (parts[1] !== undefined && parts[1] !== "") row.answer = parts[1].toUpperCase();
    if (parts[2] !== undefined && parts[2] !== "") {
      const v = Number(parts[2]);
      if (Number.isFinite(v) && v >= 0) row.full_score = v;
    }
    applied += 1;
  }
  status.value = `已应用 ${applied} 行 CSV`;
}

async function importCsvFile() {
  const p = await pickRosterFile();
  if (!p) return;
  const text = await readTextFile(p);
  applyCsv(text);
}

async function load() {
  busy.value = true;
  error.value = "";
  try {
    const t = await fetchTemplate(props.exam.template_id);
    rows.value = buildFromTemplate(t.definition as Record<string, unknown>);
    const existing = await getExamAnswers(props.exam.id);
    for (const a of existing) {
      const row = rows.value.find((r) => r.question_no === a.question_no);
      if (row) {
        row.answer = a.answer ?? "";
        row.full_score = a.full_score;
      }
    }
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}

async function save() {
  error.value = "";
  status.value = "";
  const missing = rows.value.filter((r) => r.q_type === "objective" && !r.answer);
  if (missing.length) {
    error.value = `还有 ${missing.length} 道选择题未填标准答案（第 ${missing.map((m) => m.question_no).slice(0, 6).join("、")} 题等）`;
    return;
  }
  busy.value = true;
  try {
    await putAnswers(
      props.exam.id,
      rows.value.map((r) => ({
        question_no: r.question_no,
        q_type: r.q_type,
        answer: r.answer || undefined,
        full_score: r.full_score,
      })),
    );
    status.value = `已保存 ${rows.value.length} 题标准答案，总分 ${totalScore.value}`;
    emit("saved");
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}

onMounted(load);
</script>

<template>
  <div class="view-card">
    <div class="view-head">
      <h2>标准答案 · {{ exam.name }}</h2>
      <span>客观题仅选择题；逐题录入或 CSV 批量导入</span>
    </div>

    <div class="summary-row">
      <span>选择题 <b>{{ objectiveCount }}</b> 题</span>
      <span>主观题 <b>{{ subjectiveCount }}</b> 题</span>
      <span>满分合计 <b>{{ totalScore }}</b></span>
      <div class="actions" style="margin-left:auto">
        <button class="btn-ghost" @click="showBatch = !showBatch">{{ showBatch ? "收起批量导入" : "CSV 批量导入" }}</button>
        <button class="btn-primary" style="width:auto;padding:9px 20px" :disabled="busy || !rows.length" @click="save">
          {{ busy ? "保存中…" : "保存标准答案" }}
        </button>
      </div>
    </div>

    <div v-if="showBatch" class="batch-box">
      <div class="section-title">CSV 批量填充 <span class="hint-inline">每行：题号,答案,满分（可只填部分列）</span></div>
      <textarea v-model="csvText" rows="5" placeholder="1,A,2&#10;2,B,2&#10;21,,12" />
      <div class="row" style="margin-top:8px">
        <button class="btn-ghost" @click="applyCsv(csvText)">应用到清单</button>
        <button class="btn-ghost" @click="importCsvFile">选择 CSV 文件</button>
      </div>
    </div>

    <p v-if="error" class="error">{{ error }}</p>
    <p v-if="status" class="status">{{ status }}</p>

    <div class="table-wrap">
      <table>
        <thead>
          <tr><th style="width:80px">题号</th><th style="width:90px">题型</th><th>标准答案</th><th style="width:120px">满分</th></tr>
        </thead>
        <tbody>
          <tr v-for="r in rows" :key="r.question_no">
            <td class="mono">{{ r.question_no }}</td>
            <td class="muted">{{ r.q_type === "objective" ? "选择题" : "主观题" }}</td>
            <td>
              <select v-if="r.q_type === 'objective'" v-model="r.answer" :class="{ empty: !r.answer }">
                <option value="">— 请选择 —</option>
                <option v-for="o in r.options" :key="o" :value="o">{{ o }}</option>
              </select>
              <span v-else class="muted">按评分细则人工给分</span>
            </td>
            <td><input v-model.number="r.full_score" type="number" min="0" step="0.5" /></td>
          </tr>
        </tbody>
      </table>
    </div>
    <p v-if="!rows.length && !busy" class="muted">模板中没有题目区块。</p>
  </div>
</template>

<style scoped>
.summary-row { display: flex; gap: 18px; align-items: center; flex-wrap: wrap; padding: 12px 16px; border: 1px solid var(--line); border-radius: 10px; background: var(--bg-3); font-size: 13px; color: var(--text-2); margin-bottom: 14px; }
.summary-row b { color: var(--accent); font: 700 15px var(--mono); }
.batch-box { padding: 14px 16px; border: 1px solid var(--line); border-radius: 10px; background: var(--bg-3); margin-bottom: 14px; }
.batch-box textarea { width: 100%; font-family: var(--mono); font-size: 12px; }
.table-wrap { max-height: 460px; overflow: auto; border: 1px solid var(--line); border-radius: 10px; }
table { width: 100%; border-collapse: collapse; font-size: 13px; }
th, td { text-align: left; padding: 7px 12px; border-bottom: 1px solid var(--line-soft); }
th { color: var(--text-3); font-weight: 500; position: sticky; top: 0; background: var(--bg-2); }
select, input { width: auto; min-width: 100px; padding: 5px 9px; }
select.empty { border-color: var(--warn); }
</style>
