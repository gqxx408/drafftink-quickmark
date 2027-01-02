<script setup lang="ts">
/**
 * 无框阅卷工作台（参考 UI 重写）：键盘打分核心 + 双栏 + 存疑复核。
 * 接真实后端：marking_next / submit_subjective / uncertain_queue / review_objective / finalize_exam。
 */
import { computed, onBeforeUnmount, onMounted, reactive, ref } from "vue";
import { convertFileSrc } from "@tauri-apps/api/core";
import {
  finalizeExam,
  markingNext,
  submitSubjective,
  uncertainQueue,
  reviewObjective,
  recognizeExam,
  markingProgress,
  markingSlice,
  resetSubjective,
  type MarkingSlice,
  type MarkingProgressItem,
  type UncertainItem,
} from "../api";

const props = defineProps<{ examId: number; examName: string }>();
const emit = defineEmits<{
  back: [];
  progress: [marked: number, total: number];
}>();

/* ---------------- 状态 ---------------- */
const slice = ref<MarkingSlice | null>(null);
const view = ref<"marking" | "review" | "browse">("marking");
const progressItems = ref<MarkingProgressItem[]>([]);
const browseFilter = ref("");
const busy = ref(false);
const status = ref("");
const uncertainty = ref<UncertainItem[]>([]);
const reviewChoice = reactive<Record<string, string>>({});
const helpOpen = ref(false);
const celebrate = ref(false);
const clock = ref("");

// 键盘打分状态
const score = ref<number | null>(null);
const digitBuf = ref("");
const comment = ref("");
const points = reactive([
  { text: "要点正确", on: false },
  { text: "步骤完整", on: false },
  { text: "计算无误", on: false },
  { text: "作答规范", on: false },
]);
const pulsing = ref(false);
const invalidFlash = ref(false);
const toast = ref<{ text: string; type: string } | null>(null);
const submittedCount = ref(0);

let bufTimer: ReturnType<typeof setTimeout> | null = null;
let pulseTimer: ReturnType<typeof setTimeout> | null = null;
let toastTimer: ReturnType<typeof setTimeout> | null = null;
let tickTimer: ReturnType<typeof setInterval> | null = null;

const fullScore = computed(() => slice.value?.full_score ?? 0);
const presets = computed(() => {
  const f = fullScore.value;
  if (f <= 0) return [];
  return [0, f * 0.25, f * 0.5, f * 0.75, f].map((v) => Number(v.toFixed(1)));
});
const quickComments = ["步骤完整", "注意单位", "计算有误", "补上答句", "思路清晰"];
const ringDash = 2 * Math.PI * 16;
const ringOffset = computed(() => {
  const s = slice.value;
  if (!s || s.total_count === 0) return ringDash;
  return ringDash * (1 - s.marked_count / s.total_count);
});

/** 复核图：逐题选项行裁剪图（无裁剪图时回退整张扫描图） */
function reviewImageSrc(path: string | null): string {
  if (!path) return "";
  if (typeof window !== "undefined" && "__TAURI_INTERNALS__" in window) {
    return convertFileSrc(path);
  }
  return path;
}

const helpRows = [
  { keys: ["0", "~", "9"], d: "直接打分（连按 1、2 = 12 分）" },
  { keys: ["Enter"], d: "提交并跳下一份" },
  { keys: ["J"], d: "跳过 / 下一份" },
  { keys: ["K"], d: "上一份" },
  { keys: ["Esc"], d: "撤销输入 / 回退" },
  { keys: ["Shift", "1~4"], d: "切换得分点（自动分值）" },
  { keys: ["?"], d: "打开本速查表" },
];

/* ---------------- 工具 ---------------- */
const fmt = (v: number) => (Number.isInteger(v) ? String(v) : v.toFixed(1));
const clamp = (v: number) => Math.min(fullScore.value, Math.max(0, v));

