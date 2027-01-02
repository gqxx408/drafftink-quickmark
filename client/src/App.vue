<script setup lang="ts">
/**
 * 快阅 · 无框阅卷工作台 — Shell（参考 UI 重写）。
 * 顶栏 + 侧栏导航 + 主区 + 状态条；视图：阅卷/复核/模板/统计/发布，另有配准/反馈。
 * 所有业务能力接真实后端，保持不变。
 */
import { computed, onMounted, ref } from "vue";
import {
  fetchTemplate,
  fetchTemplateVersions,
  fetchTemplates,
  createExam,
  listExams,
  changeExamStatus,
  authStatus,
  logout,
  type AuthStatus,
  type Template,
  type Exam,
} from "./api";
import TemplateEditor from "./components/TemplateEditor.vue";
import AlignView from "./components/AlignView.vue";
import MarkingWorkbench from "./components/MarkingWorkbench.vue";
import StatsPanel from "./components/StatsPanel.vue";
import FeedbackPanel from "./components/FeedbackPanel.vue";
import AnswerEditor from "./components/AnswerEditor.vue";
import ExchangePanel from "./components/ExchangePanel.vue";
import LoginView from "./components/LoginView.vue";
import { theme, toggleTheme } from "./theme";

const templates = ref<Template[]>([]);
const error = ref("");
const loading = ref(false);

// 主视图
type View = "marking" | "review" | "answers" | "template" | "stats" | "publish" | "align" | "exams" | "feedback" | "exchange";
const view = ref<View>("exams");

// 编辑器状态
type EditorState =
  | { mode: "new" }
  | { mode: "edit"; id: number }
  | { mode: "derive"; id: number }
  | null;
const editor = ref<EditorState>(null);
const editorSource = ref<Template | null>(null);

// 考试选择
const exams = ref<Exam[]>([]);
const activeExam = ref<Exam | null>(null);
const newExamName = ref("");
const newExamSubject = ref("数学");
const newExamTemplate = ref<number | null>(null);
const examError = ref("");

// 顶栏进度环（由阅卷工作台回传）
const progress = ref({ marked: 0, total: 0 });
const workbench = ref<InstanceType<typeof MarkingWorkbench> | null>(null);
const ringDash = 2 * Math.PI * 16;
const ringOffset = computed(() =>
  progress.value.total === 0 ? ringDash : ringDash * (1 - progress.value.marked / progress.value.total),
);

const clock = ref("");
let tickTimer: ReturnType<typeof setInterval> | null = null;

const navItems = computed(() => [
  { id: "marking" as View, label: "阅卷工作台", icon: "i-mark" },
  { id: "review" as View, label: "存疑复核", icon: "i-review" },
  { id: "answers" as View, label: "标准答案", icon: "i-check" },
  { id: "template" as View, label: "模板编辑", icon: "i-template" },
  { id: "stats" as View, label: "统计面板", icon: "i-chart" },
  { id: "publish" as View, label: "发布成绩", icon: "i-send" },
]);

async function loadExams() {
  try {
    exams.value = await listExams();
  } catch (e) {
    examError.value = String(e);
  }
}

async function addExam() {
  examError.value = "";
  if (!newExamName.value.trim() || newExamTemplate.value === null) {
    examError.value = "请填写考试名并选择模板";
    return;
  }
  try {
    const t = templates.value.find((t) => t.id === newExamTemplate.value);
    await createExam({
      name: newExamName.value.trim(),
      subject: newExamSubject.value,
      template_id: newExamTemplate.value!,
      template_version: t?.version ?? 1,
    });
    newExamName.value = "";
    await loadExams();
  } catch (e) {
    examError.value = String(e);
  }
}

const STATUS_NEXT: Record<string, string> = {
  draft: "scanning",
  scanning: "marking",
  marking: "published",
};
async function advanceExam(e: Exam) {
  const next = STATUS_NEXT[e.status];
  if (!next) return;
  examError.value = "";
  try {
    await changeExamStatus(e.id, next);
    await loadExams();
  } catch (err) {
    examError.value = String(err);
  }
}

