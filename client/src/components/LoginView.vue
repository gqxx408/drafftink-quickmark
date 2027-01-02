<script setup lang="ts">
import { ref } from "vue";
import { login } from "../api";
import ThemeToggle from "./ThemeToggle.vue";

const emit = defineEmits<{ loggedIn: [] }>();

const username = ref("");
const password = ref("");
const busy = ref(false);
const error = ref("");

async function submit() {
  if (!password.value) {
    error.value = "请输入口令";
    return;
  }
  busy.value = true;
  error.value = "";
  try {
    await login({
      username: username.value.trim() || undefined,
      password: password.value,
    });
    password.value = "";
    emit("loggedIn");
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <div class="login-screen">
    <div class="login-top">
      <div class="brand">
        <div class="brand-mark">K</div>
        <div class="brand-text">
          <strong>快阅 <span class="brand-sub">· 无框</span></strong>
          <small>线上阅卷工作台</small>
        </div>
      </div>
      <ThemeToggle />
    </div>

    <form class="login-card card" @submit.prevent="submit">
      <div class="login-icon"><svg><use href="#i-mark" /></svg></div>
      <h1>登录工作台</h1>
      <p class="muted">
        本机口令模式：输入服务端控制台显示的口令即可开始；<br />
        统一身份模式：填写 drafftink-id 用户名与密码。
      </p>

      <label class="field">
        <span>用户名 <small class="muted">（本机口令模式可留空）</small></span>
        <input v-model="username" autocomplete="username" placeholder="teacher" />
      </label>
      <label class="field">
        <span>口令 / 密码</span>
        <input
          v-model="password"
          type="password"
          autocomplete="current-password"
          placeholder="输入登录口令"
          autofocus
        />
      </label>

      <p v-if="error" class="error login-error">{{ error }}</p>
      <button class="btn-primary login-submit" type="submit" :disabled="busy">
        {{ busy ? "登录中…" : "进入工作台" }}
      </button>
      <p class="muted login-foot">口令仅保存在本机客户端会话文件中，不会上传。</p>
    </form>
  </div>
</template>

<style scoped>
.login-screen {
  min-height: 100vh;
  display: flex;
  flex-direction: column;
  background: var(--bg);
}
.login-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 16px 22px;
  border-bottom: 1px solid var(--line);
  background: var(--bg-2);
}
.login-card {
  width: min(420px, calc(100vw - 32px));
  margin: auto;
  padding: 34px 32px;
  text-align: center;
  box-shadow: var(--shadow);
}
.login-icon {
  width: 52px;
  height: 52px;
  margin: 0 auto 14px;
  border-radius: 14px;
  display: grid;
  place-items: center;
  background: var(--accent-soft);
  color: var(--accent);
}
.login-icon svg { width: 26px; height: 26px; }
.login-card h1 { font-size: 20px; margin: 0 0 8px; }
.login-card p { font-size: 12.5px; line-height: 1.7; margin: 0 0 20px; }
.field { display: block; text-align: left; margin-bottom: 14px; font-size: 12px; color: var(--text-2); }
.field span { display: block; margin-bottom: 6px; }
.field input {
  width: 100%;
  padding: 10px 12px;
  border: 1px solid var(--line);
  border-radius: 9px;
  background: var(--bg-3);
  color: var(--text);
  font-size: 14px;
  outline: none;
}
.field input:focus { border-color: var(--accent); }
.login-error { margin: 0 0 12px; font-size: 12.5px; }
.login-submit { width: 100%; padding: 11px 0; }
.login-foot { margin: 14px 0 0 !important; font-size: 11.5px !important; }
</style>
