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
import { fileURLToPath } from "node:url";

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
  [sample, "fixtures/sample.csv"],
]) {
  if (!fs.existsSync(p)) fail(`missing ${label}: ${p}`);
  ok(label);
}

const extDir = path.join(pack, "extensions");
if (!fs.existsSync(extDir)) fail("extensions/ missing from portable pack");
ok("extensions/");

// Host readiness (no Electron): spawn and wait for DWH_HOST_READY.
const child = spawnSync(host, [], {
  cwd: pack,
  encoding: "utf8",
  timeout: 20_000,
  env: {
    ...process.env,
    DWH_EXTENSIONS_DIR: extDir,
    DWH_FIXTURES_DIR: path.join(pack, "fixtures"),
    HOME: path.join(outside, "home"),
  },
  // Kill after ready line — spawnSync waits for exit, so use a short wrapper via node.
});
// spawnSync with timeout will kill; check stdout for ready if any
const readyProbe = spawnSync(
  process.execPath,
  [
    "-e",
    `
    const {spawn}=require('child_process');
    const host=${JSON.stringify(host)};
    const pack=${JSON.stringify(pack)};
    const ext=${JSON.stringify(extDir)};
    const child=spawn(host,[],{cwd:pack,env:{...process.env,DWH_EXTENSIONS_DIR:ext,DWH_FIXTURES_DIR:pack+'/fixtures',HOME:pack+'/../home'}});
    let buf='';
    const timer=setTimeout(()=>{console.error('timeout'); process.exit(2);},15000);
    child.stdout.on('data',d=>{buf+=d; if(/DWH_HOST_READY/.test(buf)){clearTimeout(timer); console.log(buf.trim().split(/\\n/).find(l=>/DWH_HOST_READY/.test(l))); child.kill(); process.exit(0);}});
    child.stderr.on('data',()=>{});
    child.on('exit',c=>{clearTimeout(timer); if(!/DWH_HOST_READY/.test(buf)){console.error('exit',c,buf.slice(0,500)); process.exit(1);}});
    `,
  ],
  { encoding: "utf8", timeout: 25_000 },
);
if (readyProbe.status !== 0) {
  console.error(readyProbe.stdout);
  console.error(readyProbe.stderr);
  fail("portable dwh-host did not become ready outside the repo");
}
ok(`host ready: ${readyProbe.stdout.trim()}`);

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
void child;
