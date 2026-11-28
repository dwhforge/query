/** Build standalone Node CLI into dist/cli/ (independent of desktop dist/). */
import { build } from "esbuild";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const frontendRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const repoRoot = path.resolve(frontendRoot, "..");
const outDir = path.join(repoRoot, "dist/cli");
fs.mkdirSync(outDir, { recursive: true });

await build({
  entryPoints: [path.join(frontendRoot, "cli/src/main.ts")],
  outfile: path.join(outDir, "dwhq.mjs"),
  platform: "node",
  format: "esm",
  bundle: true,
  target: ["node20"],
  packages: "external",
  banner: { js: "#!/usr/bin/env node" },
  alias: {
    "@dwhforge/app": path.join(frontendRoot, "app/src"),
    "@dwhforge/application": path.join(repoRoot, "packages/application/src"),
    "@dwhforge/node-adapter": path.join(repoRoot, "packages/node-adapter/src"),
    "@dwhforge/contracts": path.join(
      repoRoot,
      "packages/contracts",
    ),
  },
});
try {
  fs.chmodSync(path.join(outDir, "dwhq.mjs"), 0o755);
} catch {
  /* windows */
}
console.log("Built dist/cli/dwhq.mjs");
