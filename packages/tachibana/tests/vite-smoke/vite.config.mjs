import path from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";

const dir = path.dirname(fileURLToPath(import.meta.url));
const pkgRoot = path.resolve(dir, "../..");

export default defineConfig({
  root: dir,
  resolve: {
    alias: {
      "@ilyankin/tachibana": path.join(pkgRoot, "dist/index.js"),
    },
  },
  optimizeDeps: {
    exclude: ["@ilyankin/tachibana"],
  },
  build: {
    outDir: path.join(dir, "dist"),
    emptyOutDir: true,
    target: "es2022",
  },
  worker: {
    format: "es",
  },
});
