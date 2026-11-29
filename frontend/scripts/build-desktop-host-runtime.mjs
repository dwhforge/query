/** Bundle the same Node adapter used by CLI into a self-contained desktop runtime.
 * Electron main stays native ESM; no TS loader or monorepo packages in portable packs. */
import { build } from "esbuild";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
await build({
  entryPoints: [path.join(root, "packages/node-adapter/src/index.ts")],
  outfile: path.join(root, "hosts/desktop/electron/host-runtime.mjs"),
  platform: "node",
  format: "esm",
  bundle: true,
  target: ["node20"],
});
