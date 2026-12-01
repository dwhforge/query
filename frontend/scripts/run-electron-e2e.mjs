#!/usr/bin/env node
/**
 * Always rebuild host + E2E UI (DWH_E2E=1), then run Playwright Electron smoke.
 */
import "./build-desktop-host-runtime.mjs";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const scriptsDir = path.dirname(fileURLToPath(import.meta.url));
const frontendRoot = path.resolve(scriptsDir, "..");
const repoRoot = path.resolve(frontendRoot, "..");
const backendRoot = path.join(repoRoot, "backend");
const hostName = process.platform === "win32" ? "dwh-host.exe" : "dwh-host";
const hostBin = path.join(repoRoot, "target/release", hostName);
const portableHost = path.join(repoRoot, hostName);

function run(cmd, args, opts = {}) {
  const r = spawnSync(cmd, args, {
    cwd: opts.cwd ?? repoRoot,
    stdio: "inherit",
    shell: process.platform === "win32",
    ...opts,
  });
  if (r.status !== 0) process.exit(r.status ?? 1);
}

if (process.env.DWH_E2E_SKIP_HOST_BUILD === "1") {
  console.log("skipping host build (DWH_E2E_SKIP_HOST_BUILD=1)");
} else {
  console.log("building dwh-host (release)…");
  run("cargo", ["build", "-p", "dwh-host", "--release"], { cwd: backendRoot });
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

const indexHtml = path.join(repoRoot, "dist/desktop/index.html");
if (process.env.DWH_E2E_SKIP_UI_BUILD === "1" && fs.existsSync(indexHtml)) {
  console.log("skipping UI build (DWH_E2E_SKIP_UI_BUILD=1)");
} else {
  console.log("building UI (dist/desktop/) with DWH_E2E=1…");
  run("npm", ["run", "build"], {
    cwd: repoRoot,
    shell: true,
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
  path.join(frontendRoot, "playwright.config.ts"),
];
const forward = process.argv.slice(2).filter(
  (a) => a !== "--headed" && a !== "--debug",
);
for (const a of process.argv.slice(2)) {
  if (a === "--headed" || a === "--debug") pwArgs.push(a);
}
pwArgs.push(...forward);

run("npx", pwArgs, {
  // `frontend/` cwd: specs and helpers resolve fixtures relative to this tree.
  // Nested Playwright under frontend/node_modules must stay absent (use root).
  cwd: frontendRoot,
  shell: true,
  env: { ...process.env, DWH_E2E: "1" },
});
