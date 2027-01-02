<script setup lang="ts">
/**
 * 统计与发布面板（技术文档 §4.5 / §4.6）
 * - 名册导入 + 答题卡绑定（M4 前置）
 * - PG 窗口函数统计：平均分/得分率/分数段/排名
 * - 一键发布离线查询包（PBKDF2+AES-GCM 单文件 HTML）
 */
import { onMounted, ref } from "vue";
import ThemeToggle from "./ThemeToggle.vue";
import VirtualList from "./VirtualList.vue";
import {
  examStatistics,
  importRoster,
  listPackages,
  listSheets,
  listStudents,
  bindSheets,
  autoBindSheets,
  pickRosterFile,
  readTextFile,
  publishPackage,
  exportQueryPackage,
  openStatsWindow,
  pushStats,
  type Statistics,
} from "../api";

const props = defineProps<{ examId: number; examName: string; initialTab?: "stats" | "bind" | "publish" }>();
const emit = defineEmits<{ back: [] }>();

const stats = ref<Statistics | null>(null);
const students = ref<Array<{ id: number; student_no: string; name: string; class_id: string }>>([]);
const sheets = ref<Array<{ id: number; student_no: string | null; student_name: string | null; total_score: number }>>([]);
const packages = ref<Array<{ id: number; file_name: string; sha256: string }>>([]);
const rosterText = ref("");
const queryCode = ref("");
const lastPackage = ref<{ file_path: string; file_name: string } | null>(null);
const busy = ref(false);
const status = ref("");
const error = ref("");
const tab = ref<"stats" | "bind" | "publish">(props.initialTab ?? "stats");

async function loadStats() {
  error.value = "";
  try {
    stats.value = await examStatistics(props.examId);
  } catch (e) {
    error.value = String(e);
  }
}

async function loadStudents() {
  try {
    students.value = await listStudents();
    sheets.value = await listSheets(props.examId);
  } catch (e) {
    error.value = String(e);
  }
}

async function loadPackages() {
  try {
    packages.value = await listPackages(props.examId);
  } catch (e) {
    error.value = String(e);
  }
}

async function importRosterFile() {
  const p = await pickRosterFile();
  if (!p) return;
  const text = await readTextFile(p);
  rosterText.value = text;
  await doImport();
}

