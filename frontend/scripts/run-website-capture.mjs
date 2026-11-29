#!/usr/bin/env node
/**
 * Build a capture-mode UI + host, then shoot website feature PNGs.
 *
 *   npm run capture:website
 *   npm run capture:website -- --only join-lens
 */
import "./build-desktop-host-runtime.mjs";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import captureConfig from "../../website/capture.config.mjs";

const scriptsDir = path.dirname(fileURLToPath(import.meta.url));
const frontendRoot = path.resolve(scriptsDir, "..");
const repoRoot = path.resolve(frontendRoot, "..");
const backendRoot = path.join(repoRoot, "backend");

function run(cmd, args, opts = {}) {
  const r = spawnSync(cmd, args, {
    cwd: opts.cwd ?? repoRoot,
    stdio: "inherit",
    shell: process.platform === "win32" || cmd === "npm" || cmd === "npx",
    ...opts,
  });
  if (r.status !== 0) process.exit(r.status ?? 1);
}

const hostName = process.platform === "win32" ? "dwh-host.exe" : "dwh-host";
const hostBin = path.join(repoRoot, "target/release", hostName);

if (process.env.DWH_CAPTURE_SKIP_HOST_BUILD === "1") {
  console.log("skipping host build (DWH_CAPTURE_SKIP_HOST_BUILD=1)");
} else {
  console.log("building dwh-host (release)…");
  run("cargo", ["build", "-p", "dwh-host", "--release"], { cwd: backendRoot });
}
if (!fs.existsSync(hostBin)) {
  console.error(`dwh-host missing at ${hostBin}`);
  process.exit(1);
}
console.log(`capture host binary: ${hostBin}`);

const indexHtml = path.join(repoRoot, "dist/desktop/index.html");
if (
  process.env.DWH_CAPTURE_SKIP_UI_BUILD === "1" &&
  fs.existsSync(indexHtml)
) {
  console.log("skipping UI build (DWH_CAPTURE_SKIP_UI_BUILD=1)");
} else {
  console.log("building UI (dist/desktop/) with DWH_CAPTURE=1…");
  run("npm", ["run", "build"], {
    cwd: repoRoot,
    env: {
      ...process.env,
      DWH_ELECTRON_BUILD: "1",
      DWH_CAPTURE: "1",
      DWH_E2E: "1",
    },
  });
}

const enabled = captureConfig.shots.filter((s) => s.enabled).map((s) => s.id);
const disabled = captureConfig.shots.filter((s) => !s.enabled);
console.log(`capture shots (enabled): ${enabled.join(", ") || "(none)"}`);
for (const s of disabled) {
  console.log(`  skip ${s.id}: ${s.note || "disabled in website/capture.config.mjs"}`);
}

const forward = process.argv.slice(2);
run("node", [path.join(scriptsDir, "capture-website-shots.mjs"), ...forward], {
  cwd: frontendRoot,
  env: {
    ...process.env,
    ELECTRON_DISABLE_SANDBOX: "1",
    DWH_E2E_SKIP_HOST_BUILD: "1",
    DWH_CAPTURE: "1",
  },
});