function showToast(text: string, type = "") {
  toast.value = { text, type };
  if (toastTimer) clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (toast.value = null), 1900);
}
function pulse() {
  pulsing.value = false;
  if (pulseTimer) clearTimeout(pulseTimer);
  requestAnimationFrame(() => {
    pulsing.value = true;
    pulseTimer = setTimeout(() => (pulsing.value = false), 190);
  });
}
function flashInvalid() {
  invalidFlash.value = false;
  requestAnimationFrame(() => {
    invalidFlash.value = true;
    setTimeout(() => (invalidFlash.value = false), 320);
  });
}

/* ---------------- 键盘打分核心（移植参考 UI） ---------------- */
function canExtend(buf: string) {
  for (let d = 0; d <= 9; d++) if (Number(buf + d) <= fullScore.value) return true;
  return false;
}
function appendDigit(d: string) {
  if (bufTimer) clearTimeout(bufTimer);
  const candidate = digitBuf.value + d;
  digitBuf.value = Number(candidate) > fullScore.value ? d : candidate;
  setScore(Number(digitBuf.value), true);
  bufTimer = setTimeout(() => (digitBuf.value = ""), canExtend(digitBuf.value) ? 950 : 650);
}
function setScore(v: number, fromDigit = false) {
  score.value = clamp(v);
  if (!fromDigit) {
    if (bufTimer) clearTimeout(bufTimer);
    digitBuf.value = "";
  }
  pulse();
}
function clearInput() {
  if (bufTimer) clearTimeout(bufTimer);
  digitBuf.value = "";
  score.value = null;
  points.forEach((p) => (p.on = false));
  pulse();
}
function togglePoint(i: number) {
  points[i].on = !points[i].on;
  const onCount = points.filter((p) => p.on).length;
  if (bufTimer) clearTimeout(bufTimer);
  digitBuf.value = "";
  const perPoint = fullScore.value / points.length;
  setScore(clamp(Number((onCount * perPoint).toFixed(1))));
}
function addComment(c: string) {
  comment.value = comment.value ? (comment.value.includes(c) ? comment.value : comment.value + "；" + c) : c;
}

/* ---------------- 试卷流转（真实 API） ---------------- */
function fillFromSlice(s: MarkingSlice) {
  score.value = s.existing_score ?? null;
  comment.value = s.existing_comment ?? "";
  points.forEach((p) => (p.on = false));
  digitBuf.value = "";
}

async function loadNext() {
  busy.value = true;
  status.value = "";
  try {
    const s = await markingNext(props.examId);
    if (s) {
      slice.value = s;
      fillFromSlice(s);
      emit("progress", s.marked_count, s.total_count);
    } else {
      slice.value = null;
      celebrate.value = true;
      status.value = "主观题已全部批完。";
    }
  } catch (e) {
    status.value = String(e);
  } finally {
    busy.value = false;
  }
}

async function commit() {
  if (!slice.value) return;
  if (score.value === null) {
    flashInvalid();
    showToast("先按数字键打分，再按 Enter 提交", "warn");
    return;
  }
  if (score.value > fullScore.value) {
    flashInvalid();
    showToast(`分数不能超过满分 ${fullScore.value}`, "err");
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
    submittedCount.value += 1;
    showToast(`已提交 ${fmt(score.value)} 分`);
    comment.value = "";
    await loadNext();
  } catch (e) {
    showToast(String(e), "err");
  } finally {
    busy.value = false;
  }
}

function undo() {
  if (digitBuf.value || score.value !== null) {
    clearInput();
    showToast("已清空当前输入");
    return;
  }
  if (slice.value?.existing_score !== null && slice.value?.existing_score !== undefined) {
    fillFromSlice(slice.value);
    showToast("已还原为上次提交");
    return;
  }
  showToast("没有可撤销的记录", "warn");
}

function next() {
  void loadNext(); // 跳过当前（不提交），取下一份未阅
}
function prev() {
  showToast("服务端按未阅顺序供卷，当前份即待阅首份", "warn");
}

async function finalize() {
  busy.value = true;
  try {
    await finalizeExam(props.examId);
    showToast("总分已汇总");
  } catch (e) {
    showToast(String(e), "err");
  } finally {
    busy.value = false;
  }
}