async function doAutoBind() {
  busy.value = true;
  error.value = "";
  try {
    const r = await autoBindSheets(props.examId);
    status.value = `按文件名自动绑定 ${r.bound} 张，未匹配 ${r.unmatched} 张（可在下方手动补全）`;
    await loadStudents();
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}

async function doImport() {
  busy.value = true;
  error.value = "";
  try {
    // 每行：学号,姓名,班级
    const rows = rosterText.value
      .split(/[\r\n]/)
      .map((s) => s.trim())
      .filter(Boolean)
      .map((line) => {
        const [student_no, name, class_id] = line.split(/[,，\t]/).map((s) => s.trim());
        return { student_no, name, class_id: class_id || "default" };
      })
      .filter((r) => r.student_no && r.name);
    if (!rows.length) throw new Error("没有有效的名册行（格式：学号,姓名,班级）");
    const r = (await importRoster(rows)) as { imported: number };
    status.value = `导入 ${r.imported} 名学生`;
    await loadStudents();
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}

async function doBind() {
  busy.value = true;
  error.value = "";
  try {
    // 按答题卡顺序依次绑定学号（表格中每行一个下拉选择）
    const bindings = sheets.value
      .filter((s) => s.student_no)
      .map((s) => ({ sheet_id: s.id, student_no: s.student_no! }));
    if (!bindings.length) throw new Error("请先为答题卡选择学号");
    await bindSheets(props.examId, bindings);
    status.value = `绑定 ${bindings.length} 张答题卡`;
    await loadStudents();
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}

function setStudent(sheet: { student_no: string | null }, no: string) {
  sheet.student_no = no || null;
}

async function doPublish() {
  if (!queryCode.value) {
    error.value = "请设置查询码（与学号分开告知学生）";
    return;
  }
  busy.value = true;
  error.value = "";
  try {
    const r = await publishPackage(props.examId, queryCode.value);
    lastPackage.value = { file_path: r.file_path, file_name: r.file_name };
    status.value = `已生成 ${r.student_count} 人查询包：${r.file_name}（${(r.size_bytes / 1024).toFixed(0)} KB）\nsha256：${r.sha256}\n点击「导出查询包」选择保存位置`;
    // 生成后直接弹原生保存对话框，一键导出到老师指定位置
    await exportCurrentPackage();
    await loadPackages();
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}

/** 原生保存对话框：导出已生成的查询包并打开所在目录 */
async function exportCurrentPackage() {
  if (!lastPackage.value) return;
  try {
    const saved = await exportQueryPackage(lastPackage.value.file_path, lastPackage.value.file_name);
    if (saved) status.value = `已导出到：${saved}`;
  } catch (e) {
    error.value = String(e);
  }
}

function pct(v: number): string {
  return (v * 100).toFixed(1) + "%";
}

/** 双屏：打开副窗口并把当前统计推过去（§4.4） */
async function pushToScreen() {
  error.value = "";
  try {
    await openStatsWindow();
    const fresh = await examStatistics(props.examId);
    stats.value = fresh;
    await pushStats(fresh);
    status.value = "已推送统计到副屏";
  } catch (e) {
    error.value = String(e);
  }
}

onMounted(() => {
  void loadStats();
  void loadStudents();
  void loadPackages();
});
</script>

<template>
  <div class="stats-panel">
    <header>
      <div>
        <h2>{{ props.examName }} · 统计与发布</h2>
        <p class="muted mono">exam #{{ props.examId }}</p>
      </div>
      <div class="actions">
        <button @click="pushToScreen">推送到副屏</button>
        <ThemeToggle />
        <button class="ghost" @click="emit('back')">返回</button>
      </div>
    </header>

    <div class="tabs">
      <button :class="{ active: tab === 'stats' }" @click="tab = 'stats'">统计</button>
      <button :class="{ active: tab === 'bind' }" @click="tab = 'bind'; loadStudents()">名册与绑定</button>
      <button :class="{ active: tab === 'publish' }" @click="tab = 'publish'; loadPackages()">发布查询包</button>
    </div>

    <p v-if="error" class="error">{{ error }}</p>
    <pre v-if="status" class="status">{{ status }}</pre>

    <!-- 统计 -->
    <template v-if="tab === 'stats'">
      <button :disabled="busy" @click="loadStats">刷新统计</button>
      <template v-if="stats">
        <div class="cards">
          <div class="card metric"><span class="muted">参考人数</span><strong>{{ stats.student_count }}</strong></div>
          <div class="card metric"><span class="muted">班级平均</span><strong>{{ stats.class_avg.toFixed(1) }}</strong></div>
          <div class="card metric"><span class="muted">最高 / 最低</span><strong>{{ stats.max_total.toFixed(0) }} / {{ stats.min_total.toFixed(0) }}</strong></div>
        </div>

        <h3>分数段分布</h3>
        <div class="card">
          <div v-for="b in stats.distribution" :key="b.bucket" class="bar-row">
            <span class="mono bar-label">{{ b.bucket }}</span>
            <div class="bar-track"><div class="bar" :style="{ width: (b.count / stats.student_count * 100) + '%' }"></div></div>
            <span class="mono">{{ b.count }}</span>
          </div>
        </div>

        <h3>题目得分率</h3>
        <div class="card">
          <div v-for="q in stats.questions" :key="q.question_no" class="bar-row">
            <span class="mono bar-label">Q{{ q.question_no }}</span>
            <div class="bar-track"><div class="bar" :style="{ width: pct(q.rate) }"></div></div>
            <span class="mono">{{ pct(q.rate) }}</span>
          </div>
        </div>

        <h3>学生排名（窗口函数 RANK · 虚拟滚动）</h3>
        <div class="card">
          <div class="rank-head">
            <span>排名</span><span>学号</span><span>姓名</span><span>总分</span><span>超过</span>
          </div>
          <VirtualList
            :items="stats.students"
            :item-height="34"
            :height="Math.min(360, stats.students.length * 34 + 2)"
            key-field="student_id"
          >
            <template #default="{ item }">
              <div class="rank-row">
                <span class="mono">{{ item.class_rank }}</span>
                <span class="mono">{{ item.student_no }}</span>
                <span>{{ item.name }}</span>
                <span class="mono">{{ item.total.toFixed(1) }}</span>
                <span class="mono">{{ pct(item.percentile) }}</span>
              </div>
            </template>
          </VirtualList>
          <p class="muted" style="font-size:12px;margin-top:6px">
            共 {{ stats.students.length }} 人 · 仅渲染视口内行（§5.3 规模 ≤2000）
          </p>
        </div>
      </template>
    </template>

    <!-- 名册与绑定 -->
    <template v-else-if="tab === 'bind'">
      <h3>导入名册</h3>
      <p class="muted">每行一条：学号,姓名,班级（逗号可用中文逗号或 Tab）</p>
      <textarea v-model="rosterText" rows="5" placeholder="202601001,张三,六(1)班" />
      <div class="row" style="margin-top:8px">
        <button :disabled="busy" @click="doImport">导入名册</button>
        <button class="btn-ghost" :disabled="busy" @click="importRosterFile">选择 CSV 文件</button>
      </div>

      <h3>答题卡绑定</h3>
      <p class="muted">优先按扫描文件名中的学号自动绑定（不覆盖手动绑定）；也可在下方逐张选择。</p>
      <button class="btn-primary" style="width:auto;padding:8px 16px;margin-bottom:10px" :disabled="busy" @click="doAutoBind">
        按文件名自动绑定
      </button>
      <div class="card">
        <div v-for="s in sheets" :key="s.id" class="bind-row">
          <span class="mono">sheet #{{ s.id }}</span>
          <span class="muted">{{ s.total_score.toFixed(1) }} 分</span>
          <select :value="s.student_no || ''" @change="setStudent(s, ($event.target as HTMLSelectElement).value)">
            <option value="">— 未绑定 —</option>
            <option v-for="st in students" :key="st.id" :value="st.student_no">{{ st.student_no }} {{ st.name }}</option>
          </select>
        </div>
        <p v-if="!sheets.length" class="muted">暂无答题卡。</p>
      </div>
      <button class="primary" :disabled="busy" @click="doBind">保存绑定</button>
    </template>

    <!-- 发布 -->
    <template v-else>
      <h3>发布离线查询包</h3>
      <p class="muted">全班数据按学号+查询码派生密钥（PBKDF2）后 AES-GCM 加密，渲染为单文件 HTML；零网络请求，发班级群即可查分。</p>
      <label>查询码 <input v-model="queryCode" type="password" placeholder="如：班级统一码，与学号分开告知" /></label>
      <div class="row" style="margin-top:10px">
        <button class="btn-primary" style="width:auto;padding:9px 18px" :disabled="busy" @click="doPublish">
          {{ busy ? "生成中…" : "生成并导出查询包" }}
        </button>
        <button v-if="lastPackage" class="btn-ghost" style="flex:none" :disabled="busy" @click="exportCurrentPackage">
          重新导出
        </button>
      </div>

      <h3>发布记录</h3>
      <div v-for="p in packages" :key="p.id" class="card pkg">
        <span class="mono">#{{ p.id }} {{ p.file_name }}</span>
        <span class="muted mono">sha256 {{ p.sha256.slice(0, 16) }}…</span>
      </div>
      <p v-if="!packages.length" class="muted">尚未发布。</p>
      <p class="note">安全边界：单文件内含全班加密数据，仅防随手翻看/误传泄露，不抗专业破解。查询码与文件分开保存，不外传。</p>
    </template>
  </div>
</template>

<style scoped>
header { display: flex; justify-content: space-between; align-items: flex-start; }
h2 { font-size: 20px; margin: 0; }
h3 { font-size: 15px; margin: 22px 0 10px; }
.tabs { display: flex; gap: 8px; margin: 16px 0; }
.tabs .active { background: var(--blue); }
.cards { display: grid; grid-template-columns: repeat(3, 1fr); gap: 12px; margin: 16px 0; }
.metric { display: flex; flex-direction: column; gap: 4px; }
.metric strong { font-size: 28px; }
.bar-row { display: grid; grid-template-columns: 80px 1fr 60px; gap: 10px; align-items: center; margin: 6px 0; font-size: 13px; }
.bar-track { background: var(--card); border-radius: 4px; height: 12px; overflow: hidden; }
.bar { background: var(--blue); height: 100%; }
table { width: 100%; border-collapse: collapse; font-size: 13px; }
th, td { text-align: left; padding: 7px 8px; border-bottom: 1px solid var(--line); }
th { color: var(--muted); font-weight: 500; }
.bind-row { display: grid; grid-template-columns: 100px 80px 1fr; gap: 10px; align-items: center; margin: 6px 0; font-size: 13px; }
.rank-head, .rank-row { display: grid; grid-template-columns: 60px 1.4fr 1fr 80px 80px; gap: 8px; align-items: center; padding: 0 8px; font-size: 13px; }
.rank-head { color: var(--muted); font-size: 12px; height: 28px; border-bottom: 1px solid var(--line); }
.rank-row { height: 100%; border-bottom: 1px solid var(--line); }
select, textarea, input { background: var(--input); color: var(--fg); border: 1px solid var(--line); border-radius: 5px; padding: 7px 9px; font: inherit; width: 100%; }
label { display: block; font-size: 12px; color: var(--muted); margin: 10px 0; }
.pkg { display: flex; justify-content: space-between; gap: 12px; font-size: 13px; }
.status { color: var(--green); white-space: pre-wrap; font-size: 12px; }
.note { color: var(--muted); font-size: 12px; border-top: 1px solid var(--line); padding-top: 12px; margin-top: 20px; }
.error { color: var(--red); }
.ghost { background: transparent; border: 1px solid var(--line); }
@media (max-width: 700px) { .cards { grid-template-columns: 1fr; } }
</style>
