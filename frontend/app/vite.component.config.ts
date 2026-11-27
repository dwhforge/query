/**
 * Vite for Playwright component UI specs (no Electron).
 * Always rooted at frontend/app — do not rely on process.cwd().
 */
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import path from "node:path";
import { fileURLToPath } from "node:url";

const appRoot = path.dirname(fileURLToPath(import.meta.url));
const frontendRoot = path.resolve(appRoot, "..");
const repoRoot = path.resolve(frontendRoot, "..");

export default defineConfig({
  plugins: [react(), tailwindcss()],
  root: appRoot,
  resolve: {
    alias: {
      "@dwhforge/app": path.join(appRoot, "src"),
      "@dwhforge/contracts": path.join(
        repoRoot,
        "common/contracts/typescript",
      ),
    },
  },
  server: {
    fs: { allow: [repoRoot] },
  },
  define: {
    "import.meta.env.DWH_E2E": JSON.stringify("0"),
  },
});
