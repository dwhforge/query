import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import path from "node:path";
import { fileURLToPath } from "node:url";
// @ts-expect-error type error without @types/node package
import process from "node:process";

const host = process.env.VITE_DEV_HOST;
const electron = process.env.DWH_ELECTRON === "1";
const desktopRoot = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(desktopRoot, "../..");

export default defineConfig(() => ({
  plugins: [react(), tailwindcss()],
  // Relative asset URLs for Electron file:// / asar load.
  base: electron || process.env.DWH_ELECTRON_BUILD === "1" ? "./" : "/",
  root: desktopRoot,
  build: {
    // Independent of dist/cli/ (ADR-0054 acceptance).
    outDir: path.join(repoRoot, "dist/desktop"),
    emptyOutDir: true,
  },
  resolve: {
    alias: {
      "@dwhforge/ui": path.resolve(repoRoot, "packages/ui/src"),
      "@dwhforge/application": path.resolve(repoRoot, "packages/application/src"),
      "@dwhforge/contracts": path.resolve(repoRoot, "packages/contracts"),
    },
  },
  // Test / capture builds share renderer fixture hooks (not production packs).
  // DWH_CAPTURE=1 → website shot workflow; DWH_E2E=1 → Playwright smoke.
  define: {
    "import.meta.env.DWH_E2E": JSON.stringify(
      process.env.DWH_E2E === "1" || process.env.DWH_CAPTURE === "1"
        ? "1"
        : (process.env.DWH_E2E ?? ""),
    ),
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    fs: {
      allow: [repoRoot],
    },
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      ignored: [
        "**/electron/**",
        "**/target/**",
        "**/dbt-venv/**",
        "**/extensions/**",
        "**/third_party/**",
        "**/.git/**",
      ],
    },
  },
}));
