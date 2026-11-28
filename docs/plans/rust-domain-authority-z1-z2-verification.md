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
| TypeScript — CLI sources | **PASS** | `npm run typecheck -w @dwhforge/cli` (Z2 correction) |
| Application unit tests | **PASS** | After cancel-banner assertion update |
| UI component Playwright suites | **PASS** | After runner cwd fix |
| Rust pipeline lib tests | **PASS** | 170 |
| Rust host lib tests | **PASS** | 33 |
| CLI integration | **PASS** | `npm run cli:test` |
| Desktop production build | **PASS** | `dist/desktop/` |
| Electron Matching E2E (no Desktop) | **PASS** | `matching-advanced` + `matching-residual` (17) + `join-batch-save` (5). Root cause of prior timeouts: JOIN Find Matches routed to DatasetMatchingWorkspace (ADR-0051 fix) + SetView Details backdrop / `matching-save` span. |
| OpenCode integration | **PASS** | 7 |

## Environmental / residual blockers

1. **Do not run Electron E2E while `electron:dev` is open** — preview-lane holds and Host contention produce “Preview superseded” and long pauses.
2. **Nested `frontend/node_modules`** — Playwright copies under `frontend/` were removed; prefer deleting the leftover island (ADR-0055).
3. **X-009** — UI write-refusal messaging still local; Host remains authoritative.
4. **X-005–007** — Z3 in progress (Z3a/Z3b done; fuzzy/join/preview remain).
5. **`pg-import` Electron suite** — skips unless `DWH_PG_DSN` is set.

## Exception analysis (Z2 + Z3 start)

| Id | Action this slice |
|----|-------------------|
| X-004 | CLOSED wire duplication (GENERATE + ELIMINATE); ScanHit∘Snapshot flatten |
| X-005 | PARTIAL — caps + MatchingPlan/RetrieveResult generated |
| X-009 | Unchanged MOVE debt (messaging only) |
| Serialization | Newly required nullable plan fields filled with `null` in the wizard; no new hand mappers |

## Z3 progress

- **Z3a:** `MatchingCapsDto`, `MATCHING_CAPS` constants, `KeyMapReadResult` → `KeyMapReadResultDto`.
- **Z3b:** `MatchingPlan` + `MatchingRetrieveResult` (+ nested) exported; `DatasetMatchingPlan` aliases `MatchingPlan`.
- **Z3c:** Fuzzy / JoinTuple / `JoinKeyFuzzySuggest` + `PreviewResult`/`ColumnMetadata` generated; `hostTypes` and `pipeline.ts` re-export.
- **Z3d:** MatchingJoinSnapshot/AcquireArgs/Verified/LookupResult exported; verify/lookup `json!` structified; host tests 11/11 (`--test-threads=1`).
- **Z3f:** Join prepare/status/progress + diagnostics generated; `joinHost.ts` re-exports + format helpers.
- Command registry: keep string Host dispatch; typed Args/Result via `export_ts_host` (no parallel TS registry).
- Remaining Z3: Dataset matching, explain/near-miss, session-embedded draft aliases.
- Do not begin Phase 1.
