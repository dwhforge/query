# Z1 Wire-as-document — implementation report

**Branch:** `feature/moving_to_rust`  
**Basis:** Audit approved @ `433c5d3` + plan corrections + priority stack (ADR-0056).  
**Phase 1:** still suspended until Z1 acceptance.

## Done

- Application Project IR re-exported from `@dwhforge/contracts` (no parallel SoT).
- Deleted `packages/application/src/wire/toWire.ts` and recursive converters.
- Deleted TypeScript `migrateProject` domain migration; Host/Rust load-save owns document migration.
- Exported Rust-owned `PROJECT_FORMAT_VERSION` + Serde default fixtures via `export-ts` → `packages/contracts/constants.ts`.
- `emptyProject` / `emptyKeyMap` / `emptyS3Params` consume generated constants/fixtures (not hand-mirrored literals).
- Dirty-delta types re-exported from contracts; pg registry from contracts (plan/scan still handwritten until Z2).
- Bridge `preview` / `describe` / `save` reuse Application `createHostOperations`.
- Electron e2e runner UI build `cwd` fixed to repo root.
- ADR-0056 / OpenSpec / plan: legacy compatibility is **not** a constraint; priority stack recorded.

## Verification

- `npm run typecheck` (application + ui + desktop): **pass**
- Unit suite: run after commit as available
- Electron e2e / portable: harness fixed; full run still unpaid debt

## Residual exceptions (not closed in Z1)

| Id | Status |
|----|--------|
| X-001 / X-002 / X-003 / X-010 | Closed by Z1 |
| X-004 plan/scan DTOs | GENERATE in Z2 |
| X-005–007 Matching/Join/Preview | GENERATE in Z3 |
| X-011 session containers | Retain shell; domain embeds → contracts |
| X-012–014 | Retain with justification (presentation / transport / client-proposed ids) |
| X-008 migrate | Closed (TS migrate removed) |
| X-009 UI write gates | MOVE deferred (not Z1) |

## Non-goals respected

No Phase 1 domain migration; no repo restructure; no new codegen framework; no UUID-only RPC.
