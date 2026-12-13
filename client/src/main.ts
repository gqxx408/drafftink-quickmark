import { createApp } from "vue";
import App from "./App.vue";
import StatsWindow from "./components/StatsWindow.vue";
import "./style.css";
import "./theme"; // 启动时应用已保存的主题，避免闪白

// 双屏（§4.4）：stats 副窗口只挂载只读统计视图；主窗口挂载完整工作台
const isStatsWindow = new URLSearchParams(window.location.search).get("window") === "stats";
createApp(isStatsWindow ? StatsWindow : App).mount("#app");
