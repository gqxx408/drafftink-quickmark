<script setup lang="ts">
/**
 * 老师试用反馈（M5）：记录试用中的问题和建议到本地，可导出 JSON 供汇总。
 * 不联网、不上传（内网离线工具）。
 */
import { onMounted, ref } from "vue";
import ThemeToggle from "./ThemeToggle.vue";

interface Feedback {
  at: string;
  module: string;
  severity: string;
  content: string;
}

const KEY = "quickmark.feedback";
const items = ref<Feedback[]>([]);
const module = ref("阅卷工作台");
const severity = ref("一般");
const content = ref("");
const status = ref("");
const emit = defineEmits<{ back: [] }>();

const modules = ["模板编辑", "批量配准", "选择题复核", "主观题阅卷", "统计与发布", "双屏/主题", "其他"];

function load() {
  try {
    items.value = JSON.parse(localStorage.getItem(KEY) || "[]");
  } catch {
    items.value = [];
  }
}

function save() {
  try {
    localStorage.setItem(KEY, JSON.stringify(items.value));
  } catch {
    status.value = "本地存储不可用，反馈仅在本次会话有效";
  }
}

function add() {
  if (!content.value.trim()) {
    status.value = "请填写反馈内容";
    return;
  }
  items.value.unshift({
    at: new Date().toLocaleString("zh-CN"),
    module: module.value,
    severity: severity.value,
    content: content.value.trim(),
  });
  content.value = "";
  status.value = "已记录（仅存本机）";
  save();
}

function remove(index: number) {
  items.value.splice(index, 1);
  save();
}

function exportAll() {
  const blob = new Blob([JSON.stringify(items.value, null, 2)], { type: "application/json" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = `quickmark-反馈-${new Date().toISOString().slice(0, 10)}.json`;
  a.click();
  URL.revokeObjectURL(url);
}

onMounted(load);
</script>

<template>
  <div class="feedback">
    <header>
      <h2>试用反馈（本地记录）</h2>
      <div class="actions">
        <ThemeToggle />
        <button class="ghost" @click="emit('back')">返回</button>
      </div>
    </header>
    <p class="muted">记录试用中遇到的问题与建议。仅保存在本机浏览器，可导出 JSON 汇总；工具不联网上传。</p>

    <div class="form card">
      <label>模块
        <select v-model="module"><option v-for="m in modules" :key="m" :value="m">{{ m }}</option></select>
      </label>
      <label>程度
        <select v-model="severity">
          <option>一般</option><option>影响使用</option><option>阻断</option><option>建议</option>
        </select>
      </label>
      <label class="grow">内容
        <textarea v-model="content" rows="3" placeholder="描述现象、复现步骤、期望行为…" />
      </label>
      <button class="primary" @click="add">记录反馈</button>
    </div>
    <p v-if="status" class="status">{{ status }}</p>

    <div class="list-head">
      <h3>已记录 {{ items.length }} 条</h3>
      <button v-if="items.length" @click="exportAll">导出 JSON</button>
    </div>
    <div v-for="(f, i) in items" :key="i" class="card item">
      <div class="item-top">
        <span class="tag">{{ f.module }}</span>
        <span class="tag" :class="{ urgent: f.severity === '阻断' }">{{ f.severity }}</span>
        <span class="muted mono time">{{ f.at }}</span>
        <button class="ghost" @click="remove(i)">删除</button>
      </div>
      <p>{{ f.content }}</p>
    </div>
    <p v-if="!items.length" class="muted">暂无反馈记录。</p>
  </div>
</template>

<style scoped>
header { display: flex; justify-content: space-between; align-items: center; }
h2 { font-size: 20px; margin: 0; }
h3 { font-size: 15px; margin: 0; }
.actions { display: flex; gap: 8px; align-items: center; }
.form { display: grid; grid-template-columns: 160px 120px 1fr auto; gap: 10px; align-items: end; margin: 16px 0; }
.grow { min-width: 200px; }
label { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--muted); }
select, textarea { background: var(--input); color: var(--fg); border: 1px solid var(--line); border-radius: 5px; padding: 6px 8px; font: inherit; }
.list-head { display: flex; justify-content: space-between; align-items: center; margin: 20px 0 10px; }
.item { margin-bottom: 8px; }
.item-top { display: flex; gap: 8px; align-items: center; font-size: 12px; }
.tag { background: var(--card); border: 1px solid var(--line); border-radius: 4px; padding: 2px 7px; }
.tag.urgent { color: var(--red); border-color: var(--red); }
.time { margin-left: auto; }
.item p { margin: 8px 0 0; }
.status { color: var(--green); font-size: 13px; }
.ghost { background: transparent; border: 1px solid var(--line); }
@media (max-width: 800px) { .form { grid-template-columns: 1fr; } }
</style>
