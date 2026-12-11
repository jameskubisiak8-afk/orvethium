import { defineConfig } from "vite";
export default defineConfig({
  base: "./",
  build: { license: { fileName: "THIRD-PARTY-LICENSES.md" } },
  server: { proxy: { "/api": "http://127.0.0.1:18731" } },
  preview: { proxy: { "/api": "http://127.0.0.1:18731" } },
});