function openExam(e: Exam, v: View = "marking") {
  activeExam.value = e;
  progress.value = { marked: 0, total: 0 };
  view.value = v;
}

function onProgress(marked: number, total: number) {
  progress.value = { marked, total };
}

function blockCount(t: Template): number {
  const blocks = (t.definition as { blocks?: unknown[] }).blocks;
  return blocks?.length ?? 0;
}

async function load() {
  loading.value = true;
  error.value = "";
  try {
    templates.value = await fetchTemplates();
  } catch (e) {
    error.value = String(e);
  } finally {
    loading.value = false;
  }
}

async function openEditor(mode: "edit" | "derive", id: number) {
  editorSource.value = await fetchTemplate(id);
  editor.value = { mode, id };
}
function startNew() {
  editorSource.value = null;
  editor.value = { mode: "new" };
}
function onSaved() {
  editor.value = null;
  editorSource.value = null;
  void load();
}

// 版本历史
const versionsFor = ref<number | null>(null);
const versions = ref<Template[]>([]);
async function showVersions(id: number) {
  if (versionsFor.value === id) {
    versionsFor.value = null;
    return;
  }
  versions.value = await fetchTemplateVersions(id);
  versionsFor.value = id;
}

function openHelp() {
  // 帮助浮层在阅卷工作台内；通过暴露方法触发
  if (view.value === "marking" && workbench.value) workbench.value.toggleHelp();
  else view.value = "marking";
}

const examChip = computed(() => {
  const e = activeExam.value;
  if (!e) return { name: "未选择考试", subject: "—" };
  return { name: e.name, subject: e.subject };
});

const auth = ref<AuthStatus | null>(null);
const authChecked = ref(false);

async function checkAuth() {
  try {
    auth.value = await authStatus();
  } catch {
    auth.value = null;
  }
  authChecked.value = true;
  if (auth.value?.authenticated) {
    await load();
    await loadExams();
  }
}

async function onLoggedIn() {
  auth.value = await authStatus();
  await load();
  await loadExams();
}

async function doLogout() {
  await logout();
  auth.value = null;
  templates.value = [];
  exams.value = [];
  activeExam.value = null;
  editor.value = null;
}

onMounted(() => {
  void checkAuth();
  const tick = () => (clock.value = new Date().toLocaleTimeString("zh-CN", { hour12: false }));
  tick();
  tickTimer = setInterval(tick, 1000);
});
</script>

