<script setup lang="ts">
/** 主题切换按钮（M5 / §9）：点击在暗色/亮色间切换 */
import { theme, toggleTheme } from "../theme";
</script>

<template>
  <button
    class="theme-toggle"
    :title="theme === 'dark' ? '切换到亮色模式' : '切换到暗色模式'"
    :aria-label="theme === 'dark' ? '切换到亮色模式' : '切换到暗色模式'"
    @click="toggleTheme"
  >
    {{ theme === "dark" ? "☀ 亮色" : "☾ 暗色" }}
  </button>
</template>
