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
    <template v-if="showAlign">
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
          <button class="primary" @click="showAlign = true">批量配准</button>
          <button @click="startNew">新建模板</button>
          <button :disabled="loading" @click="load">{{ loading ? "加载中…" : "刷新" }}</button>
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
.versions { margin-top: 12px; border-top: 1px solid #2e3340; padding-top: 8px; display: grid; gap: 4px; }
.version-row { display: flex; gap: 16px; font-size: 12px; }
.error { color: #ff6b6b; }
.ghost { background: transparent; border: 1px solid #2e3340; }
</style>
