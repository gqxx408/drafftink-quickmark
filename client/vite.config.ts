import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";

export default defineConfig({
  plugins: [vue()],
  // Tauri 固定端口，避免 devUrl 漂移
  server: { port: 1420, strictPort: true },
  build: { outDir: "dist" },
});
