# Z1 regression + P2 / Z2 verification report

**Branch:** `feature/moving_to_rust`  
**Reviewed Z1 HEAD:** `6a0473e1893fcb17c0edab4d9f51c325f2a08677`  
**Scope:** P1 E2E HostClient interception; P2 ObjectKind; Z2 PgImport contracts; preview-cancel UX; regression gates.  
**Non-goals:** Z3, Phase 1, repo restructure, new runtime layers.

## Delivered

### P1 — E2E interception on HostClient adapter

- Moved preview/describe/join holds from bridge `invoke` onto `activeHostClient()` so Application `createHostOperations` shares the same interception boundary.
- Did not restore duplicate RPC implementations.
- Component runner cwd → repo root (nested Playwright dual-copy).
- Electron launch helper updated for ADR-0055 (`hosts/desktop`, hoisted Electron binary).
- E2E specs that imported deleted `frontend/app/...` now import Application matching modules / contracts.

### P2 — Residual model ownership

- `ObjectKind` generated from Rust; Application no longer maintains an independent union.
- `pipeline.ts` helpers explicitly classified as migration debt.

### Z2 — PgImport wire contracts

- Generated plan / scan / commit / diagnose / outcome / relation / binding types via `export-ts` / `export_ts_host`.
- Application + UI `pgImport` modules re-export contracts; residual messaging helpers remain X-009 debt.
- Exception register X-004 marked CLOSED for GENERATE/ELIMINATE wire duplicates.

### Follow-up UX — Preview superseded

- Mapping query preview, Mapping create describe, Join Lens parent samples, and the global query banner ignore Host cancel/supersede (ADR-0031).
- Query preview controller clears `clientError` on cancel.

## Verification results

| Gate | Result | Notes |
|------|--------|-------|
| Generated contracts freshness (`npm run types:check`) | **PASS** | |
| TypeScript — application / ui / desktop | **PASS** | `npm run typecheck` |
| TypeScript — node-adapter | **PASS** | |
| TypeScript — CLI sources | **N/A harness** | Gate is `cli:build` + `cli:test` |
| Application unit tests | **PASS** | After cancel-banner assertion update |
| UI component Playwright suites | **PASS** | After runner cwd fix |
| Rust pipeline lib tests | **PASS** | 170 |
| Rust host lib tests | **PASS** | 33 |
| CLI integration | **PASS** | `npm run cli:test` |
| Desktop production build | **PASS** | `dist/desktop/` |
| Electron E2E | **PARTIAL** | Launch fixed; full suite aborted mid-run (contended with live `electron:dev`). Early suites green; matching-residual timeouts observed before abort. Re-run required offline from interactive Desktop. |
| OpenCode integration | **PASS** | 7 |

## Environmental / residual blockers

1. **Do not run Electron E2E while `electron:dev` is open** — preview-lane holds and Host contention produce “Preview superseded” and long pauses.
2. **Nested `frontend/node_modules`** — Playwright copies under `frontend/` were removed; prefer deleting the leftover island (ADR-0055).
3. **CLI typecheck** — no workspace script; `cli:build` + `cli:test` is the gate.
4. **X-009** — UI write-refusal messaging still local; Host remains authoritative.
5. **X-005–007** — Matching / Join / Preview Host DTOs deferred to Z3 (not started).
6. **`pg-import` Electron suite** — skips unless `DWH_PG_DSN` is set.

## Exception analysis (Z2)

| Id | Action this slice |
|----|-------------------|
| X-004 | CLOSED wire duplication (GENERATE + ELIMINATE) |
| X-009 | Unchanged MOVE debt (messaging only) |
| Serialization | Newly required nullable plan fields filled with `null` in the wizard; no new hand mappers |

## Next authorized slice

Re-run Electron E2E to green without interactive Desktop, then Z3 (Matching/Join/Preview DTOs). Do not begin Phase 1.
