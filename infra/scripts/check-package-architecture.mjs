#!/usr/bin/env node
/**
 * ADR-0055: fail CI on forbidden npm package edges AND source import edges.
 * Checks package.json dependencies plus static/type-only/re-export imports.
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

/** @type {Record<string, { mayDependOn: string[]; roots: string[] }>} */
const rules = {
  "@dwhforge/contracts": { mayDependOn: [], roots: ["packages/contracts"] },
  "@dwhforge/application": {
    mayDependOn: ["@dwhforge/contracts"],
    roots: ["packages/application"],
  },
  "@dwhforge/node-adapter": {
    mayDependOn: ["@dwhforge/contracts"],
    roots: ["packages/node-adapter"],
  },
  "@dwhforge/ui": {
    mayDependOn: ["@dwhforge/application", "@dwhforge/contracts"],
    roots: ["packages/ui"],
  },
  "@dwhforge/desktop": {
    mayDependOn: [
      "@dwhforge/ui",
      "@dwhforge/application",
      "@dwhforge/contracts",
      "@dwhforge/node-adapter",
    ],
    roots: ["hosts/desktop"],
  },
  "@dwhforge/cli": {
    mayDependOn: [
      "@dwhforge/application",
      "@dwhforge/contracts",
      "@dwhforge/node-adapter",
    ],
    roots: ["hosts/cli"],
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
  ["@dwhforge/contracts", "@dwhforge/desktop"],
  ["@dwhforge/contracts", "@dwhforge/cli"],
  ["@dwhforge/ui", "@dwhforge/desktop"],
  ["@dwhforge/cli", "@dwhforge/ui"],
  ["@dwhforge/cli", "@dwhforge/app"],
  ["@dwhforge/cli", "@dwhforge/desktop"],
  ["@dwhforge/node-adapter", "@dwhforge/application"],
  ["@dwhforge/node-adapter", "@dwhforge/ui"],
];

/** Forbidden runtime APIs inside Application (platform-independent). */
const applicationForbiddenModules = [
  "react",
  "react-dom",
  "react/jsx-runtime",
  "electron",
  "@dwhforge/ui",
  "@dwhforge/desktop",
  "@dwhforge/cli",
  "@dwhforge/node-adapter",
];

const applicationForbiddenIdPatterns = [
  /\bdocument\./,
  /\bwindow\./,
  /\blocalStorage\b/,
  /\bHTMLElement\b/,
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

function walkSourceFiles(dir, out = []) {
  if (!fs.existsSync(dir)) return out;
  for (const name of fs.readdirSync(dir)) {
    if (name === "node_modules" || name === "dist") continue;
    const p = path.join(dir, name);
    const st = fs.statSync(p);
    if (st.isDirectory()) walkSourceFiles(p, out);
    else if (/\.(ts|tsx|mts|cts|js|mjs|cjs)$/.test(name) && !name.endsWith(".d.ts")) out.push(p);
  }
  return out;
}

/** @returns {string[]} package names referenced by import/export */
function extractPackageImports(source) {
  const found = new Set();
  const patterns = [
    /\bfrom\s+["'](@dwhforge\/[^"'/]+)/g,
    /\bimport\s*\(\s*["'](@dwhforge\/[^"'/]+)/g,
    /\bexport\s+\*\s+from\s+["'](@dwhforge\/[^"'/]+)/g,
    /\bexport\s+\{[^}]*\}\s+from\s+["'](@dwhforge\/[^"'/]+)/g,
    /\brequire\s*\(\s*["'](@dwhforge\/[^"'/]+)/g,
  ];
  for (const re of patterns) {
    let m;
    while ((m = re.exec(source))) found.add(m[1]);
  }
  // Bare module imports that are forbidden for Application
  const bare = [
    /\bfrom\s+["'](react(?:-dom)?(?:\/jsx-runtime)?)["']/g,
    /\bfrom\s+["'](electron)["']/g,
    /\bimport\s*\(\s*["'](react(?:-dom)?|electron)["']/g,
  ];
  for (const re of bare) {
    let m;
    while ((m = re.exec(source))) found.add(m[1]);
  }
  return [...found];
}

function packageOwningFile(filePath) {
  const rel = path.relative(root, filePath).replace(/\\/g, "/");
  for (const [name, rule] of Object.entries(rules)) {
    for (const r of rule.roots) {
      if (rel === r || rel.startsWith(r + "/")) return name;
    }
  }
  return null;
}

const errors = [];

// --- package.json edges ---
const manifests = [
  ...collectPackageJson(path.join(root, "packages")),
  ...collectPackageJson(path.join(root, "hosts")),
].filter((p) => !p.includes(`${path.sep}node_modules${path.sep}`));

for (const manifestPath of manifests) {
  const pkg = JSON.parse(fs.readFileSync(manifestPath, "utf8"));
  if (!pkg.name || !rules[pkg.name]) continue;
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
  for (const d of dwhDeps) {
    if (d !== pkg.name && !rule.mayDependOn.includes(d)) {
      errors.push(
        `${manifestPath}: ${pkg.name} may not depend on ${d} (allowed: ${rule.mayDependOn.join(", ") || "none"})`,
      );
    }
  }
}

// --- source import edges ---
for (const [pkgName, rule] of Object.entries(rules)) {
  for (const relRoot of rule.roots) {
    const abs = path.join(root, relRoot);
    for (const file of walkSourceFiles(abs)) {
      const src = fs.readFileSync(file, "utf8");
      const imports = extractPackageImports(src);
      const rel = path.relative(root, file);
      for (const imp of imports) {
        if (imp === pkgName) continue;
        if (imp.startsWith("@dwhforge/")) {
          if (!rule.mayDependOn.includes(imp)) {
            errors.push(`${rel}: forbidden source import ${pkgName} → ${imp}`);
          }
          for (const [from, to] of forbidden) {
            if (from === pkgName && to === imp) {
              errors.push(`${rel}: forbidden source import ${from} → ${to}`);
            }
          }
        } else if (pkgName === "@dwhforge/application" && applicationForbiddenModules.includes(imp)) {
          errors.push(`${rel}: Application must not import ${imp}`);
        }
      }
      if (pkgName === "@dwhforge/application") {
        for (const re of applicationForbiddenIdPatterns) {
          if (re.test(src)) {
            errors.push(`${rel}: Application must not use browser/DOM API matching ${re}`);
          }
        }
      }
    }
  }
}

// --- relative imports crossing into forbidden packages ---
for (const [pkgName, rule] of Object.entries(rules)) {
  for (const relRoot of rule.roots) {
    const abs = path.join(root, relRoot);
    for (const file of walkSourceFiles(abs)) {
      const src = fs.readFileSync(file, "utf8");
      const relImps = [
        ...src.matchAll(/\bfrom\s+["'](\.\.?\/[^"']+)["']/g),
        ...src.matchAll(/\bimport\s*\(\s*["'](\.\.?\/[^"']+)["']/g),
        ...src.matchAll(/\bexport\s+\*\s+from\s+["'](\.\.?\/[^"']+)["']/g),
      ];
      for (const m of relImps) {
        const resolved = path.resolve(path.dirname(file), m[1]);
        // Try with extensions
        const candidates = [
          resolved,
          resolved + ".ts",
          resolved + ".tsx",
          path.join(resolved, "index.ts"),
        ];
        const hit = candidates.find((c) => fs.existsSync(c) && fs.statSync(c).isFile());
        if (!hit) continue;
        const owner = packageOwningFile(hit);
        if (!owner || owner === pkgName) continue;
        if (!rule.mayDependOn.includes(owner)) {
          errors.push(
            `${path.relative(root, file)}: relative import crosses into ${owner} (${path.relative(root, hit)})`,
          );
        }
      }
    }
  }
}

if (process.argv.includes("--self-test")) {
  // Negative proofs: forbidden edges must be detected by helpers.
  const sampleUi = 'import x from "@dwhforge/ui";';
  const hits = extractPackageImports(sampleUi);
  if (!hits.includes("@dwhforge/ui")) {
    console.error("self-test failed: did not detect @dwhforge/ui import");
    process.exit(1);
  }
  const sampleReact = 'import { useState } from "react";';
  if (!extractPackageImports(sampleReact).includes("react")) {
    console.error("self-test failed: did not detect react import");
    process.exit(1);
  }
  console.log("Architecture self-test OK (negative import detection).");
  process.exit(0);
}

if (errors.length) {
  // Dedupe
  const uniq = [...new Set(errors)];
  console.error("Architecture dependency check FAILED:\n" + uniq.map((e) => ` - ${e}`).join("\n"));
  process.exit(1);
}
console.log(
  `Architecture dependency check OK (${manifests.length} manifests, source import scan enabled).`,
);
