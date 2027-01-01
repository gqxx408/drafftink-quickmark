<script setup lang="ts">
/**
 * P3 作业/答卷交换包面板：收 homework 的 HomeworkPackage，按包阅卷，
 * 展示 ExchangeResultPackage 并发出 grade.updated 事件供质量分回流。
 * 只传 JSON 引用，不复制文件字节到前端。
 */
import { onMounted, ref } from "vue";
import {
  ackExchangeOutbox,
  finalizeExchangePackage,
  getExchangeResult,
  ingestExchangePackage,
  listExchangeOutbox,
} from "../api";

const rawPackage = ref("");
const result = ref<Record<string, unknown> | null>(null);
const outbox = ref<Array<Record<string, unknown>>>([]);
const busy = ref(false);
const error = ref("");
const status = ref("");

function pct(v: unknown): string {
  return typeof v === "number" ? `${(v * 100).toFixed(1)}%` : "—";
}
function num(v: unknown): string {
  return typeof v === "number" ? v.toFixed(3) : "—";
}

async function loadOutbox() {
  try {
    outbox.value = await listExchangeOutbox();
  } catch (e) {
    error.value = String(e);
  }
}

async function ingest() {
  error.value = "";
  status.value = "";
  let payload: Record<string, unknown>;
  try {
    payload = JSON.parse(rawPackage.value) as Record<string, unknown>;
  } catch (e) {
    error.value = `JSON 解析失败：${String(e)}`;
    return;
  }
  busy.value = true;
  try {
    result.value = await ingestExchangePackage(payload);
    status.value = "已收包并按包阅卷";
    await loadOutbox();
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}

async function refreshResult() {
  const id = String(result.value?.packageId ?? "");
  if (!id) return;
  error.value = "";
  try {
    result.value = await getExchangeResult(id);
  } catch (e) {
    error.value = String(e);
  }
}

async function finalize() {
  const id = String(result.value?.packageId ?? "");
  if (!id) return;
  busy.value = true;
  error.value = "";
  try {
    result.value = await finalizeExchangePackage(id);
    status.value = "已汇总并发出 grade.updated 事件（供 examgen 质量分回流）";
    await loadOutbox();
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}

async function copyResult() {
  if (!result.value) return;
  try {
    await navigator.clipboard?.writeText(JSON.stringify(result.value, null, 2));
    status.value = "回传包 JSON 已复制，可粘贴到 homework「回传结果」";
  } catch {
    status.value = "复制失败，请手动选择 JSON";
  }
}

async function ack(eventId: string) {
  error.value = "";
  try {
    await ackExchangeOutbox(eventId);
    await loadOutbox();
  } catch (e) {
    error.value = String(e);
  }
}

onMounted(() => void loadOutbox());
</script>

<template>
  <div class="single-host">
    <div class="card">
      <div class="card-head">
        <h2>作业 / 答卷交换包（P3）</h2>
        <span class="tag">HomeworkPackage → ExchangeResultPackage</span>
      </div>
      <p class="hint">
        粘贴 homework 桌面「产品互联 → 交换包出包」生成的 <code>HomeworkPackage</code> JSON，
        收包后自动建考试、写标准答案、导入名册与作答并计算逐题统计。
        结果包需复制回 homework「回传结果」，<code>grade.updated</code> 由网关轮询回流题库质量分。
      </p>
      <textarea
        v-model="rawPackage"
        rows="8"
        placeholder='{ "schemaVersion": 1, "packageId": "...", ... }'
        style="width:100%;font-family:monospace"
      ></textarea>
      <div class="bar" style="margin-top:10px">
        <button class="btn-primary" style="width:auto" type="button" :disabled="busy" @click="ingest">
          {{ busy ? "收包中…" : "收包阅卷" }}
        </button>
        <button v-if="result" class="btn-ghost" type="button" @click="refreshResult">刷新结果</button>
      </div>
      <p v-if="error" class="error">{{ error }}</p>
      <p v-if="status" class="hint" style="color:var(--accent)">{{ status }}</p>
    </div>

    <div v-if="result" class="card" style="margin-top:14px">
      <div class="card-head">
        <h3>回传结果 · {{ result.packageId }}</h3>
        <div class="bar" style="margin:0">
          <button class="btn-ghost" style="flex:0 0 auto" type="button" @click="copyResult">复制回传包 JSON</button>
          <button class="btn-primary" style="width:auto" type="button" :disabled="busy" @click="finalize">完成阅卷并发出 grade.updated</button>
        </div>
      </div>
      <div class="hint">examId={{ result.examId }} · schoolId={{ result.schoolId }} · 学生 {{ Array.isArray(result.students) ? result.students.length : 0 }} 人</div>
      <table class="tbl" style="margin-top:10px">
        <thead><tr><th>题号</th><th>examgen itemId</th><th class="num">作答人数</th><th class="num">满分数</th><th class="num">得分率</th><th class="num">区分度</th></tr></thead>
        <tbody>
          <tr v-for="q in (result.questionStats as Array<Record<string, unknown>>) ?? []" :key="String(q.questionNo)">
            <td class="num">{{ q.questionNo }}</td>
            <td class="mono">{{ q.itemId ?? '（本地题，不回写质量分）' }}</td>
            <td class="num">{{ q.answeredCount }}</td>
            <td class="num">{{ q.fullCount }}</td>
            <td class="num">{{ pct(q.correctRate) }}</td>
            <td class="num">{{ num(q.discrimination) }}</td>
          </tr>
          <tr v-if="!((result.questionStats as unknown[]) ?? []).length"><td colspan="6" class="empty">暂无逐题统计</td></tr>
        </tbody>
      </table>
      <details style="margin-top:10px">
        <summary class="hint">查看完整回传包 JSON</summary>
        <pre style="max-height:260px;overflow:auto;font-size:11px">{{ JSON.stringify(result, null, 2) }}</pre>
      </details>
    </div>

    <div class="card" style="margin-top:14px">
      <div class="card-head"><h3>grade.updated 事件 Outbox</h3><button class="btn-ghost" style="flex:0 0 auto" type="button" @click="loadOutbox">刷新</button></div>
      <table class="tbl" style="margin-top:8px">
        <thead><tr><th>eventId</th><th>topic</th><th>学校</th><th>时间</th><th>操作</th></tr></thead>
        <tbody>
          <tr v-for="e in outbox" :key="String(e.eventId)">
            <td class="mono">{{ e.eventId }}</td><td>{{ e.topic }}</td><td>{{ e.schoolId }}</td><td class="tiny muted">{{ e.occurredAt }}</td>
            <td><button class="btn-ghost" style="flex:0 0 auto" type="button" @click="ack(String(e.eventId))">确认</button></td>
          </tr>
          <tr v-if="!outbox.length"><td colspan="5" class="empty">暂无待投递事件</td></tr>
        </tbody>
      </table>
    </div>
  </div>
</template>