<template>
  <LoginView v-if="authChecked && !auth?.authenticated" @logged-in="onLoggedIn" />
  <div v-else-if="authChecked" class="shell">
    <!-- ============ 顶栏 ============ -->
    <header class="topbar">
      <div class="brand">
        <div class="brand-mark">K</div>
        <div class="brand-text">
          <strong>快阅 <span class="brand-sub">· 无框</span></strong>
          <small>考前定模板 · 考后零框选</small>
        </div>
      </div>

      <div class="exam-chip" @click="view = 'exams'" style="cursor:pointer" title="切换考试">
        <span class="exam-dot"></span>
        <span>{{ examChip.name }}</span>
        <span class="exam-sep">/</span>
        <span class="exam-muted">{{ examChip.subject }}</span>
      </div>

      <div class="top-actions">
        <div class="progress-wrap" title="阅卷进度">
          <svg class="ring" viewBox="0 0 40 40">
            <circle class="ring-bg" cx="20" cy="20" r="16"></circle>
            <circle class="ring-fg" cx="20" cy="20" r="16" :stroke-dasharray="ringDash" :stroke-dashoffset="ringOffset"></circle>
          </svg>
          <span class="ring-text">{{ progress.marked }}/{{ progress.total }}</span>
        </div>
        <button class="icon-btn" @click="toggleTheme" :title="theme === 'dark' ? '切换亮色' : '切换暗色'">
          <svg><use :href="theme === 'dark' ? '#i-sun' : '#i-moon'"></use></svg>
        </button>
        <button class="icon-btn" @click="openHelp" title="快捷键帮助 (?)">
          <svg><use href="#i-keyboard"></use></svg>
        </button>
        <button class="icon-btn" @click="doLogout" title="退出登录">
          <svg><use href="#i-logout"></use></svg>
        </button>
      </div>
    </header>

    <!-- ============ 侧栏 ============ -->
    <nav class="sidebar">
      <div class="nav-label">工作区</div>
      <button v-for="n in navItems" :key="n.id" class="nav-item" :class="{ active: view === n.id && !editor }"
              :disabled="!activeExam" @click="view = n.id">
        <svg><use :href="'#' + n.icon"></use></svg>
        <span>{{ n.label }}</span>
      </button>

      <div class="nav-label" style="margin-top:10px">准备</div>
      <button class="nav-item" :class="{ active: view === 'align' }" @click="view = 'align'">
        <svg><use href="#i-scan"></use></svg><span>批量配准</span>
      </button>
      <button class="nav-item" :class="{ active: view === 'feedback' }" @click="view = 'feedback'">
        <svg><use href="#i-feedback"></use></svg><span>试用反馈</span>
      </button>
      <button class="nav-item" :class="{ active: view === 'exchange' }" @click="view = 'exchange'">
        <svg><use href="#i-send"></use></svg><span>交换包互联</span>
      </button>

      <div class="nav-spacer"></div>
      <div class="nav-label">本场状态</div>
      <div class="mini-stat"><span>待阅</span><b>{{ Math.max(0, progress.total - progress.marked) }}</b></div>
      <div class="mini-stat"><span>已批</span><b>{{ progress.marked }}</b></div>
      <div class="sidebar-foot"><span class="offline-dot"></span> 内网运行 · 不连公网</div>
    </nav>

    <!-- ============ 主区 ============ -->
    <main class="main-host">
      <div v-if="editor" class="single-host">
        <TemplateEditor
          :source="editorSource ? {
            id: editor.mode === 'new' ? undefined : editorSource.id,
            name: editorSource.name,
            definition: editorSource.definition,
            base_image_path: editorSource.base_image_path,
          } : undefined"
          :derive="editor.mode === 'derive'"
          @saved="onSaved"
          @cancel="editor = null"
        />
      </div>

      <template v-else-if="view === 'marking' && activeExam">
        <MarkingWorkbench ref="workbench" :exam-id="activeExam.id" :exam-name="activeExam.name"
                          @progress="onProgress" @back="view = 'stats'" />
      </template>

      <template v-else-if="view === 'review' && activeExam">
        <MarkingWorkbench :exam-id="activeExam.id" :exam-name="activeExam.name" @progress="onProgress" @back="view = 'marking'" />
      </template>

      <div v-else-if="view === 'answers' && activeExam" class="single-host">
        <AnswerEditor :exam="activeExam" @saved="view = 'marking'" />
      </div>

      <div v-else-if="(view === 'stats' || view === 'publish') && activeExam" class="single-host">
        <StatsPanel :exam-id="activeExam.id" :exam-name="activeExam.name" :initial-tab="view === 'publish' ? 'publish' : 'stats'"
                    @back="view = 'marking'" />
      </div>

      <div v-else-if="view === 'align'" class="single-host">
        <AlignView :templates="templates" @back="view = 'exams'" />
      </div>

      <div v-else-if="view === 'feedback'" class="single-host">
        <FeedbackPanel @back="view = 'exams'" />
      </div>

      <div v-else-if="view === 'exchange'" class="single-host">
        <ExchangePanel />
      </div>

      <div v-else class="single-host">
        <!-- 考试选择 / 模板列表 -->
        <div class="view-card">
          <div class="view-head">
            <h2>考试与模板</h2>
            <span>选择一场考试进入工作台，或先准备模板</span>
          </div>

          <div class="exam-new-box">
            <div class="section-title">新建考试</div>
            <div class="row">
              <label>名称 <input v-model="newExamName" placeholder="如：六年级数学期中" /></label>
              <label>科目 <input v-model="newExamSubject" /></label>
              <label>模板
                <select v-model.number="newExamTemplate">
                  <option v-for="t in templates" :key="t.id" :value="t.id">{{ t.name }} v{{ t.version }}</option>
                </select>
              </label>
              <button class="btn-primary" style="width:auto;padding:9px 18px" @click="addExam">创建</button>
            </div>
            <p v-if="examError" class="error">{{ examError }}</p>
          </div>

          <div class="section-title" style="margin-top:20px">考试列表</div>
          <div v-if="exams.length" class="list">
            <article v-for="e in exams" :key="e.id" class="card exam-card">
              <div class="card-head">
                <div>
                  <h3 style="margin:0;font-size:15px">{{ e.name }} <span class="muted mono">#{{ e.id }}</span></h3>
                  <p class="muted" style="margin:4px 0 0">
                    {{ e.subject }} · 模板 {{ e.template_id }} v{{ e.template_version }} ·
                    <span class="status-badge">{{ e.status }}</span>
                  </p>
                </div>
                <div class="row">
                  <button v-if="STATUS_NEXT[e.status]" class="btn-ghost" @click="advanceExam(e)">
                    推进至 {{ STATUS_NEXT[e.status] }}
                  </button>
                  <button class="btn-ghost" @click="openExam(e, 'answers')">设置标准答案</button>
                  <button class="btn-primary" style="width:auto;padding:8px 16px" @click="openExam(e, 'marking')">进入阅卷</button>
                  <button class="btn-ghost" @click="openExam(e, 'stats')">统计/发布</button>
                </div>
              </div>
            </article>
          </div>
          <p v-else class="muted">暂无考试，先在上方创建一场。</p>

          <div class="section-title" style="margin-top:24px">答题卡模板</div>
          <p v-if="error" class="error">连接失败：{{ error }}</p>
          <div v-if="templates.length" class="list">
            <article v-for="t in templates" :key="t.id" class="card exam-card">
              <div class="card-head">
                <div>
                  <h3 style="margin:0;font-size:15px">{{ t.name }} <span class="muted mono">v{{ t.version }}</span></h3>
                  <p class="muted" style="margin:4px 0 0">ID {{ t.id }} · 基准图 {{ t.base_image_path }} · 区块 {{ blockCount(t) }} 个</p>
                </div>
                <div class="row">
                  <button class="btn-ghost" @click="openEditor('edit', t.id)">编辑</button>
                  <button class="btn-ghost" @click="openEditor('derive', t.id)">复制派生</button>
                  <button class="btn-ghost" @click="showVersions(t.id)">版本历史</button>
                  <button class="btn-ghost" @click="startNew">新建</button>
                </div>
              </div>
              <div v-if="versionsFor === t.id" class="versions">
                <div v-for="v in versions" :key="v.id" class="version-row">
                  <span class="mono">v{{ v.version }}</span><span class="muted">ID {{ v.id }}</span>
                  <span class="muted">{{ v.created_at }}</span>
                </div>
              </div>
            </article>
          </div>
          <p v-else-if="!loading && !error" class="muted">暂无模板，点击「新建」开始。</p>
        </div>
      </div>
    </main>

    <!-- ============ 底部状态条 ============ -->
    <footer class="statusbar">
      <div class="keys">
        <span><kbd>0</kbd>–<kbd>9</kbd> 打分</span>
        <span><kbd>Enter</kbd> 提交下一份</span>
        <span><kbd>J</kbd><kbd>K</kbd> 翻页</span>
        <span><kbd>Esc</kbd> 撤销</span>
        <span><kbd>Shift</kbd>+<kbd>1~4</kbd> 得分点</span>
        <span><kbd>?</kbd> 帮助</span>
      </div>
      <div class="status-right">{{ clock }}</div>
    </footer>
  </div>
</template>

<style scoped>
.exam-new-box { padding: 14px 16px; border: 1px solid var(--line); border-radius: 10px; background: var(--bg-3); }
.exam-new-box label { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--text-3); }
.exam-card h3 { font-weight: 650; }
.versions { margin-top: 12px; border-top: 1px solid var(--line); padding-top: 8px; display: grid; gap: 4px; }
.version-row { display: flex; gap: 16px; font-size: 12px; }
.status-badge { display: inline-block; padding: 1px 8px; border-radius: 999px; background: var(--accent-soft); color: var(--accent); font: 600 11px var(--mono); }
</style>
