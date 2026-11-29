#!/usr/bin/env node
/**
 * Portable runtime acceptance: copy pack outside the repo and exercise Host + DuckDB.
 *
 * Prerequisites: `npm run electron:pack` (or an existing dist-portable/* tree).
 *
 *   node frontend/scripts/verify-portable-runtime.mjs
 *   DWH_PORTABLE_DIR=/path/to/pack node frontend/scripts/verify-portable-runtime.mjs
 */
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const frontendRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const repoRoot = path.resolve(frontendRoot, "..");

function fail(msg) {
  console.error(`FAIL: ${msg}`);
  process.exit(1);
}

function ok(msg) {
  console.log(`ok ${msg}`);
}

const portableSrc =
  process.env.DWH_PORTABLE_DIR ||
  (() => {
    const root = path.join(repoRoot, "dist-portable");
    if (!fs.existsSync(root)) fail("dist-portable/ missing — run npm run electron:pack");
    const dirs = fs
      .readdirSync(root)
      .map((n) => path.join(root, n))
      .filter((p) => fs.statSync(p).isDirectory() && p.includes("electron"));
    if (!dirs.length) fail("no electron portable directory under dist-portable/");
    dirs.sort((a, b) => fs.statSync(b).mtimeMs - fs.statSync(a).mtimeMs);
    return dirs[0];
  })();

const outside = fs.mkdtempSync(path.join(os.tmpdir(), "dwh-portable-accept-"));
const packName = path.basename(portableSrc);
const pack = path.join(outside, packName);
console.log(`copying ${portableSrc} → ${pack}`);
fs.cpSync(portableSrc, pack, { recursive: true });

// Ensure we do not accidentally resolve repo artifacts.
process.chdir(pack);
ok(`cwd outside repo: ${process.cwd()}`);
if (process.cwd().startsWith(repoRoot)) fail("still inside repository");

const hostName = process.platform === "win32" ? "dwh-host.exe" : "dwh-host";
const host = path.join(pack, hostName);
const duck = path.join(
  pack,
  process.platform === "win32" ? "duckdb.dll" : "libduckdb.so",
);
const indexHtml = path.join(pack, "dist/index.html");
const sample = path.join(pack, "fixtures/sample.csv");
for (const [p, label] of [
  [host, "dwh-host"],
  [duck, "DuckDB native lib"],
  [indexHtml, "UI index.html"],
  [path.join(pack, "electron/host-runtime.mjs"), "shared desktop Host runtime"],
  [path.join(pack, "electron/hostIpc.mjs"), "desktop IPC adapter"],
  [sample, "fixtures/sample.csv"],
]) {
  if (!fs.existsSync(p)) fail(`missing ${label}: ${p}`);
  ok(label);
}

const extDir = path.join(pack, "extensions");
if (!fs.existsSync(extDir)) fail("extensions/ missing from portable pack");
ok("extensions/");

// Exercise the exact shared adapter shipped with Electron, outside the source tree.
const readyProbe = spawnSync(process.execPath, ["--input-type=module", "-e", `
  import { HostProcess } from ${JSON.stringify(pathToFileURL(path.join(pack, "electron/host-runtime.mjs")).href)};
  const host = new HostProcess({
    hostBin: ${JSON.stringify(host)}, cwd: ${JSON.stringify(pack)}, startupTimeoutMs: 15000,
    env: {...process.env,
      [process.platform === "win32" ? "PATH" : "LD_LIBRARY_PATH"]: ${JSON.stringify([pack, process.env[process.platform === "win32" ? "PATH" : "LD_LIBRARY_PATH"]].filter(Boolean).join(path.delimiter))},
      DWH_EXTENSIONS_DIR: ${JSON.stringify(extDir)},
      DWH_FIXTURES_DIR: ${JSON.stringify(path.join(pack, "fixtures"))},
      HOME: ${JSON.stringify(path.join(outside, "home"))}}
  });
  try {
    await host.start();
    const caps = await host.invoke("matching_caps", {});
    if (!caps || typeof caps.trialUniqueKeys !== "number") throw new Error("missing matching capabilities");
    console.log("connected and RPC verified");
  } finally { host.close(); }
`], { encoding: "utf8", timeout: 35000 });
if (readyProbe.status !== 0) {
  console.error(readyProbe.stdout);
  console.error(readyProbe.stderr);
  fail("portable shared Host adapter could not connect outside the repo");
}
ok(`shared Host adapter: ${readyProbe.stdout.trim()}`);

// Real query via CLI if present beside pack, else repo CLI with DWHQ_HOST_BIN=portable host.
const cliCandidates = [
  path.join(pack, "dwhq.mjs"),
  path.join(repoRoot, "dist/cli/dwhq.mjs"),
].filter((p) => fs.existsSync(p));
if (!cliCandidates.length) fail("no dwhq.mjs available for query smoke");
const cli = cliCandidates[0];
const work = path.join(outside, "work");
fs.mkdirSync(work, { recursive: true });
fs.copyFileSync(sample, path.join(work, "sample.csv"));
const project = path.join(work, "smoke.json");

function invoke(...args) {
  const r = spawnSync(process.execPath, [cli, ...args], {
    encoding: "utf8",
    timeout: 60_000,
    env: {
      ...process.env,
      DWHQ_HOST_BIN: host,
      DWH_EXTENSIONS_DIR: extDir,
      DWH_FIXTURES_DIR: path.join(pack, "fixtures"),
      HOME: path.join(outside, "home"),
    },
  });
  if (r.status !== 0) {
    console.error(r.stdout);
    console.error(r.stderr);
    fail(`cli ${args.slice(0, 2).join(" ")} failed`);
  }
  return JSON.parse(r.stdout.trim());
}

invoke("project", "create", "--project", project, "--name", "Portable smoke");
invoke(
  "query",
  "add",
  "--project",
  project,
  "--name",
  "Sample",
  "--csv",
  path.join(work, "sample.csv"),
);
const inspect = invoke("project", "inspect", "--project", project);
const queries = inspect.summary?.queries || inspect.queries || [];
const qid = queries.find((q) => q.name === "Sample")?.id;
if (!qid) fail(`could not resolve Sample query id from inspect: ${JSON.stringify(inspect).slice(0, 400)}`);
const preview = invoke("query", "preview", "--project", project, "--query", qid);
const cols = preview.columns || preview.result?.columns || [];
if (!Array.isArray(cols) || cols.length === 0) {
  fail(`preview returned no columns: ${JSON.stringify(preview).slice(0, 400)}`);
}
ok(`query preview columns=${cols.length}`);

console.log(`\nOK: portable runtime acceptance passed (pack=${pack})`);
