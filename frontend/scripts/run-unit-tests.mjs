#!/usr/bin/env node
/**
 * Bundle + run all discovered TS unit tests (no Jest).
 * CI: npm run test:unit
 *
 * Uses the repo-pinned esbuild binary (optionalDependency / npm ci) —
 * never `npx` download of an arbitrary version.
 *
 * Discovers tests under frontend/app/src and packages/application/src (ADR-0055).
 */
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const scriptsDir = fileURLToPath(new URL(".", import.meta.url));
const frontendRoot = join(scriptsDir, "..");
const repoRoot = join(frontendRoot, "..");
const appRoot = join(frontendRoot, "app");
const appSrc = join(appRoot, "src");
const applicationRoot = join(repoRoot, "packages/application");
const applicationSrc = join(applicationRoot, "src");

/** Walk for *.test.ts (no .tsx / browser harness in this gate). */
function discoverTests(dir, root, out = []) {
  if (!existsSync(dir)) return out;
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    const st = statSync(p);
    if (st.isDirectory()) {
      if (name === "node_modules" || name === "dist") continue;
      discoverTests(p, root, out);
    } else if (name.endsWith(".test.ts")) {
      out.push({ root, rel: relative(root, p).replace(/\\/g, "/") });
    }
  }
  return out;
}

const tests = [
  ...discoverTests(appSrc, appRoot),
  ...discoverTests(applicationSrc, applicationRoot),
].sort((a, b) => a.rel.localeCompare(b.rel) || a.root.localeCompare(b.root));

if (tests.length === 0) {
  console.error("No **/*.test.ts found under app/src or packages/application/src");
  process.exit(1);
}

/** Prefer platform binary; `esbuild/bin/esbuild` is a native ELF/EXE, not JS. */
const esbuildCandidates = [
  join(frontendRoot, "node_modules/@esbuild/linux-x64/bin/esbuild"),
  join(frontendRoot, "node_modules/@esbuild/win32-x64/esbuild.exe"),
  join(frontendRoot, "node_modules/esbuild/bin/esbuild"),
  join(frontendRoot, "cli/node_modules/@esbuild/linux-x64/bin/esbuild"),
  join(frontendRoot, "cli/node_modules/esbuild/bin/esbuild"),
];
const esbuildCmd = esbuildCandidates.find((p) => existsSync(p));
if (!esbuildCmd) {
  console.error(
    "esbuild binary missing after npm ci — install optionalDependencies (@esbuild/*)",
  );
  process.exit(1);
}

const aliases = [
  `--alias:@dwhforge/app=${join(appRoot, "src")}`,
  `--alias:@dwhforge/application=${join(applicationRoot, "src")}`,
  `--alias:@dwhforge/node-adapter=${join(repoRoot, "packages/node-adapter/src")}`,
  `--alias:@dwhforge/contracts=${join(repoRoot, "packages/contracts")}`,
];

const dir = mkdtempSync(join(tmpdir(), "dwh-unit-"));
let failed = 0;
console.log(`test:unit — ${tests.length} file(s)`);
try {
  for (const { root, rel } of tests) {
    const label = relative(repoRoot, join(root, rel)).replace(/\\/g, "/");
    const out = join(dir, label.replace(/\//g, "_") + ".mjs");
    const build = spawnSync(
      esbuildCmd,
      [
        "--bundle",
        "--platform=node",
        "--format=esm",
        rel,
        `--outfile=${out}`,
        ...aliases,
      ],
      { cwd: root, encoding: "utf8" },
    );
    if (build.status !== 0) {
      console.error(`BUILD FAIL ${label}`);
      console.error(build.stderr || build.stdout);
      failed += 1;
      continue;
    }
    const run = spawnSync(process.execPath, [out], {
      cwd: root,
      encoding: "utf8",
    });
    process.stdout.write(run.stdout || "");
    if (run.status !== 0) {
      console.error(`FAIL ${label}`);
      console.error(run.stderr || "");
      failed += 1;
    } else {
      console.log(`ok ${label}`);
    }
  }
} finally {
  rmSync(dir, { recursive: true, force: true });
}
process.exit(failed === 0 ? 0 : 1);
