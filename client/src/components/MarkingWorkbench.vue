<script setup lang="ts">
/**
 * 主观题阅卷工作台（技术文档 §4.4）
 * 双栏：左=作答切片大图，右=评分面板+批注
 * 键盘流：数字键给分 / Enter 提交并下一份 / J K 翻页 / Esc 撤销
 */
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import ThemeToggle from "./ThemeToggle.vue";
import {
  finalizeExam,
  markingNext,
  submitSubjective,
  uncertainQueue,
  reviewObjective,
  recognizeExam,
  type MarkingSlice,
  type UncertainItem,
} from "../api";

const props = defineProps<{ examId: number; examName: string }>();
const emit = defineEmits<{ back: [] }>();

const tab = ref<"subjective" | "review">("subjective");
const slice = ref<MarkingSlice | null>(null);
const score = ref(0);
const comment = ref("");
const busy = ref(false);
const status = ref("");
const done = ref(0);
const uncertain = ref<UncertainItem[]>([]);
const reviewChoice = ref<Record<string, string>>({});

async function loadNext() {
  busy.value = true;
  status.value = "";
  try {
    slice.value = await markingNext(props.examId);
    if (slice.value) {
      score.value = slice.value.existing_score ?? 0;
      comment.value = slice.value.existing_comment ?? "";
    } else {
      status.value = "主观题已全部批完。";
    }
  } catch (e) {
    status.value = String(e);
  } finally {
    busy.value = false;
  }
}

async function submit() {
  if (!slice.value) return;
  if (score.value < 0 || score.value > slice.value.full_score) {
    status.value = `分数需在 0 ~ ${slice.value.full_score} 之间`;
    return;
  }
  busy.value = true;
  try {
    await submitSubjective([
      {
        sheet_id: slice.value.sheet_id,
        question_no: slice.value.question_no,
        score: score.value,
        comment: comment.value || undefined,
      },
    ]);
    done.value += 1;
    await loadNext();
  } catch (e) {
    status.value = String(e);
  } finally {
    busy.value = false;
  }
}

function undo() {
  if (!slice.value) return;
  score.value = slice.value.existing_score ?? 0;
  comment.value = slice.value.existing_comment ?? "";
  status.value = "已撤销本次输入（未提交）";
}

function pickScore(n: number) {
  score.value = n;
}

async function loadUncertain() {
  busy.value = true;
  try {
    uncertain.value = await uncertainQueue(props.examId);
  } catch (e) {
    status.value = String(e);
  } finally {
    busy.value = false;
  }
}

async function confirmOne(item: UncertainItem) {
  const key = `${item.sheet_id}-${item.question_no}`;
  const answer = reviewChoice.value[key] ?? item.detected ?? "";
  if (!answer) {
    status.value = "请选择要确认的选项";
    return;
  }
  busy.value = true;
  try {
    await reviewObjective([{ sheet_id: item.sheet_id, question_no: item.question_no, answer }]);
    await loadUncertain();
  } catch (e) {
    status.value = String(e);
  } finally {
    busy.value = false;
  }
}

async function runRecognize() {
  busy.value = true;
  try {
    const r = await recognizeExam(props.examId);
    status.value = `识别 ${r.recognized} 题，存疑 ${r.uncertain} 题`;
    await loadUncertain();
  } catch (e) {
    status.value = String(e);
  } finally {
    busy.value = false;
  }
}

async function finalize() {
  busy.value = true;
  try {
    await finalizeExam(props.examId);
    status.value = "总分已汇总";
  } catch (e) {
    status.value = String(e);
  } finally {
    busy.value = false;
  }
}

function onKey(e: KeyboardEvent) {
  if (tab.value !== "subjective" || !slice.value) return;
  const target = e.target as HTMLElement;
  if (target.tagName === "INPUT" || target.tagName === "TEXTAREA") return;
  if (/^[0-9]$/.test(e.key)) {
    pickScore(Number(e.key));
    e.preventDefault();
  } else if (e.key === "Enter") {
    void submit();
    e.preventDefault();
  } else if (e.key === "Escape") {
    undo();
    e.preventDefault();
  } else if (e.key.toLowerCase() === "j") {
    // J/K 翻页：预取下一份（与提交后行为一致，不写库）
    void loadNext();
    e.preventDefault();
  } else if (e.key.toLowerCase() === "k") {
    void loadNext();
    e.preventDefault();
  }
}

watch(tab, (t) => {
  if (t === "subjective" && !slice.value) void loadNext();
  if (t === "review") void loadUncertain();
});
onMounted(() => {
  void loadNext();
  window.addEventListener("keydown", onKey);
});
onBeforeUnmount(() => window.removeEventListener("keydown", onKey));
</script>

