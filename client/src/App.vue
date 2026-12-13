<script setup lang="ts">
import { onMounted, ref } from "vue";
import {
  fetchTemplate,
  fetchTemplateVersions,
  fetchTemplates,
  type Template,
} from "./api";
import TemplateEditor from "./components/TemplateEditor.vue";
import AlignView from "./components/AlignView.vue";
import MarkingWorkbench from "./components/MarkingWorkbench.vue";
import StatsPanel from "./components/StatsPanel.vue";
import ThemeToggle from "./components/ThemeToggle.vue";
import FeedbackPanel from "./components/FeedbackPanel.vue";
import {
  createExam,
  listExams,
  putAnswers,
  type Exam,
} from "./api";

const templates = ref<Template[]>([]);
const error = ref("");
const loading = ref(false);

// 编辑器状态：null 表示列表页；{ mode, source } 表示编辑器
type EditorState =
  | { mode: "new" }
  | { mode: "edit"; id: number }
  | { mode: "derive"; id: number }
  | null;
const editor = ref<EditorState>(null);
const editorSource = ref<Template | null>(null);
const showAlign = ref(false);

// 阅卷考试选择
const exams = ref<Exam[]>([]);
const showExams = ref(false);
const markingExam = ref<Exam | null>(null);
const statsExam = ref<Exam | null>(null);
const showFeedback = ref(false);
const newExamName = ref("");
const newExamSubject = ref("数学");
const newExamTemplate = ref<number | null>(null);
const examError = ref("");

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
    const created = await createExam({
      name: newExamName.value.trim(),
      subject: newExamSubject.value,
      template_id: newExamTemplate.value!,
      template_version: t?.version ?? 1,
    });
    newExamName.value = "";
    await loadExams();
    exam.value = created;
  } catch (e) {
    examError.value = String(e);
  }
}

const exam = ref<Exam | null>(null);

async function seedAnswers(e: Exam) {
  examError.value = "";
  try {
    const t = await fetchTemplate(e.template_id);
    const def = t.definition as { blocks?: Array<Record<string, unknown>> };
    const answers: Array<{ question_no: number; q_type: string; answer?: string; full_score: number }> = [];
    for (const b of def.blocks ?? []) {
      if (b.type === "objective") {
        const start = Number(b.start ?? 1);
        for (let i = 0; i < Number(b.questions ?? 0); i++) {
          answers.push({ question_no: start + i, q_type: "objective", answer: "A", full_score: 2 });
        }
      } else if (b.type === "subjective") {
        answers.push({ question_no: Number(b.id), q_type: "subjective", full_score: Number(b.full_score ?? 10) });
      }
    }
    await putAnswers(e.id, answers);
    exam.value = e;
  } catch (err) {
    examError.value = String(err);
  }
}

// 版本历史
const versionsFor = ref<number | null>(null);
const versions = ref<Template[]>([]);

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

async function showVersions(id: number) {
  if (versionsFor.value === id) {
    versionsFor.value = null;
    return;
  }
  versions.value = await fetchTemplateVersions(id);
  versionsFor.value = id;
}

onMounted(load);
</script>

