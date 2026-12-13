<script setup lang="ts">
/**
 * 统计副屏（§4.4 双屏：主屏阅卷、副屏统计）。
 * 只读；数据由主屏通过 Tauri event 推送，零轮询。
 */
import { onBeforeUnmount, onMounted, ref } from "vue";
import { listen } from "@tauri-apps/api/event";
import type { Statistics } from "../api";
import ThemeToggle from "./ThemeToggle.vue";

const stats = ref<Statistics | null>(null);
const lastUpdate = ref("");
let unlisten: (() => void) | null = null;

function pct(v: number): string {
  return (v * 100).toFixed(1) + "%";
}

onMounted(async () => {
  unlisten = await listen<Statistics>("quickmark://stats-update", (e) => {
    stats.value = e.payload;
    lastUpdate.value = new Date().toLocaleTimeString("zh-CN");
  });
});
onBeforeUnmount(() => unlisten?.());
</script>

<template>
  <div class="stats-window">
    <header>
      <h2>统计副屏 · 实时</h2>
      <div class="actions">
        <ThemeToggle />
        <span class="muted mono">{{ lastUpdate || "等待主屏推送" }}</span>
      </div>
    </header>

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

      <h3>排名（前 20）</h3>
      <div class="card">
        <table>
          <thead><tr><th>排名</th><th>学号</th><th>姓名</th><th>总分</th></tr></thead>
          <tbody>
            <tr v-for="s in stats.students.slice(0, 20)" :key="s.student_id">
              <td class="mono">{{ s.class_rank }}</td>
              <td class="mono">{{ s.student_no }}</td>
              <td>{{ s.name }}</td>
              <td class="mono">{{ s.total.toFixed(1) }}</td>
            </tr>
          </tbody>
        </table>
      </div>
    </template>
    <p v-else class="muted empty">在阅卷主屏点击「推送到副屏」后，统计将实时显示在这里。</p>
  </div>
</template>

<style scoped>
.stats-window { padding: 20px; }
header { display: flex; justify-content: space-between; align-items: center; }
h2 { font-size: 18px; margin: 0; }
h3 { font-size: 14px; margin: 18px 0 8px; }
.actions { display: flex; gap: 10px; align-items: center; font-size: 12px; }
.cards { display: grid; grid-template-columns: repeat(3, 1fr); gap: 10px; margin: 14px 0; }
.metric { display: flex; flex-direction: column; gap: 4px; }
.metric strong { font-size: 26px; }
.bar-row { display: grid; grid-template-columns: 70px 1fr 55px; gap: 8px; align-items: center; margin: 5px 0; font-size: 12px; }
.bar-track { background: var(--card); border-radius: 4px; height: 10px; overflow: hidden; }
.bar { background: var(--blue); height: 100%; }
table { width: 100%; border-collapse: collapse; font-size: 12px; }
th, td { text-align: left; padding: 6px; border-bottom: 1px solid var(--line); }
th { color: var(--muted); font-weight: 500; }
.empty { margin-top: 40px; text-align: center; }
</style>