<template>
  <div class="workbench">
    <header>
      <div>
        <h2>{{ props.examName }} · 阅卷</h2>
        <p class="muted mono">exam #{{ props.examId }}</p>
      </div>
      <div class="actions">
        <button :class="{ active: tab === 'subjective' }" @click="tab = 'subjective'">主观题</button>
        <button :class="{ active: tab === 'review' }" @click="tab = 'review'">选择题复核</button>
        <ThemeToggle />
        <button class="ghost" @click="emit('back')">返回</button>
      </div>
    </header>

    <p v-if="status" class="status">{{ status }}</p>

    <!-- 主观题双栏 -->
    <template v-if="tab === 'subjective'">
      <div v-if="slice" class="grid">
        <section class="answer-pane">
          <h3>作答切片 · 第 {{ slice.question_no }} 题</h3>
          <div class="image-wrap"><img :src="slice.image_path" alt="作答切片" /></div>
          <p class="muted">sheet #{{ slice.sheet_id }} · 满分 {{ slice.full_score }}</p>
        </section>

        <aside class="score-pane">
          <h3>评分</h3>
          <div class="big-score mono">{{ score }} <span class="muted">/ {{ slice.full_score }}</span></div>
          <div class="score-grid">
            <button
              v-for="n in Math.floor(slice.full_score) + 1"
              :key="n"
              :class="{ picked: score === n - 1 }"
              @click="pickScore(n - 1)"
            >{{ n - 1 }}</button>
          </div>
          <label>批注
            <textarea v-model="comment" rows="4" placeholder="可选批注" />
          </label>
          <div class="submit-row">
            <button class="primary" :disabled="busy" @click="submit">提交并下一份 (Enter)</button>
            <button class="ghost" @click="undo">撤销 (Esc)</button>
          </div>
          <p class="muted hint">数字键给分 · Enter 提交 · J/K 翻页 · Esc 撤销</p>
          <p class="muted">本次会话已批 {{ done }} 份</p>
          <button class="ghost" :disabled="busy" @click="finalize">汇总总分</button>
        </aside>
      </div>
      <p v-else class="muted">{{ status || "正在取下一份…" }}</p>
    </template>

    <!-- 选择题存疑复核 -->
    <template v-else>
      <div class="review-head">
        <button :disabled="busy" @click="runRecognize">运行选择题识别</button>
        <p class="muted">仅展示存疑项；单填自动判分，多填/空填/两框接近进此队列（§4.3）。</p>
      </div>
      <p v-if="!uncertain.length" class="muted">暂无存疑项。</p>
      <div v-for="u in uncertain" :key="`${u.sheet_id}-${u.question_no}`" class="card review-card">
        <div class="review-row">
          <span>sheet #{{ u.sheet_id }} · 第 {{ u.question_no }} 题 · 识别 {{ u.detected ?? "空" }}</span>
          <select v-model="reviewChoice[`${u.sheet_id}-${u.question_no}`]">
            <option value="">选择正确答案</option>
            <option v-for="o in ['A','B','C','D','E','F','G','H']" :key="o" :value="o">{{ o }}</option>
          </select>
          <button :disabled="busy" @click="confirmOne(u)">确认</button>
        </div>
        <img v-if="u.image_path" :src="u.image_path" alt="选择题区块" class="choice-img" />
      </div>
    </template>
  </div>
</template>

<style scoped>
header { display: flex; justify-content: space-between; align-items: flex-start; }
h2 { font-size: 20px; margin: 0; }
h3 { font-size: 15px; margin: 0 0 10px; }
.actions { display: flex; gap: 8px; }
.actions .active { background: var(--blue); }
.grid { display: grid; grid-template-columns: minmax(0, 1fr) 320px; gap: 24px; margin-top: 16px; }
.answer-pane, .score-pane { display: flex; flex-direction: column; gap: 10px; }
.image-wrap { background: var(--bg-deep); border: 1px solid var(--line); border-radius: 6px; min-height: 360px; display: grid; place-items: center; overflow: hidden; }
.image-wrap img { max-width: 100%; max-height: 62vh; object-fit: contain; }
.big-score { font-size: 40px; font-weight: 700; }
.score-grid { display: grid; grid-template-columns: repeat(5, 1fr); gap: 6px; }
.score-grid button { padding: 10px 0; background: var(--card); border: 1px solid var(--line); }
.score-grid button.picked { background: var(--blue); border-color: var(--blue); }
label { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--muted); }
textarea, select { background: var(--input); color: var(--fg); border: 1px solid var(--line); border-radius: 5px; padding: 6px 8px; font: inherit; }
.submit-row { display: flex; gap: 8px; }
.submit-row .primary { flex: 1; }
.status { color: var(--amber); }
.hint { font-size: 12px; }
.review-head { display: flex; gap: 16px; align-items: center; margin: 16px 0; }
.review-card { margin-bottom: 10px; }
.review-row { display: flex; gap: 12px; align-items: center; flex-wrap: wrap; font-size: 13px; }
.choice-img { max-width: 100%; max-height: 240px; margin-top: 10px; }
.ghost { background: transparent; border: 1px solid var(--line); }
@media (max-width: 1000px) { .grid { grid-template-columns: 1fr; } }
</style>