<template>
  <main>
    <template v-if="showFeedback">
      <FeedbackPanel @back="showFeedback = false" />
    </template>

    <template v-else-if="statsExam">
      <StatsPanel
        :exam-id="statsExam.id"
        :exam-name="statsExam.name"
        @back="statsExam = null"
      />
    </template>

    <template v-else-if="markingExam">
      <MarkingWorkbench
        :exam-id="markingExam.id"
        :exam-name="markingExam.name"
        @back="markingExam = null"
      />
    </template>

    <template v-else-if="showExams">
      <header>
        <h1>考试与阅卷</h1>
        <div class="actions">
          <ThemeToggle />
          <button class="ghost" @click="showExams = false">返回模板</button>
        </div>
      </header>
      <section class="exam-new card">
        <h2>新建考试</h2>
        <div class="row">
          <label>名称 <input v-model="newExamName" placeholder="如：六年级数学期中" /></label>
          <label>科目 <input v-model="newExamSubject" /></label>
          <label>模板
            <select v-model.number="newExamTemplate">
              <option v-for="t in templates" :key="t.id" :value="t.id">{{ t.name }} v{{ t.version }}</option>
            </select>
          </label>
          <button class="primary" @click="addExam">创建</button>
        </div>
        <p v-if="examError" class="error">{{ examError }}</p>
      </section>
      <p v-if="exam && !markingExam" class="muted">考试 #{{ exam.id }} 已就绪，可写入标准答案或进入阅卷。</p>
      <section v-if="exams.length" class="list">
        <article v-for="e in exams" :key="e.id" class="card">
          <div class="card-head">
            <h2>{{ e.name }} <span class="muted mono">#{{ e.id }}</span></h2>
            <div class="row">
              <button @click="seedAnswers(e)">写入标准答案</button>
              <button class="primary" @click="markingExam = e">进入阅卷</button>
              <button @click="statsExam = e">统计/发布</button>
            </div>
          </div>
          <p class="muted">{{ e.subject }} · 模板 {{ e.template_id }} v{{ e.template_version }} · {{ e.status }}</p>
        </article>
      </section>
      <p v-else class="muted">暂无考试。</p>
    </template>

    <template v-else-if="showAlign">
      <AlignView :templates="templates" @back="showAlign = false" />
    </template>

    <template v-else-if="editor">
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
    </template>

    <template v-else>
      <header>
        <h1>QuickMark · 答题卡模板</h1>
        <div class="actions">
          <button class="primary" @click="showExams = true; loadExams()">考试 / 阅卷</button>
          <button @click="showAlign = true">批量配准</button>
          <button @click="startNew">新建模板</button>
          <button :disabled="loading" @click="load">{{ loading ? "加载中…" : "刷新" }}</button>
          <button @click="showFeedback = true">试用反馈</button>
          <ThemeToggle />
        </div>
      </header>

      <p class="muted">模板一次定义、多场复用；每次保存生成不可变新版本，历史考试可复现（§4.1）。</p>
      <p v-if="error" class="error">连接失败：{{ error }}</p>

      <section v-if="templates.length" class="list">
        <article v-for="t in templates" :key="t.id" class="card">
          <div class="card-head">
            <h2>{{ t.name }} <span class="muted mono">v{{ t.version }}</span></h2>
            <div class="row">
              <button @click="openEditor('edit', t.id)">编辑</button>
              <button @click="openEditor('derive', t.id)">复制派生</button>
              <button class="ghost" @click="showVersions(t.id)">版本历史</button>
            </div>
          </div>
          <p class="muted">ID <span class="mono">{{ t.id }}</span> · 基准图：{{ t.base_image_path }}</p>
          <p class="muted">
            区块 {{ blockCount(t) }} 个
          </p>

          <div v-if="versionsFor === t.id" class="versions">
            <div v-for="v in versions" :key="v.id" class="version-row">
              <span class="mono">v{{ v.version }}</span>
              <span class="muted">ID {{ v.id }}</span>
              <span class="muted">{{ v.created_at }}</span>
            </div>
          </div>
        </article>
      </section>
      <p v-else-if="!loading && !error" class="muted">暂无模板，点击「新建模板」开始。</p>
    </template>
  </main>
</template>

<style scoped>
main { max-width: 1000px; margin: 0 auto; padding: 32px 24px; }
header { display: flex; align-items: center; justify-content: space-between; }
h1 { font-size: 22px; font-weight: 600; margin: 0; }
h2 { font-size: 17px; margin: 0; }
.actions, .row { display: flex; gap: 8px; align-items: center; }
.list { display: grid; gap: 12px; margin-top: 20px; }
.card-head { display: flex; justify-content: space-between; align-items: center; gap: 12px; margin-bottom: 8px; }
.versions { margin-top: 12px; border-top: 1px solid var(--line); padding-top: 8px; display: grid; gap: 4px; }
.version-row { display: flex; gap: 16px; font-size: 12px; }
.error { color: var(--red); }
.ghost { background: transparent; border: 1px solid var(--line); }
.exam-new { margin: 20px 0; }
.exam-new h2 { margin-bottom: 12px; }
.exam-new label { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--muted); }
.exam-new input, .exam-new select { background: var(--input); color: var(--fg); border: 1px solid var(--line); border-radius: 5px; padding: 6px 8px; font: inherit; }
</style>
