/** Build standalone Node CLI from existing TypeScript application services. */
import { build } from "esbuild";
import path from "node:path";
import { fileURLToPath } from "node:url";

const frontendRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const repoRoot = path.resolve(frontendRoot, "..");

await build({
  entryPoints: [path.join(frontendRoot, "cli/src/main.ts")],
  outfile: path.join(repoRoot, "dist/dwhq.mjs"),
  platform: "node",
  format: "esm",
  bundle: true,
  target: ["node20"],
  packages: "external",
  banner: { js: "#!/usr/bin/env node" },
  alias: {
    "@dwhforge/app": path.join(frontendRoot, "app/src"),
    "@dwhforge/contracts": path.join(
      repoRoot,
      "common/contracts/typescript",
    ),
  },
});
console.log("Built dist/dwhq.mjs");
