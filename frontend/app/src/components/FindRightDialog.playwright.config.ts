import { defineConfig } from "@playwright/test";
import path from "node:path";
import { fileURLToPath } from "node:url";

const componentsDir = path.dirname(fileURLToPath(import.meta.url));
const appRoot = path.resolve(componentsDir, "../..");
const frontendRoot = path.resolve(appRoot, "..");

/** Standalone frontend component gate; deliberately does not launch a host. */
export default defineConfig({
  testDir: componentsDir,
  testMatch: "FindRightDialog.ui.spec.ts",
  workers: 1,
  retries: 0,
  reporter: "list",
  outputDir: path.join(appRoot, "test-results/suggest-right"),
  webServer: {
    cwd: frontendRoot,
    command: `npx vite --config ${path.join(appRoot, "vite.component.config.ts")} --host 127.0.0.1 --port 4178 --strictPort`,
    url: "http://127.0.0.1:4178",
    reuseExistingServer: false,
  },
  use: {
    baseURL: "http://127.0.0.1:4178",
    headless: true,
    launchOptions: {
      ...(process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH
        ? { executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH }
        : {}),
    },
  },
});
