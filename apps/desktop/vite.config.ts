import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";

export default defineConfig({
  plugins: [vue()],
  server: {
    host: "127.0.0.1",
  },
  build: {
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (id.includes("highlight.js") || id.includes("marked") || id.includes("dompurify")) return "markdown";
          if (id.includes("vue-i18n") || id.includes("@intlify") || id.includes("/src/i18n/")) return "i18n";
        },
      },
    },
  },
});
