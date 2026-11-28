#!/usr/bin/env node
/**
 * ADR-0055: fail CI on forbidden npm package dependency edges.
 * Reads each package.json under packages/ and hosts/ (and legacy frontend/ during migration).
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

/** @type {Record<string, { mayDependOn: string[] }>} */
const rules = {
  "@dwhforge/contracts": { mayDependOn: [] },
  "@dwhforge/application": { mayDependOn: ["@dwhforge/contracts"] },
  "@dwhforge/node-adapter": { mayDependOn: ["@dwhforge/contracts"] },
  "@dwhforge/ui": {
    mayDependOn: ["@dwhforge/application", "@dwhforge/contracts"],
  },
  "@dwhforge/desktop": {
    mayDependOn: [
      "@dwhforge/ui",
      "@dwhforge/app", // legacy UI package name until hosts/desktop migration
      "@dwhforge/application",
      "@dwhforge/contracts",
      "@dwhforge/node-adapter",
    ],
  },
  "@dwhforge/cli": {
    mayDependOn: [
      "@dwhforge/application",
      "@dwhforge/contracts",
      "@dwhforge/node-adapter",
      "@dwhforge/app", // temporary until CLI cutover removes React package dep
    ],
  },
  // Legacy UI package name during migration (becomes @dwhforge/ui)
  "@dwhforge/app": {
    mayDependOn: ["@dwhforge/application", "@dwhforge/contracts"],
  },
};

const forbidden = [
  ["@dwhforge/application", "@dwhforge/ui"],
  ["@dwhforge/application", "@dwhforge/desktop"],
  ["@dwhforge/application", "@dwhforge/cli"],
  ["@dwhforge/application", "@dwhforge/app"],
  ["@dwhforge/application", "@dwhforge/node-adapter"],
  ["@dwhforge/contracts", "@dwhforge/application"],
  ["@dwhforge/contracts", "@dwhforge/ui"],
  ["@dwhforge/ui", "@dwhforge/desktop"],
  ["@dwhforge/cli", "@dwhforge/ui"],
  // ["@dwhforge/cli", "@dwhforge/app"], // re-enable after CLI cutover
  ["@dwhforge/cli", "@dwhforge/desktop"],
  ["@dwhforge/node-adapter", "@dwhforge/application"],
  ["@dwhforge/node-adapter", "@dwhforge/ui"],
];

function collectPackageJson(dir, out = []) {
  if (!fs.existsSync(dir)) return out;
  for (const name of fs.readdirSync(dir)) {
    if (name === "node_modules") continue;
    const p = path.join(dir, name);
    const st = fs.statSync(p);
    if (st.isDirectory()) collectPackageJson(p, out);
    else if (name === "package.json") out.push(p);
  }
  return out;
}

const manifests = [
  ...collectPackageJson(path.join(root, "packages")),
  ...collectPackageJson(path.join(root, "hosts")),
  ...collectPackageJson(path.join(root, "frontend")),
].filter((p) => !p.includes(`${path.sep}node_modules${path.sep}`));

const errors = [];
for (const manifestPath of manifests) {
  const pkg = JSON.parse(fs.readFileSync(manifestPath, "utf8"));
  if (!pkg.name || !rules[pkg.name] && !pkg.name.startsWith("@dwhforge/")) continue;
  const deps = {
    ...pkg.dependencies,
    ...pkg.devDependencies,
    ...pkg.peerDependencies,
  };
  const dwhDeps = Object.keys(deps).filter((d) => d.startsWith("@dwhforge/"));
  for (const [from, to] of forbidden) {
    if (pkg.name === from && dwhDeps.includes(to)) {
      errors.push(`${manifestPath}: forbidden dependency ${from} → ${to}`);
    }
  }
  const rule = rules[pkg.name];
  if (rule) {
    for (const d of dwhDeps) {
      if (!rule.mayDependOn.includes(d) && d !== pkg.name) {
        // Allow undeclared @dwhforge/* only if not in forbidden list already caught
        if (forbidden.some(([f, t]) => f === pkg.name && t === d)) continue;
        if (!rule.mayDependOn.includes(d)) {
          errors.push(
            `${manifestPath}: ${pkg.name} may not depend on ${d} (allowed: ${rule.mayDependOn.join(", ") || "none"})`,
          );
        }
      }
    }
  }
}

if (errors.length) {
  console.error("Architecture dependency check FAILED:\n" + errors.map((e) => ` - ${e}`).join("\n"));
  process.exit(1);
}
console.log(`Architecture dependency check OK (${manifests.length} manifests scanned).`);
