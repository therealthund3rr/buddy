import { defineConfig } from "vite";
// @ts-expect-error type error without @types/node package
import process from "node:process";
const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
export default defineConfig(() => ({
  // The MediaPipe models and wasm are served untouched from assets/models/ (dev) and copied to the
  // root of dist/ (build). They must not go through Vite's JS transform: the worker loads them with
  // importScripts as classic scripts (see src/vision/worker.ts).
  publicDir: "assets/models",

  // Three pages: the mascot window (index.html), the strict-mode overlay (overlay.html) and the settings window (settings.html).
  build: {
    rollupOptions: {
      input: { main: "index.html", overlay: "overlay.html", settings: "settings.html" },
    },
  },

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
}));
