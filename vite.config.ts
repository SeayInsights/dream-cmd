import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  server: {
    port: 5173,
    strictPort: true,
    host: false,
    watch: { ignored: ["**/src-tauri/target/**"] }
  },
  build: {
    target: "esnext"
  },
  test: {
    setupFiles: ["./src/test/setup.ts"]
  }
});
