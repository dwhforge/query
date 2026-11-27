import { defineConfig } from "@playwright/test";
import path from "node:path";
import { fileURLToPath } from "node:url";

const componentsDir = path.dirname(fileURLToPath(import.meta.url));
const appRoot = path.resolve(componentsDir, "../..");
const frontendRoot = path.resolve(appRoot, "..");

/**
 * MatchingSetView is the live Basic/Advanced composition after Find Matches.
 * Legacy LeftExplorer suites live in MatchingExplorer.playwright.config.ts
 * (explicitly skipped until rewritten for MatchingSetView).
 */
export default defineConfig({
  testDir: componentsDir,
  testMatch: ["MatchingSetView.ui.spec.ts"],
  workers: 1,
  retries: 0,
  reporter: "list",
  outputDir: path.join(appRoot, "test-results/matching-workspace"),
  webServer: {
    cwd: frontendRoot,
    command: `npx vite --config ${path.join(appRoot, "vite.component.config.ts")} --host 127.0.0.1 --port 4181 --strictPort`,
    url: "http://127.0.0.1:4181",
    reuseExistingServer: false,
  },
  use: {
    baseURL: "http://127.0.0.1:4181",
    headless: true,
    launchOptions: {
      ...(process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH
        ? { executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH }
        : {}),
    },
  },
});
