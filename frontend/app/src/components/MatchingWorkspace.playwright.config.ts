import { defineConfig } from "@playwright/test";
import path from "node:path";
import { fileURLToPath } from "node:url";

const componentsDir = path.dirname(fileURLToPath(import.meta.url));
const appRoot = path.resolve(componentsDir, "../..");
const frontendRoot = path.resolve(appRoot, "..");

/** MatchingSetView-era workspace + workflow contracts (included in default gate). */
export default defineConfig({
  testDir: componentsDir,
  testMatch: [
    "MatchingSetView.ui.spec.ts",
    "MatchingWorkspace.ui.spec.ts",
    "MatchingWorkflow.ui.spec.ts",
  ],
  workers: 1,
  retries: 0,
  timeout: 30_000,
  reporter: "list",
  outputDir: path.join(appRoot, "test-results/matching-workspace"),
  webServer: {
    cwd: frontendRoot,
    command: `npx vite --config ${path.join(appRoot, "vite.component.config.ts")} --host 127.0.0.1 --port 4181 --strictPort`,
    url: "http://127.0.0.1:4181",
    reuseExistingServer: !process.env.CI,
  },
  use: {
    baseURL: "http://127.0.0.1:4181",
    headless: true,
    actionTimeout: 10_000,
    timeout: 30_000,
    launchOptions: {
      ...(process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH
        ? { executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH }
        : {}),
    },
  },
});
