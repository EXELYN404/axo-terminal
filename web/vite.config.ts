import { readFileSync, rmSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

const pkg = JSON.parse(
  readFileSync(fileURLToPath(new URL("./package.json", import.meta.url)), "utf8"),
) as { version: string };

const backend = process.env.AXO_BACKEND ?? "http://127.0.0.1:12000";
const port = Number(process.env.AXO_WEB_PORT ?? 12001);

// The 1024px master icon is only the source for `npm run icons`; the web app
// uses icon-192/icon-512, so keeping the master out of dist saves ~550 KB of APK.
const pruneMasterIcon = {
  name: "prune-master-icon",
  closeBundle() {
    rmSync(fileURLToPath(new URL("./dist/icon.png", import.meta.url)), { force: true });
  },
};

const proxy = {
  "/health": { target: backend, changeOrigin: true },
  "/api": { target: backend, changeOrigin: true },
  "/v1": { target: backend, changeOrigin: true },
} as const;

// WebContainers needs SharedArrayBuffer. Only opt in when an API key is set.
const isolationHeaders = process.env.AXO_WEBCONTAINER_API_KEY
  ? {
      "Cross-Origin-Opener-Policy": "same-origin",
      "Cross-Origin-Embedder-Policy": "require-corp",
    }
  : {};

export default defineConfig({
  plugins: [react(), pruneMasterIcon],
  // The QuickJS runner worker imports a WASM chunk, so it must be an ES module.
  worker: {
    format: "es",
  },
  define: {
    "import.meta.env.VITE_AXO_VERSION": JSON.stringify(pkg.version),
  },
  server: {
    port,
    strictPort: true,
    host: "0.0.0.0",
    allowedHosts: [".prod-runtime.all-hands.dev", "localhost", "127.0.0.1"],
    proxy,
    headers: isolationHeaders,
  },
  preview: {
    port,
    strictPort: true,
    host: "0.0.0.0",
    allowedHosts: [".prod-runtime.all-hands.dev", "localhost", "127.0.0.1"],
    proxy,
    headers: isolationHeaders,
  },
  build: {
    chunkSizeWarningLimit: 700,
    rollupOptions: {
      input: {
        main: fileURLToPath(new URL("./index.html", import.meta.url)),
        overlay: fileURLToPath(new URL("./overlay.html", import.meta.url)),
      },
    },
  },
});
