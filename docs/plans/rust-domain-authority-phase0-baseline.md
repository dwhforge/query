# Phase 0 baseline — Rust domain authority

Captured **before** HostClient / strong-contract runtime edits on branch `feature/moving_to_rust`.

| Field | Value |
|-------|--------|
| Baseline commit | `9b58af157ae03ecf024b0ba5725a0096a7f94657` |
| Machine | Linux (agent workspace); same-machine pairing required for final comparison |
| Date | 2026-11-28 |

## Gates (pre-edit)

| Gate | Result | Wall time |
|------|--------|-----------|
| `npm run test:architecture` | OK | ~191 ms |
| `npm run typecheck` | OK (application + ui + desktop) | ~17.0 s |
| `npm run test:unit` | OK | ~4.0 s |
| `npm run types:check` | not re-run at capture (CI contract freshness; run in Phase 0 report) | — |
| `npm run cli:test` / Electron e2e / portable | **Deferred** — track as Application SDK acceptance debt; portable Electron not re-run this session | blocker/debt |

## Startup / CLI warm

`dist/cli/dwhq.mjs --help` ×7 (warm, ms): `34 36 37 33 38 38 34` → median **36 ms**.

Host binary present: `target/debug/dwh-host` (dated build may be stale vs current sources — rebuild before HostProcess fixture timings in final report).

## RPC surface inventory (static)

| Surface | Count |
|---------|-------|
| UI `bridge.ts` exported functions | 87 |
| Application `hostOperations` methods | 16 |

Decoded-payload risk (known): `createInvoker` + `unpackInvokeReply` mis-treat top-level domain `{ok,log}` when HostClient already returns decoded payloads (Node Adapter path).

## Paired fixture methodology (for final Phase 0 + later slices)

Identical fixtures and Host binary rebuild on the same machine. Record for each scenario: wall p50/p95 or n-run list, RPC invoke count, request+response JSON bytes, peak RSS if available.

| Scenario | Fixture / path | Notes |
|----------|----------------|-------|
| Query Editing responsiveness | Application unit ops (`queries/operations`, `service`) + synthetic project | Pure TS today; Host RPC not on every keystroke |
| Query Preview | Lab / sample project via CLI `preview` or HostProcess `preview_workspace` | Count invokes + bytes |
| JOIN diagnostics | Same project, `join_diagnostics` | |
| Matching Commit | Matching unit fixtures + Host `matching_accept_draft` / `matching_plan_commit` spy counts | Phase 1b will re-bench 10/100/1000 |
| Mapping Save | KeyMap unit + `write_key_map` Host path | |
| Startup | CLI `--help` warm median; desktop cold start when portable gate available | |
| Peak memory | `ps` RSS around HostProcess preview / matching when measured | |

Opaque contracts still five `unknown` aliases in `packages/contracts/opaqueWire.ts` at this baseline.

## Node Adapter / portable debt (carry-forward)

- Electron main still duplicates framed RPC (not unified onto Node Adapter).
- Portable Electron acceptance: not executed at baseline; must appear in Phase 0 report as run or documented blocker.
- HostProcess lifecycle: prior hardening present; do not regress start/close semantics.
