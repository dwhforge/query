# Electron HostProcess packaging residual (ADR-0055)

**Status:** Open (narrow residual)

## Current state

CLI uses `@dwhforge/node-adapter` (`HostProcess`) directly.

Desktop Electron main imports `HostProcess` from `hosts/desktop/electron/host-runtime.mjs`, a **bundled copy** produced by `frontend/scripts/build-desktop-host-runtime.mjs` from the node-adapter sources. Framing, readiness (`DWH_HOST_READY`), and result unwrap are shared in substance — not a second hand-rolled RPC client.

## Remaining work

1. Decide whether Desktop should import `@dwhforge/node-adapter` directly in packaged builds (or keep an explicit bundle step for portable path discovery).
2. Keep renderer → main IPC envelopes unchanged; no Node in renderer.
3. Verify portable pack + `npm run test:dist-independence` after any import-path change.

## Non-goals

- Changing framed JSON RPC or Host command semantics.
- Introducing an extra process hop for Desktop.
