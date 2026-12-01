import { defineConfig } from "@playwright/test";
import path from "node:path";
import { fileURLToPath } from "node:url";

const frontendRoot = path.dirname(fileURLToPath(import.meta.url));

/**
 * Electron E2E smoke (experimental Playwright Electron API).
 * Run: `npm run test:e2e:electron`
 */
export default defineConfig({
  testDir: path.join(frontendRoot, "e2e/electron"),
  testMatch: "**/*.spec.ts",
  timeout: 180_000,
  expect: { timeout: 30_000 },
  fullyParallel: false,
  workers: 1,
  retries: 0,
  reporter: [
    ["list"],
    [
      "html",
      {
        open: "never",
        outputFolder: path.join(frontendRoot, "playwright-report"),
      },
    ],
  ],
  outputDir: path.join(frontendRoot, "test-results"),
  use: {
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
    video: "off",
  },
});
