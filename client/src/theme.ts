/**
 * 主题状态（M5）：暗色/亮色切换 + localStorage 持久化（§9 暗色模式必备）
 */
import { ref, watch } from "vue";

export type Theme = "dark" | "light";
const KEY = "quickmark.theme";

function initial(): Theme {
  try {
    return localStorage.getItem(KEY) === "light" ? "light" : "dark";
  } catch {
    return "dark";
  }
}

export const theme = ref<Theme>(initial());

function apply(t: Theme) {
  document.documentElement.setAttribute("data-theme", t);
}
apply(theme.value);

watch(theme, (t) => {
  apply(t);
  try {
    localStorage.setItem(KEY, t);
  } catch {
    /* 隐私模式下 localStorage 不可用，忽略 */
  }
});

export function toggleTheme() {
  theme.value = theme.value === "dark" ? "light" : "dark";
}
