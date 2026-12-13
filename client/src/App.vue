<script setup lang="ts">
import { onMounted, ref } from "vue";
import { fetchTemplates, type Template } from "./api";

const templates = ref<Template[]>([]);
const error = ref("");
const loading = ref(false);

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

onMounted(load);
</script>

<template>
  <main>
    <header>
      <h1>QuickMark · 答题卡模板</h1>
      <button :disabled="loading" @click="load">{{ loading ? "加载中…" : "刷新" }}</button>
    </header>

    <p class="muted">
      M0 验收：客户端经 Tauri command 调用内网 API 取回模板数据（技术文档 §11）。
    </p>
    <p v-if="error" class="error">连接失败：{{ error }}</p>

    <section v-if="templates.length" class="list">
      <article v-for="t in templates" :key="t.id" class="card">
        <h2>{{ t.name }}</h2>
        <p class="muted">
          版本 <span class="mono">v{{ t.version }}</span> ·
          ID <span class="mono">{{ t.id }}</span>
        </p>
        <p class="muted">基准图：{{ t.base_image_path }}</p>
      </article>
    </section>
    <p v-else-if="!loading && !error" class="muted">暂无模板。</p>
  </main>
</template>

<style scoped>
main { max-width: 840px; margin: 0 auto; padding: 32px 24px; }
header { display: flex; align-items: center; justify-content: space-between; }
h1 { font-size: 22px; font-weight: 600; }
h2 { font-size: 17px; margin: 0 0 8px; }
.list { display: grid; gap: 12px; margin-top: 20px; }
.error { color: #ff6b6b; }
</style>
