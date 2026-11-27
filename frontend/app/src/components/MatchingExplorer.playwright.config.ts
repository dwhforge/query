import { defineConfig } from "@playwright/test";
import path from "node:path";
import { fileURLToPath } from "node:url";

const componentsDir = path.dirname(fileURLToPath(import.meta.url));
const appRoot = path.resolve(componentsDir, "../..");
const frontendRoot = path.resolve(appRoot, "..");

/**
 * Legacy LeftExplorer / RelationshipInspector browser suites.
 * Discoverable via `npm run test:component -- MatchingExplorer.playwright.config.ts`.
 * Currently skipped: MatchingWorkspace mounts MatchingSetView once basicRun exists.
 */
export default defineConfig({
  testDir: componentsDir,
  testMatch: ["MatchingWorkspace.ui.spec.ts", "MatchingWorkflow.ui.spec.ts"],
  workers: 1,
  retries: 0,
  reporter: "list",
  outputDir: path.join(appRoot, "test-results/matching-explorer"),
  webServer: {
    cwd: frontendRoot,
    command: `npx vite --config ${path.join(appRoot, "vite.component.config.ts")} --host 127.0.0.1 --port 4182 --strictPort`,
    url: "http://127.0.0.1:4182",
    reuseExistingServer: false,
  },
  use: {
    baseURL: "http://127.0.0.1:4182",
    headless: true,
    launchOptions: {
      ...(process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH
        ? { executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH }
        : {}),
    },
  },
});
