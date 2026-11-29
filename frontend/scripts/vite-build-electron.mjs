#!/usr/bin/env node
/** Cross-platform `DWH_ELECTRON_BUILD=1 vite build` (Windows CI cannot use Unix env=). */
import "./build-desktop-host-runtime.mjs";
import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const desktopRoot = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../../hosts/desktop",
);
const env = { ...process.env, DWH_ELECTRON_BUILD: "1" };
const r = spawnSync("npx", ["vite", "build"], {
  cwd: desktopRoot,
  stdio: "inherit",
  env,
  shell: true,
});
process.exit(r.status === null ? 1 : r.status);
