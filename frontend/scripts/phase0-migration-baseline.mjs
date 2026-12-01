#!/usr/bin/env node
/**
 * Phase 0.1 usable migration baselines (ADR-0056).
 * Run from repo root: `node frontend/scripts/phase0-migration-baseline.mjs`
 */
import { existsSync, writeFileSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";
import { tmpdir } from "node:os";

const repoRoot = join(dirname(fileURLToPath(import.meta.url)), "../..");
const esbuildCmd = [
  join(repoRoot, "node_modules/@esbuild/linux-x64/bin/esbuild"),
  join(repoRoot, "node_modules/esbuild/bin/esbuild"),
].find((p) => existsSync(p));
if (!esbuildCmd) {
  console.error("esbuild missing");
  process.exit(1);
}

const sha = spawnSync("git", ["rev-parse", "HEAD"], {
  cwd: repoRoot,
  encoding: "utf8",
}).stdout.trim();

const probeSrc = `
import { performance } from "node:perf_hooks";
import {
  emptyProject,
  createQueryEditingService,
  toWireProject,
  toWireKeyMapDef,
} from "@dwhforge/application";
import { validateKeyMapEntries } from "@dwhforge/application/mappings/keyMap";

function median(xs) {
  const a = [...xs].sort((x, y) => x - y);
  return a[Math.floor(a.length / 2)];
}

function bench(label, n, fn) {
  const times = [];
  for (let i = 0; i < n; i++) {
    const t0 = performance.now();
    fn();
    times.push(performance.now() - t0);
  }
  return {
    label,
    n,
    medianMs: Number(median(times).toFixed(3)),
    p95Ms: Number(aPercentile(times, 0.95).toFixed(3)),
  };
}

function aPercentile(xs, p) {
  const a = [...xs].sort((x, y) => x - y);
  return a[Math.min(a.length - 1, Math.floor(p * (a.length - 1)))];
}

const results = {
  fixture: "phase0.1-emptyProject+synthetic-keymap100",
  sha: ${JSON.stringify(sha)},
  capturedAt: new Date().toISOString(),
  measurements: [],
  notes: [],
};

{
  const project = emptyProject("Baseline");
  const q = {
    id: "q_left",
    name: "left",
    steps: [{ type: "SqlModel", payload: { raw_sql: "select 1 as id" } }],
  };
  project.workspace.queries = [q];
  project.workspace.focus_query_id = q.id;
  results.measurements.push(bench("query_editing_derive", 50, () => {
    createQueryEditingService(structuredClone(project)).deriveQuery({ queryId: q.id });
  }));
  results.measurements.push(bench("query_editing_apply_join_empty_on", 50, () => {
    const p = structuredClone(project);
    p.workspace.queries.push({
      id: "q_right",
      name: "right",
      steps: [{ type: "SqlModel", payload: { raw_sql: "select 1 as id" } }],
    });
    createQueryEditingService(p).applyJoin({
      queryId: "q_left",
      right: "q_right",
      pairs: [],
    });
  }));
}

{
  const map = {
    id: "m1",
    name: "Map",
    entries: Array.from({ length: 100 }, (_, i) => ({
      from: String(i),
      to: String(i + 1),
      from_parts: [String(i)],
      output_values: [String(i + 1)],
    })),
    from_columns: ["from"],
    output_columns: ["to"],
  };
  results.measurements.push(bench("keymap_validate_100_entries", 30, () => {
    validateKeyMapEntries(map.entries, 1, { outputArity: 1 });
  }));
  results.measurements.push(bench("keymap_to_wire_100_entries", 30, () => {
    toWireKeyMapDef(map);
  }));
  const project = emptyProject("KM");
  project.workspace.key_maps = [map];
  results.measurements.push(bench("project_to_wire_with_100_keymap", 20, () => {
    toWireProject(project);
  }));
  const wire = toWireProject(project);
  results.measurements.push({
    label: "save_project_args_json_bytes",
    bytes: JSON.stringify({ path: "/tmp/p.json", project: wire }).length,
  });
}

// Current Matching commit RPC shape (per-decision accept + plan) — FakeHost.
// Not HostProcess; documents O(D) invoke count and registry re-send bytes.
{
  function measureScale(scale, registrySize) {
    const decisions = Array.from({ length: scale }, (_, i) => ({
      id: "d" + i,
      mapKey: ["L" + i],
      candidateId: "c" + (i % registrySize),
    }));
    const candidates = Object.fromEntries(
      Array.from({ length: registrySize }, (_, i) => [
        "c" + i,
        { id: "c" + i, right: ["R" + i], score: 1 },
      ]),
    );
    let rpcCount = 0;
    let bytes = 0;
    const invoke = (command, args) => {
      rpcCount += 1;
      bytes += JSON.stringify({ command, args }).length;
    };
    for (const d of decisions) {
      invoke("matching_accept_draft", { decision: d, candidates });
    }
    invoke("matching_plan_commit", { decisions, candidates });
    return {
      label: \`matching_commit_fakehost_D\${scale}_B\${registrySize}\`,
      scale,
      registrySize,
      rpcCount,
      approxRequestBytes: bytes,
    };
  }
  results.measurements.push(measureScale(10, 50));
  results.measurements.push(measureScale(100, 200));
  results.measurements.push(measureScale(1000, 500));
  results.notes.push(
    "Matching figures use FakeHost simulating current per-decision accept + single planCommit; HostProcess Matching Commit timings pending rebuilt host fixture.",
  );
  results.notes.push(
    "KeyMap warehouse save / preview Host RPC bytes pending HostProcess fixture (save_project_args_json_bytes is Application→wire payload size only).",
  );
}

console.log(JSON.stringify(results, null, 2));
`;

const dir = mkdtempSync(join(tmpdir(), "dwh-baseline-"));
writeFileSync(join(dir, "baseline-entry.ts"), probeSrc);
const out = join(dir, "baseline.mjs");
const build = spawnSync(
  esbuildCmd,
  [
    "--bundle",
    "--platform=node",
    "--format=esm",
    "baseline-entry.ts",
    `--outfile=${out}`,
    `--alias:@dwhforge/application=${join(repoRoot, "packages/application/src")}`,
    `--alias:@dwhforge/contracts=${join(repoRoot, "packages/contracts")}`,
  ],
  { cwd: dir, encoding: "utf8" },
);
if (build.status !== 0) {
  console.error(build.stderr || build.stdout);
  rmSync(dir, { recursive: true, force: true });
  process.exit(1);
}

const run = spawnSync(process.execPath, [out], { cwd: repoRoot, encoding: "utf8" });
process.stdout.write(run.stdout || "");
if (run.status !== 0) {
  console.error(run.stderr || "");
  rmSync(dir, { recursive: true, force: true });
  process.exit(run.status ?? 1);
}

// Historical baselines belong under technical/ (not active plans). Prefer /tmp for ad-hoc runs.
const outDir = join(repoRoot, "docs/technical/baselines");
mkdirSync(outDir, { recursive: true });
const jsonPath = join(outDir, "rust-domain-authority-phase0.1-baseline.json");
writeFileSync(jsonPath, run.stdout);
console.error(`wrote ${jsonPath}`);
rmSync(dir, { recursive: true, force: true });
