#!/usr/bin/env node
/** Start Vite + Electron against release dwh-host. */
import "./build-desktop-host-runtime.mjs";
import { spawn } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";
import { fileURLToPath } from "node:url";

const scriptsDir = path.dirname(fileURLToPath(import.meta.url));
const frontendRoot = path.resolve(scriptsDir, "..");
const repoRoot = path.resolve(frontendRoot, "..");
const desktopRoot = path.join(repoRoot, "hosts/desktop");
const PORT = Number(process.env.DWH_VITE_PORT || 1420);
const DEV_URL = `http://127.0.0.1:${PORT}`;

function portFree(port) {
  return new Promise((resolve) => {
    const srv = net.createServer();
    srv.once("error", () => resolve(false));
    srv.once("listening", () => {
      srv.close(() => resolve(true));
    });
    srv.listen(port, "127.0.0.1");
  });
}

if (!(await portFree(PORT))) {
  console.error(
    `Port ${PORT} is already in use by another process.\n` +
      `DWHForge Vite must own this port (strictPort). Stop the other server, or set DWH_VITE_PORT.`,
  );
  process.exit(1);
}

let viteExited = null;
const vite = spawn(
  "npx",
  ["vite", "--port", String(PORT), "--strictPort", "--host", "127.0.0.1"],
  {
    cwd: desktopRoot,
    env: { ...process.env, DWH_ELECTRON: "1" },
    stdio: "inherit",
    shell: process.platform === "win32",
  },
);
vite.on("exit", (code, signal) => {
  viteExited = { code, signal };
});

/** Wait until *our* Vite answers — never treat a foreign server on the same port as ready. */
async function waitForVite(url, attempts = 80) {
  for (let i = 0; i < attempts; i++) {
    if (viteExited) {
      throw new Error(
        `Vite exited before ready (code=${viteExited.code} signal=${viteExited.signal})`,
      );
    }
    try {
      const res = await fetch(url, { signal: AbortSignal.timeout(500) });
      if (res.ok) {
        const html = await res.text();
        // Must be this desktop app's index.html, not another project's Vite on the same port.
        if (
          html.includes("DWHForge Query") ||
          html.includes("./src/main.tsx") ||
          html.includes("/src/main.tsx")
        ) {
          return;
        }
        throw new Error(
          `Port ${PORT} responded, but content is not DWHForge Query UI. Refusing to attach Electron.`,
        );
      }
    } catch (e) {
      if (
        e instanceof Error &&
        e.message.includes("not DWHForge Query UI")
      ) {
        throw e;
      }
      /* not up yet */
    }
    await new Promise((r) => setTimeout(r, 250));
  }
  throw new Error(`Vite did not become ready at ${url}`);
}

try {
  await waitForVite(DEV_URL);
} catch (e) {
  console.error(String(e));
  vite.kill();
  process.exit(1);
}

const electronBinCandidates = [
  path.join(repoRoot, "node_modules", ".bin", "electron"),
  path.join(desktopRoot, "node_modules", ".bin", "electron"),
  path.join(frontendRoot, "node_modules", ".bin", "electron"),
];
const electronBin = electronBinCandidates.find((p) => {
  try { return fs.existsSync(p); } catch { return false; }
}) ?? electronBinCandidates[0];
// --disable-gpu: blank white window on some Linux GPU stacks (viz init error).
const elec = spawn(
  electronBin,
  [".", "--no-sandbox", "--disable-gpu-sandbox", "--disable-gpu"],
  {
    cwd: desktopRoot,
    env: {
      ...process.env,
      VITE_DEV_SERVER_URL: DEV_URL,
      ELECTRON_DISABLE_SANDBOX: "1",
    },
    stdio: "inherit",
  },
);

const shutdown = () => {
  vite.kill();
  elec.kill();
  process.exit(0);
};
process.on("SIGINT", shutdown);
process.on("SIGTERM", shutdown);

elec.on("exit", (code) => {
  vite.kill();
  process.exit(code ?? 0);
});
vite.on("exit", () => {
  if (!elec.killed) elec.kill();
});