/* ---------------- 存疑复核 ---------------- */
function switchToReview() {
  view.value = "review";
  void loadUncertain();
}
function switchToBrowse() {
  view.value = "browse";
  void loadProgress();
}
async function loadProgress() {
  busy.value = true;
  try {
    progressItems.value = await markingProgress(props.examId);
  } catch (e) {
    status.value = String(e);
  } finally {
    busy.value = false;
  }
}
const filteredProgress = computed(() => {
  const q = browseFilter.value.trim().toLowerCase();
  if (!q) return progressItems.value;
  return progressItems.value.filter((p) =>
    [p.student_no, p.student_name, String(p.sheet_id), `第 ${p.question_no} 题`]
      .some((v) => (v ?? "").toLowerCase().includes(q)),
  );
});
/** 按 sheet + 题号定位切片，切回阅卷视图改分/回看 */
async function locateSlice(sheetId: number, questionNo: number) {
  busy.value = true;
  try {
    const s = await markingSlice(props.examId, sheetId, questionNo);
    if (s) {
      slice.value = s;
      fillFromSlice(s);
      emit("progress", s.marked_count, s.total_count);
      view.value = "marking";
      showToast(`已定位 sheet #${sheetId} 第 ${questionNo} 题`);
    }
  } catch (e) {
    showToast(String(e), "err");
  } finally {
    busy.value = false;
  }
}
/** 打回重批：删除该题给分，回到待阅队列 */
async function resetOne(sheetId: number, questionNo: number) {
  busy.value = true;
  try {
    await resetSubjective(sheetId, questionNo);
    showToast(`已打回 sheet #${sheetId} 第 ${questionNo} 题`);
    await loadProgress();
    await loadNext();
  } catch (e) {
    showToast(String(e), "err");
  } finally {
    busy.value = false;
  }
}
async function loadUncertain() {
  busy.value = true;
  try {
    uncertainty.value = await uncertainQueue(props.examId);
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
    showToast(`识别 ${r.recognized} 题，存疑 ${r.uncertain} 题`);
    await loadUncertain();
  } catch (e) {
    showToast(String(e), "err");
  } finally {
    busy.value = false;
  }
}
async function confirmOne(u: UncertainItem) {
  const key = `${u.sheet_id}-${u.question_no}`;
  const answer = reviewChoice[key] ?? u.detected ?? "";
  if (!answer) {
    showToast("请选择答案", "warn");
    return;
  }
  busy.value = true;
  try {
    await reviewObjective([{ sheet_id: u.sheet_id, question_no: u.question_no, answer }]);
    await loadUncertain();
  } catch (e) {
    showToast(String(e), "err");
  } finally {
    busy.value = false;
  }
}
async function confirmPage() {
  const items = uncertainty.value
    .map((u) => ({
      sheet_id: u.sheet_id,
      question_no: u.question_no,
      answer: reviewChoice[`${u.sheet_id}-${u.question_no}`] ?? u.detected ?? "",
    }))
    .filter((x) => x.answer);
  if (!items.length) {
    showToast("请先为存疑项选择答案", "warn");
    return;
  }
  busy.value = true;
  try {
    await reviewObjective(items);
    showToast(`已确认 ${items.length} 项`);
    await loadUncertain();
  } catch (e) {
    showToast(String(e), "err");
  } finally {
    busy.value = false;
  }
}

