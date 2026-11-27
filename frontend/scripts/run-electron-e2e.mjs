#!/usr/bin/env node
/**
 * Always rebuild host + E2E UI (DWH_E2E=1), then run Playwright Electron smoke.
 * Playwright's Electron API is experimental — pin @playwright/test carefully.
 *
 * Opt-outs (local only):
 *   DWH_E2E_SKIP_HOST_BUILD=1 — skip cargo (stale host risk)
 *   DWH_E2E_SKIP_UI_BUILD=1   — reuse dist/ if present
 */
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const scriptsDir = path.dirname(fileURLToPath(import.meta.url));
const frontendRoot = path.resolve(scriptsDir, "..");
const repoRoot = path.resolve(frontendRoot, "..");
const hostName = process.platform === "win32" ? "dwh-host.exe" : "dwh-host";
const hostBin = path.join(repoRoot, "target/release", hostName);
const portableHost = path.join(repoRoot, hostName);

function run(cmd, args, opts = {}) {
  const r = spawnSync(cmd, args, {
    cwd: opts.cwd ?? repoRoot,
    stdio: "inherit",
    // Keep shell for npm on Windows only; Linux shell re-parses args and breaks --grep.
    shell: process.platform === "win32",
    ...opts,
  });
  if (r.status !== 0) process.exit(r.status ?? 1);
}

if (process.env.DWH_E2E_SKIP_HOST_BUILD === "1") {
  console.log("skipping host build (DWH_E2E_SKIP_HOST_BUILD=1)");
} else {
  console.log("building dwh-host (release)…");
  run("cargo", [
    "build",
    "--manifest-path",
    "backend/Cargo.toml",
    "-p",
    "dwh-host",
    "--release",
  ]);
}

const chosen = fs.existsSync(portableHost)
  ? { path: portableHost, via: "portable-beside-app" }
  : { path: hostBin, via: "target/release" };
console.log(`e2e host binary: ${chosen.path} (${chosen.via})`);
if (!fs.existsSync(chosen.path)) {
  console.error(`dwh-host missing at ${chosen.path}`);
  process.exit(1);
}
if (chosen.via === "portable-beside-app") {
  console.warn(
    "WARNING: portable dwh-host beside the app takes precedence over target/release.",
  );
}

const indexHtml = path.join(repoRoot, "dist/index.html");
if (process.env.DWH_E2E_SKIP_UI_BUILD === "1" && fs.existsSync(indexHtml)) {
  console.log("skipping UI build (DWH_E2E_SKIP_UI_BUILD=1)");
} else {
  // E2E UI: electron asset base + test hooks (not the same as a production pack).
  console.log("building UI (dist/) with DWH_E2E=1…");
  run("npm", ["run", "build"], {
    cwd: frontendRoot,
    env: {
      ...process.env,
      DWH_ELECTRON_BUILD: "1",
      DWH_E2E: "1",
    },
  });
}

const pwArgs = [
  "playwright",
  "test",
  "-c",
  path.join(repoRoot, "playwright.config.ts"),
];
for (const a of process.argv.slice(2)) {
  if (a === "--headed" || a === "--debug") pwArgs.push(a);
}
const forward = process.argv.slice(2).filter(
  (a) => a !== "--headed" && a !== "--debug",
);
pwArgs.push(...forward);

const pwEnv = {
  ...process.env,
  DWH_E2E: "1",
  // Specs live under repo-root e2e/; resolve @playwright/test from the frontend workspace.
  NODE_PATH: [
    path.join(frontendRoot, "node_modules"),
    process.env.NODE_PATH,
  ]
    .filter(Boolean)
    .join(path.delimiter),
};
run("npx", pwArgs, { cwd: repoRoot, env: pwEnv });
