#!/usr/bin/env node
/**
 * Regression: desktop and CLI artifacts must not destroy each other.
 * Orders: CLI → Desktop, then Desktop → CLI.
 */
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const frontendRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const repoRoot = path.resolve(frontendRoot, "..");
const cliOut = path.join(repoRoot, "dist/cli/dwhq.mjs");
const desktopOut = path.join(repoRoot, "dist/desktop/index.html");

function run(cmd, args, cwd = frontendRoot) {
  const r = spawnSync(cmd, args, {
    cwd,
    stdio: "inherit",
    shell: process.platform === "win32" || cmd === "npm",
    env: process.env,
  });
  if (r.status !== 0) process.exit(r.status ?? 1);
}

function assertExists(p, label) {
  if (!fs.existsSync(p)) {
    console.error(`FAIL: missing ${label}: ${p}`);
    process.exit(1);
  }
  console.log(`ok ${label}: ${p}`);
}

function stamp(p) {
  const st = fs.statSync(p);
  const head = fs.readFileSync(p).subarray(0, 64).toString("utf8");
  return `${st.size}:${st.mtimeMs}:${head}`;
}

console.log("=== order A: CLI → Desktop ===");
run("npm", ["run", "cli:build"]);
assertExists(cliOut, "cli");
const cliStampA = stamp(cliOut);
run("npm", ["run", "build"], frontendRoot);
assertExists(desktopOut, "desktop");
assertExists(cliOut, "cli after desktop build");
if (stamp(cliOut) !== cliStampA) {
  console.error("FAIL: desktop build mutated dist/cli/dwhq.mjs");
  process.exit(1);
}

console.log("=== order B: Desktop → CLI ===");
const deskStampB = stamp(desktopOut);
run("npm", ["run", "cli:build"]);
assertExists(cliOut, "cli");
assertExists(desktopOut, "desktop after cli build");
if (stamp(desktopOut) !== deskStampB) {
  console.error("FAIL: cli build mutated dist/desktop/");
  process.exit(1);
}

console.log("OK: dist/desktop and dist/cli are independent");