/* ---------------- 全局键盘 ---------------- */
function onKey(e: KeyboardEvent) {
  if (e.ctrlKey || e.metaKey || e.altKey) return;
  const k = e.key;
  if (helpOpen.value) {
    if (k === "Escape" || k === "?") {
      helpOpen.value = false;
      e.preventDefault();
    }
    return;
  }
  if (k === "?" || (k === "/" && e.shiftKey)) {
    helpOpen.value = true;
    e.preventDefault();
    return;
  }
  if (celebrate.value) {
    if (k === "Escape") celebrate.value = false;
    return;
  }
  if (view.value !== "marking" || !slice.value) return;
  const t = e.target as HTMLElement;
  if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.isContentEditable)) {
    if (k === "Escape") t.blur();
    return;
  }
  if (/^[0-9]$/.test(k)) appendDigit(k);
  else if (k === "Enter") void commit();
  else if (k === "Escape") undo();
  else if (k === "j" || k === "J" || k === "ArrowRight") next();
  else if (k === "k" || k === "K" || k === "ArrowLeft") prev();
  else if (e.shiftKey && /^Digit[1-4]$/.test(e.code)) togglePoint(Number(e.code.slice(5)) - 1);
  else return;
  e.preventDefault();
}

onMounted(() => {
  void loadNext();
  window.addEventListener("keydown", onKey);
  const tick = () => (clock.value = new Date().toLocaleTimeString("zh-CN", { hour12: false }));
  tick();
  tickTimer = setInterval(tick, 1000);
});
onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKey);
  if (bufTimer) clearTimeout(bufTimer);
  if (pulseTimer) clearTimeout(pulseTimer);
  if (toastTimer) clearTimeout(toastTimer);
  if (tickTimer) clearInterval(tickTimer);
});

defineExpose({ toggleHelp: () => (helpOpen.value = !helpOpen.value) });
</script>

