import { defineConfig } from "vite";
import { resolve } from "node:path";

// Builds the two benchmark pages as separate bundles so each page loads only its own editor.
// Run from the repository root: npx vite build --config src/spikes/editor-benchmark/vite.bench.config.ts
export default defineConfig({
  root: import.meta.dirname,
  build: {
    outDir: "dist",
    emptyOutDir: true,
    target: "esnext",
    rollupOptions: {
      input: {
        codemirror: resolve(import.meta.dirname, "bench-codemirror.html"),
        monaco: resolve(import.meta.dirname, "bench-monaco.html")
      }
    }
  },
  worker: { format: "es" }
});
