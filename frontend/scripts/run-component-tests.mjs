#!/usr/bin/env node
/**
 * Run all shared React component Playwright suites from a fixed app root
 * (no Electron, cwd-independent discovery).
 *
 * Default gate includes MatchingWorkspace + MatchingWorkflow (MatchingSetView).
 * There is no “success by skipping” path for those suites.
 */
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const scriptsDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(scriptsDir, "..", "..");
const appRoot = path.join(repoRoot, "packages/ui");
const componentsDir = path.join(appRoot, "src/components");

const suites = [
  "FindRightDialog.playwright.config.ts",
  "MatchingWorkspace.playwright.config.ts",
  "JoinLensCandidates.playwright.config.ts",
];

for (const name of suites) {
  const cfg = path.join(componentsDir, name);
  if (!fs.existsSync(cfg)) {
    console.error(`Missing component suite config: ${cfg}`);
    process.exit(1);
  }
}

function run(cfg) {
  console.log(`\n=== component suite: ${path.basename(cfg)} ===`);
  const r = spawnSync(
    "npx",
    ["playwright", "test", "-c", cfg],
    {
      // Repo root: Playwright resolves workspace @playwright/test once.
      // `frontend/` as cwd can load a second copy and reject test() registration.
      cwd: repoRoot,
      stdio: "inherit",
      shell: process.platform === "win32",
      env: process.env,
    },
  );
  if (r.status !== 0) process.exit(r.status ?? 1);
}

const forward = process.argv.slice(2);
if (forward.length > 0) {
  for (const arg of forward) {
    const cfg = path.isAbsolute(arg)
      ? arg
      : path.join(componentsDir, path.basename(arg));
    run(cfg);
  }
} else {
  for (const name of suites) {
    run(path.join(componentsDir, name));
  }
}

console.log("\nOK: all component Playwright suites passed");