<template>
  <div class="marking-root" :class="{ 'is-done': !!celebrate }">
    <!-- 阅卷工作台：双栏 -->
    <main v-if="view === 'marking'" class="main dual">
      <section class="paper-pane">
        <div class="pane-head">
          <div class="student-line">
            <span class="student-name">{{ slice?.student_name ?? '未绑定学生' }}</span>
            <span class="student-meta">{{ slice?.student_no ?? '—' }} · {{ slice?.class_id ?? '—' }}</span>
          </div>
          <div class="counter">
            第 <b>{{ (slice?.marked_count ?? 0) + 1 }}</b> / {{ slice?.total_count ?? 0 }} 份
            <span class="prefetch">◈ 下一张已预取</span>
          </div>
        </div>

        <div class="paper-scroll">
          <div v-if="slice" class="paper" :key="slice.sheet_id + '-' + slice.question_no">
            <div class="paper-tag">第 {{ slice.question_no }} 题 · 主观题作答区（自动切出）</div>
            <div class="paper-title">sheet #{{ slice.sheet_id }} · 作答切片</div>
            <img v-if="slice.image_path" :src="slice.image_path" alt="作答切片" class="answer-image" />
            <div v-else class="answer-lines">
              <p class="hand">（该答题卡未切出主观题区块图）</p>
            </div>
            <div class="paper-footer">
              <span>sheet #{{ slice.sheet_id }}</span>
              <span>配准 ok · 透视校正</span>
            </div>
          </div>
          <div v-else class="paper paper-empty">
            <p>没有待阅的主观题切片。</p>
          </div>
          <div class="paper-hint">此区域由模板自动对齐切出，无需人工划分区块</div>
        </div>
      </section>

      <aside class="score-pane">
        <div class="score-head">
          <div>
            <div class="score-label">键盘打分</div>
            <div class="score-sub">直接按数字键，回车提交并跳下一份</div>
          </div>
          <span class="kbd-cluster"><kbd>0</kbd>–<kbd>9</kbd></span>
        </div>

        <div class="score-display" :class="{ pulse: pulsing, invalid: invalidFlash, full: score === fullScore }">
          <div class="score-num">
            <template v-if="score !== null">{{ fmt(score) }}</template>
            <span v-else class="score-empty">—</span>
          </div>
          <div class="score-den">/ {{ fullScore }}</div>
          <div v-if="digitBuf" class="score-buf">输入中 {{ digitBuf }}<span class="caret">▍</span></div>
        </div>

        <div class="section">
          <div class="section-title">得分点 <span class="hint-inline">Shift + 1~4 切换</span></div>
          <div class="points">
            <button v-for="(p, i) in points" :key="i" class="point" :class="{ on: p.on }" @click="togglePoint(i)">
              <span class="point-box"><svg v-if="p.on"><use href="#i-check"></use></svg></span>
              <span class="point-text">{{ p.text }}</span>
              <span class="point-score">+{{ fmt(fullScore / points.length) }}</span>
            </button>
          </div>
        </div>

        <div class="section">
          <div class="section-title">常用分档 <span class="hint-inline">可点，也可键盘输入</span></div>
          <div class="preset-row">
            <button v-for="v in presets" :key="v" class="preset" :class="{ active: score === v }" @click="setScore(v)">{{ fmt(v) }}</button>
          </div>
        </div>

        <div class="section">
          <div class="section-title">批注 <span class="hint-inline">Tab 聚焦输入框</span></div>
          <div class="quick-comments">
            <button v-for="c in quickComments" :key="c" @click="addComment(c)">{{ c }}</button>
          </div>
          <input v-model="comment" class="comment-input" placeholder="可选：补充批注…" @keydown.stop />
        </div>

        <div class="submit-area">
          <button class="btn-primary" :disabled="busy" @click="commit">
            <svg><use href="#i-check"></use></svg>
            提交并下一份 <kbd>Enter</kbd>
          </button>
          <div class="submit-row">
            <button class="btn-ghost" @click="undo">撤销 <kbd>Esc</kbd></button>
            <button class="btn-ghost" @click="prev">上一份 <kbd>K</kbd></button>
            <button class="btn-ghost" @click="next">跳过 <kbd>J</kbd></button>
          </div>
          <button class="btn-ghost" style="width:100%;margin-top:8px" :disabled="busy" @click="finalize">汇总总分</button>
          <div class="view-tabs">
            <button :class="{ active: view === 'marking' }" @click="view = 'marking'">阅卷</button>
            <button @click="switchToReview">存疑复核</button>
            <button @click="switchToBrowse">已阅回看</button>
            <button :disabled="busy" @click="runRecognize">重新识别</button>
          </div>
          <div v-if="toast" class="toast" :class="toast.type">{{ toast.text }}</div>
          <p v-if="status" class="status" style="font-size:12px">{{ status }}</p>
        </div>
      </aside>
    </main>

    <!-- 存疑复核：单栏 -->
    <main v-else-if="view === 'review'" class="main single">
      <div class="view-card">
        <div class="view-head">
          <h2>存疑复核队列</h2>
          <span>仅复核识别置信度不足的填涂，不做全量复核</span>
        </div>
        <div class="review-list">
          <div v-for="(u, i) in uncertainty" :key="`${u.sheet_id}-${u.question_no}`" class="review-card" :class="{ focused: i === 0 }">
            <div class="review-row">
              <span class="r-no">{{ i + 1 }}</span>
              <span class="r-name">#{{ u.sheet_id }}</span>
              <span class="r-q">第 {{ u.question_no }} 题</span>
              <span class="r-detected">识别 <b>{{ u.detected ?? '空' }}</b></span>
              <span class="r-opts">
                <button v-for="o in ['A','B','C','D']" :key="o" :class="{ sel: reviewChoice[`${u.sheet_id}-${u.question_no}`] === o }"
                        @click="reviewChoice[`${u.sheet_id}-${u.question_no}`] = o">{{ o }}</button>
              </span>
              <button class="btn-ghost" style="flex:none" :disabled="busy" @click="confirmOne(u)">确认</button>
            </div>
            <img v-if="reviewImageSrc(u.image_path)" :src="reviewImageSrc(u.image_path)"
                 :alt="`第 ${u.question_no} 题填涂行`" class="review-crop" />
          </div>
          <p v-if="!uncertainty.length" class="muted">暂无存疑项。可点击「重新识别」生成。</p>
        </div>
        <div class="view-foot">
          <button class="btn-ghost" style="flex:none" :disabled="busy" @click="confirmPage">批量确认本页</button>
          复核结果直接进入成绩汇总。
          <button class="btn-ghost" style="flex:none" @click="view = 'marking'">返回阅卷</button>
        </div>
      </div>
    </main>

    <!-- 已阅回看 / 改分 / 打回重批：单栏 -->
    <main v-else class="main single">
      <div class="view-card">
        <div class="view-head">
          <h2>已阅回看 · 改分</h2>
          <span>按学号/姓名/题号定位切片，点击回看改分，或打回重批</span>
        </div>
        <div class="row" style="margin-bottom:12px">
          <input v-model="browseFilter" class="comment-input" style="max-width:340px"
                 placeholder="搜索学号 / 姓名 / sheet ID / 题号" />
          <span class="muted mono">{{ filteredProgress.length }} / {{ progressItems.length }} 条</span>
          <button class="btn-ghost" style="flex:none" @click="loadProgress">刷新</button>
          <button class="btn-ghost" style="flex:none" @click="view = 'marking'">返回阅卷</button>
        </div>
        <div class="table-wrap">
          <table>
            <thead><tr><th>学号</th><th>姓名</th><th>题号</th><th>状态</th><th>得分</th><th>批注</th><th>操作</th></tr></thead>
            <tbody>
              <tr v-for="p in filteredProgress" :key="`${p.sheet_id}-${p.question_no}`">
                <td class="mono">{{ p.student_no ?? '—' }}</td>
                <td>{{ p.student_name ?? '—' }}</td>
                <td class="mono">第 {{ p.question_no }} 题</td>
                <td><span :class="p.marked ? 'ok' : 'warn'">{{ p.marked ? '已阅' : '待阅' }}</span></td>
                <td class="mono">{{ p.score ?? '—' }}</td>
                <td class="muted">{{ p.comment ?? '' }}</td>
                <td class="row" style="gap:6px">
                  <button class="btn-ghost" style="flex:none;padding:4px 10px" @click="locateSlice(p.sheet_id, p.question_no)">定位 / 改分</button>
                  <button v-if="p.marked" class="btn-ghost" style="flex:none;padding:4px 10px" :disabled="busy"
                          @click="resetOne(p.sheet_id, p.question_no)">打回重批</button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
        <p v-if="!filteredProgress.length" class="muted" style="margin-top:12px">暂无主观题切片。</p>
      </div>
    </main>

    <!-- 帮助浮层 -->
    <div v-if="helpOpen" class="overlay" @click.self="helpOpen = false">
      <div class="help-card">
        <div class="help-head"><h2>键盘速查</h2><button class="icon-btn" @click="helpOpen = false"><svg><use href="#i-close"></use></svg></button></div>
        <div class="help-grid">
          <div v-for="h in helpRows" :key="h.keys.join()" class="help-row">
            <span class="help-keys"><kbd v-for="x in h.keys" :key="x">{{ x }}</kbd></span>
            <span>{{ h.d }}</span>
          </div>
        </div>
        <div class="help-foot">手不离键盘，阅卷全程不需要鼠标。输入框聚焦时不劫持按键。</div>
      </div>
    </div>

    <!-- 完成庆祝 -->
    <div v-if="celebrate" class="celebrate" @click.self="celebrate = false">
      <div class="celebrate-card">
        <div class="celebrate-icon"><svg><use href="#i-check"></use></svg></div>
        <h2>本场主观题批完</h2>
        <p>共提交 {{ submittedCount }} 份 · 可到统计面板汇总总分并发布</p>
        <button class="btn-primary" @click="celebrate = false; emit('back')">去统计与发布</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.marking-root { display: contents; }
