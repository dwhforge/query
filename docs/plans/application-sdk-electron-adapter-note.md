# Electron vs Node Adapter duplication (ADR-0055)

## Decision for this change

CLI Host transport lives in `@dwhforge/node-adapter` (`HostProcess`).

The Electron **main** process retains its existing framed RPC client in
`hosts/desktop/electron/main.mjs`. Unifying main-process transport onto
`HostProcess` was deferred to avoid changing Electron lifecycle, preload IPC
boundaries, and portable pack path discovery in the same cutover as the npm
layout move.

## Overlap

Both implementations:

- Spawn or attach to `dwh-host`
- Parse `DWH_HOST_READY` unix/tcp readiness
- Use length-prefixed JSON frames (64 MiB cap)
- Correlate request ids and surface transport errors

## Non-goals preserved

- Renderer still talks to main via existing IPC only (no Node in renderer).
- No extra process or RPC hop was introduced for Desktop.
- CLI does not use Electron.

## Follow-up

Extract a shared framing helper or switch Electron main to `HostProcess` behind
an explicit option once portable + e2e gates are green on `feature/application-sdk`.

## ADR-0056 Phase 0 note

Renderer/Application now assume **decoded** HostClient payloads. Electron main
still resolves ADR-0029 envelopes to the renderer; `packages/ui` `activeHostClient`
unwraps once. CLI/`HostProcess` already returns decoded results. Unifying main
onto Node Adapter remains deferred (portable/e2e debt).
