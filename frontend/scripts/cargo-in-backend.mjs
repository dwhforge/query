#!/usr/bin/env node
/**
 * Run cargo with cwd=backend so backend/.cargo/config.toml is discovered
 * (target-dir, rpath). --manifest-path alone does not load that config.
 *
 * Usage: node scripts/cargo-in-backend.mjs build -p dwh-host --release
 */
import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const repoRoot = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../..",
);
const backend = path.join(repoRoot, "backend");
const args = process.argv.slice(2);
if (args.length === 0) {
  console.error("Usage: node scripts/cargo-in-backend.mjs <cargo-args…>");
  process.exit(2);
}
const env = { ...process.env };
// Agent/CI sandboxes sometimes set CARGO_TARGET_DIR; that bypasses
// backend/.cargo/config.toml target-dir = "../target". Always prefer repo target/.
delete env.CARGO_TARGET_DIR;
const r = spawnSync("cargo", args, {
  cwd: backend,
  stdio: "inherit",
  env,
  shell: process.platform === "win32",
});
process.exit(r.status === null ? 1 : r.status);
