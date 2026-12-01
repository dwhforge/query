#!/usr/bin/env node
/** Documentation regression: local links/media, index consistency, optional public URLs.
 *  Read-only — never rewrites files. Works from any cwd (resolves repo root from this file). */
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { extractLocalLinkTargets, linkLocator } from "./lib/markdownLocalLinks.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

const FORBIDDEN_DOC_DIRS = [
  "docs/architecture",
  "docs/development",
  "docs/operations",
  "docs/evidence",
  "docs/product",
  "docs/archive",
  "docs/adr/superseded",
  "docs/stabilization",
];

const REQUIRED_DOC_LAYOUT = [
  "docs/README.md",
  "docs/documentation-policy.md",
  "docs/adr",
  "docs/technical",
  "docs/plans",
  "docs/methodology",
  "rules/README.md",
  "rules/policy.yaml",
  "rules/workflows/contracts.md",
  "rules/workflows/verification.md",
  "infra/README.md",
  "AGENTS.md",
];

/** Historical UX evidence set (paths updated after docs cleanup). */
const REQUIRED_PNGS = [
  "flagship-join-lens.png",
  "recon-task-card.png",
  "recon-no-match-hint.png",
  "execution-pending-before.png",
  "execution-pending-after.png",
  "execution-error-before.png",
  "execution-error-after.png",
];

const ASSET_DIR = "docs/technical/assets";

function walkMarkdown(dirRel) {
  const abs = path.join(root, dirRel);
  if (!fs.existsSync(abs)) return [];
  const out = [];
  for (const entry of fs.readdirSync(abs, { withFileTypes: true })) {
    const rel = path.join(dirRel, entry.name);
    if (entry.isDirectory()) out.push(...walkMarkdown(rel));
    else if (entry.isFile() && entry.name.endsWith(".md")) out.push(rel.split(path.sep).join("/"));
  }
  return out;
}

const files = [
  ...new Set([
    "README.md",
    "AGENTS.md",
    "infra/README.md",
    ...walkMarkdown("docs"),
    ...walkMarkdown("rules"),
    ...walkMarkdown("openspec"),
  ]),
];

for (const rel of REQUIRED_DOC_LAYOUT) {
  assert.ok(fs.existsSync(path.join(root, rel)), `missing required path: ${rel}`);
}
for (const rel of FORBIDDEN_DOC_DIRS) {
  assert.ok(!fs.existsSync(path.join(root, rel)), `forbidden docs path present: ${rel}`);
}

const docsRootEntries = fs.readdirSync(path.join(root, "docs"));
const allowedDocsRoot = new Set(["README.md", "documentation-policy.md", "adr", "technical", "plans", "methodology"]);
for (const name of docsRootEntries) {
  assert.ok(allowedDocsRoot.has(name), `docs/ root has unexpected entry: ${name}`);
}

let links = 0;
const broken = [];
for (const file of files) {
  const abs = path.join(root, file);
  assert.ok(fs.existsSync(abs), `markdown file missing: ${file}`);
  const body = fs.readFileSync(abs, "utf8");
  for (const target of extractLocalLinkTargets(body)) {
    const locator = linkLocator(target);
    if (!locator) continue;
    const resolved = path.resolve(root, path.dirname(file), locator);
    if (!fs.existsSync(resolved)) broken.push(`${file}: missing ${target}`);
    links += 1;
  }
}
assert.equal(broken.length, 0, `broken local references (${broken.length}):\n${broken.slice(0, 80).join("\n")}${broken.length > 80 ? `\n… +${broken.length - 80} more` : ""}`);

const readme = fs.readFileSync(path.join(root, "README.md"), "utf8");
assert.match(readme, /git clone --branch main /);
assert.doesNotMatch(readme, /git clone --branch feature\/mapping_tools/);
assert.match(readme, /npm ci/);
assert.match(readme, /pre-existing, partial example/);
assert.match(readme, /No PostgreSQL, LLM provider, account/);
assert.match(fs.readFileSync(path.join(root, "LICENSE"), "utf8"), /Business Source License 1\.1/);

const agents = fs.readFileSync(path.join(root, "AGENTS.md"), "utf8");
assert.match(agents, /rules\//);
assert.match(agents, /ADR-0056/);
assert.match(agents, /ADR-0057/);

for (const name of REQUIRED_PNGS) {
  const image = fs.readFileSync(path.join(root, ASSET_DIR, name));
  assert.equal(image.subarray(0, 8).toString("hex"), "89504e470d0a1a0a", `${name}: not a PNG`);
}

const deletedMarkers = [
  "docs/stabilization/",
  "docs/architecture/",
  "docs/plans/zero-manual-domain-mapping-plan.md",
  "docs/adr/0052-external-harness-tool-boundary.md",
];
for (const file of files) {
  const body = fs.readFileSync(path.join(root, file), "utf8");
  for (const marker of deletedMarkers) {
    if (body.includes(marker)) {
      assert.fail(`${file} still references deleted path ${marker}`);
    }
  }
}

console.log(
  `UX docs: ${files.length} documents, ${links} local links/media references checked; ` +
    `${REQUIRED_PNGS.length} PNG assets verified under ${ASSET_DIR}; layout/index assertions passed.`,
);

if (process.env.DWH_CHECK_REMOTE_LINKS === "1") {
  for (const url of [
    "https://github.com/dwhforge/query/releases",
    "https://github.com/dwhforge/query/tree/main",
    "https://github.com/dwhforge/query/tree/feature/matching",
  ]) {
    const response = await fetch(url, { method: "HEAD", redirect: "follow", signal: AbortSignal.timeout(15000) });
    assert.ok(response.ok, `${url}: HTTP ${response.status}`);
    console.log(`Remote link: HTTP ${response.status} ${url}`);
  }
} else {
  console.log("Remote HTTP checks not requested; set DWH_CHECK_REMOTE_LINKS=1 to check public pages.");
}