.main.dual { grid-template-columns: 1fr 372px; }

/* 左：答题卡纸 */
.paper-pane { display: flex; flex-direction: column; min-width: 0; background: var(--pane); }
.pane-head { display: flex; align-items: center; justify-content: space-between; padding: 12px 20px; border-bottom: 1px solid var(--line-soft); }
.student-line { display: flex; align-items: baseline; gap: 12px; }
.student-name { font-size: 19px; font-weight: 650; letter-spacing: .5px; }
.student-meta { color: var(--text-3); font: 12px var(--mono); }
.counter { color: var(--text-2); font-size: 12.5px; }
.counter b { color: var(--accent); font: 600 15px var(--mono); }
.prefetch { margin-left: 12px; color: var(--text-3); font-size: 11px; }
.paper-scroll { flex: 1; overflow: auto; padding: 24px; display: flex; flex-direction: column; align-items: center; }
.paper { width: min(100%, 660px); min-height: 430px; padding: 26px 30px 18px; background: var(--paper); color: var(--paper-ink); border-radius: 4px; box-shadow: var(--shadow); animation: paperIn .22s ease; }
.paper-empty { display: grid; place-items: center; color: var(--paper-ink); }
.paper-tag { display: inline-block; padding: 3px 9px; border-radius: 4px; background: #e9f7f1; color: #0b7a58; font: 600 11px var(--sans); }
.paper-title { margin: 12px 0 18px; font-size: 15px; font-weight: 600; color: #33465a; }
.answer-image { display: block; max-width: 100%; max-height: 56vh; margin: 0 auto; object-fit: contain; }
.answer-lines { padding: 6px 0 4px; background: repeating-linear-gradient(to bottom, transparent 0, transparent 37px, var(--paper-line) 37px, var(--paper-line) 38px); }
.hand { height: 38px; margin: 0; line-height: 38px; font-family: "Kaiti SC", "STKaiti", "KaiTi", cursive; font-size: 20px; color: #27405c; white-space: nowrap; overflow: hidden; }
.paper-footer { display: flex; justify-content: space-between; margin-top: 18px; padding-top: 10px; border-top: 1px dashed #cbd3db; color: #8c9aa8; font: 10px var(--mono); }
.paper-hint { margin-top: 14px; color: var(--text-3); font-size: 11.5px; }
@keyframes paperIn { from { opacity: .4; transform: translateY(8px); } to { opacity: 1; transform: none; } }

/* 右：评分面板 */
.score-pane { display: flex; flex-direction: column; padding: 18px 20px; overflow: auto; border-left: 1px solid var(--line); background: var(--bg-2); }
.score-head { display: flex; justify-content: space-between; align-items: flex-start; }
.score-label { font-size: 15px; font-weight: 650; }
.score-sub { color: var(--text-3); font-size: 11.5px; margin-top: 2px; }
.kbd-cluster { color: var(--text-3); font-size: 11px; }
.score-display { position: relative; display: flex; align-items: baseline; justify-content: center; gap: 8px; margin: 16px 0 18px; padding: 16px 0 20px; border: 1px solid var(--line); border-radius: var(--radius); background: var(--bg-3); transition: border-color .2s, box-shadow .2s; }
.score-display.pulse { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }
.score-display.full { border-color: var(--accent); background: var(--accent-soft); }
.score-display.invalid { animation: shake .3s; border-color: var(--danger); }
@keyframes shake { 25% { transform: translateX(-5px); } 75% { transform: translateX(5px); } }
.score-num { font: 700 62px/1 var(--mono); font-variant-numeric: tabular-nums; letter-spacing: -2px; }
.score-empty { color: var(--text-3); font-weight: 400; }
.score-den { color: var(--text-3); font: 500 18px var(--mono); }
.score-buf { position: absolute; bottom: 6px; right: 12px; color: var(--accent); font: 11px var(--mono); }
.caret { animation: blink .8s step-end infinite; }
@keyframes blink { 50% { opacity: 0; } }
.section { margin-bottom: 16px; }
.points { display: grid; gap: 5px; }
.point { display: flex; align-items: center; gap: 9px; width: 100%; padding: 7px 10px; border: 1px solid var(--line-soft); border-radius: 8px; background: var(--bg-3); color: var(--text-2); font-size: 12.5px; text-align: left; transition: .15s; }
.point:hover { border-color: var(--accent); }
.point.on { border-color: var(--accent); background: var(--accent-soft); color: var(--text); }
.point-box { width: 16px; height: 16px; border: 1.5px solid var(--text-3); border-radius: 4px; display: grid; place-items: center; flex: none; }
.point.on .point-box { background: var(--accent); border-color: var(--accent); color: #06231c; }
.point-box svg { width: 12px; height: 12px; }
.point-text { flex: 1; }
.point-score { font: 600 11px var(--mono); color: var(--text-3); }
.point.on .point-score { color: var(--accent); }
.preset-row { display: flex; gap: 6px; }
.preset { flex: 1; padding: 7px 0; border: 1px solid var(--line); border-radius: 8px; background: var(--bg-3); color: var(--text-2); font: 600 13px var(--mono); transition: .15s; }
.preset:hover { border-color: var(--accent); color: var(--accent); }
.preset.active { background: var(--accent); border-color: var(--accent); color: #06231c; }
.quick-comments { display: flex; flex-wrap: wrap; gap: 5px; margin-bottom: 7px; }
.quick-comments button { padding: 4px 9px; border: 1px solid var(--line); border-radius: 999px; background: transparent; color: var(--text-3); font-size: 11.5px; }
.quick-comments button:hover { color: var(--accent); border-color: var(--accent); }
.comment-input { width: 100%; padding: 9px 11px; border: 1px solid var(--line); border-radius: 8px; background: var(--bg-3); color: var(--text); font-size: 13px; outline: none; }
.comment-input:focus { border-color: var(--accent); }
.submit-area { margin-top: auto; padding-top: 8px; }
.submit-row { display: flex; gap: 6px; margin-top: 8px; }
.toast { margin-top: 8px; padding: 7px 11px; border-radius: 8px; font-size: 12px; background: var(--accent-soft); color: var(--accent); }
.toast.warn { background: rgba(255,169,77,.12); color: var(--warn); }
.toast.err { background: rgba(255,107,107,.12); color: var(--danger); }
.view-tabs { display: flex; gap: 6px; margin-top: 12px; }
.view-tabs button { flex: 1; padding: 7px 4px; border: 1px solid var(--line); border-radius: 8px; background: transparent; color: var(--text-2); font-size: 11.5px; }
.view-tabs button.active { border-color: var(--accent); color: var(--accent); background: var(--accent-soft); }

/* 存疑复核 */
.review-list { display: grid; gap: 8px; }
.review-card { padding: 10px 14px; border: 1px solid var(--line-soft); border-radius: 9px; background: var(--bg-3); font-size: 12.5px; }
.review-card.focused { border-color: var(--warn); }
.review-row { display: flex; align-items: center; gap: 14px; flex-wrap: wrap; }
.review-crop { display: block; max-width: 100%; max-height: 180px; margin-top: 10px; border: 1px solid var(--line); border-radius: 4px; background: var(--paper); object-fit: contain; }
.r-no { font: 600 12px var(--mono); color: var(--text-3); width: 28px; }
.r-name { font-weight: 600; width: 60px; }
.r-q { color: var(--text-2); width: 80px; }
.r-detected { color: var(--text-3); flex: 1; }
.r-detected b { color: var(--warn); font: 600 13px var(--mono); }
.r-opts { display: flex; gap: 4px; }
.r-opts button { width: 28px; height: 26px; border: 1px solid var(--line); border-radius: 6px; background: transparent; color: var(--text-2); font: 600 12px var(--mono); }
.r-opts button.sel { background: var(--accent); border-color: var(--accent); color: #06231c; }
.table-wrap { max-height: 460px; overflow: auto; border: 1px solid var(--line); border-radius: 10px; }
.table-wrap table { width: 100%; border-collapse: collapse; font-size: 12.5px; }
.table-wrap th, .table-wrap td { text-align: left; padding: 7px 10px; border-bottom: 1px solid var(--line-soft); }
.table-wrap th { color: var(--text-3); font-weight: 500; position: sticky; top: 0; background: var(--bg-2); }
.ok { color: var(--accent); }
.warn { color: var(--warn); }
</style>
