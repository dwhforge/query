# Repository layout acceptance report (ADR-0054)

Branch: `feature/repository-layout`  
Reviewed baseline: `9038cbf3c5a59873f6114d36e43cbac0f079c9c5`

## Architecture (unchanged)

Keep ADR-0054 layout: `backend/`, `frontend/{app,desktop,cli,e2e,tests,scripts}`, `common/contracts`, `infra/scripts`. No browser/HTTP/Docker product work.

## Fixes delivered

| Gate | Change |
|------|--------|
| Cargo `.cargo` discovery | Cargo entrypoints use `cwd=backend` (`cargo-in-backend.mjs`, CI, release, npm `host:build`, E2E, types export, examples, VS Code). Scripts unset `CARGO_TARGET_DIR` so agent sandboxes cannot bypass `target-dir = "../target"`. |
| Independent artifacts | `dist/desktop/` + `dist/cli/`; portable pack flattens desktop → pack `dist/`; `npm run test:dist-independence`. |
| Website capture | `frontend/scripts/run-website-capture.mjs` + `capture-website-shots.mjs` resolve website/E2E helpers, build with backend cwd, write under `website/assets/features/`. |
| OpenCode | Install/tests/docs use `dist/cli/dwhq.mjs` and `frontend/scripts/*`. |
| Single npm workspace | Authoritative lockfile `frontend/package-lock.json`; root `package.json` is dependency-free forwarder; E2E under `frontend/e2e/`. |
| Component Playwright | `frontend/app/vite.component.config.ts` + cwd-independent harnesses; `npm run test:component`. |
| App ↛ desktop | App CSS `@source` scans app only; desktop imports `@dwhforge/app/index.css`. |
| Fixture paths | Rust `include_str` + Electron specs updated for `frontend/e2e/` and `../fixtures/labs`. |

## Verification results (2026-11-28)

Environment: Linux, Node 20, rustup stable cargo (avoid `/snap/bin/cargo`). Unset `CARGO_TARGET_DIR` for Cargo.

| Gate | Result |
|------|--------|
| `frontend && npm ci` | Pass |
| TypeScript typecheck | Pass |
| Frontend unit tests | Pass |
| Component Playwright (`test:component`) | Pass (FindRight 13, MatchingSetView 1, JoinLensCandidates 23) |
| Rust `dwh-pipeline --lib` | Pass (170) |
| Rust `dwh-host --lib` | Pass (33) |
| Rust `dwh-engine --lib` | **1 pre-existing fail**: `matching_progress::…checkpoint_restores…` |
| Generated contract freshness | Pass |
| Desktop production build | Pass → `dist/desktop/` |
| Dist independence CLI↔Desktop | Pass |
| CLI fake-host tests | Pass (requires non-sandboxed localhost TCP) |
| OpenCode integration tests | Pass (7) |
| Host RPATH / DuckDB beside binary | Pass (`RUNPATH [$ORIGIN]`, `target/release/libduckdb.so`) |
| Electron E2E `workspace-tabs` | 4 pass / **1 product fail** (MatchingSetView vs `matching-apply-plan` expectations) |
| Website capture `--only create-mapping` | Pass (PNG written) |
| Portable pack | Pass (`dist-portable/…`, `libduckdb.so` via `$ORIGIN`) |
| Real CLI DuckDB e2e | Pass (CSV→JOIN→GroupBy→preview→dbt export) |

## Environment blockers

- **Snap cargo** (`/snap/bin/cargo`) fails in this environment; use rustup toolchain on `PATH`.
- **Sandbox `CARGO_TARGET_DIR`**: Cursor agent sandbox injects a temp target dir; scripts now unset it.
- **Sandbox TCP**: Node CLI fake-host tests hang under restricted sandbox; pass with full permissions.
- **Playwright browsers**: first run needs `npx playwright install`.

## Pre-existing failures (not layout regressions)

1. `dwh-engine` `matching_progress::tests::checkpoint_restores_materialized_evidence_reviews_and_publication_ledger` — optimistic concurrency message on resume.
2. LeftExplorer component suites (`MatchingWorkspace.ui.spec.ts`, `MatchingWorkflow.ui.spec.ts`) — skipped with reason: MatchingSetView replaced explorer rows after `basicRun`. Still discoverable via `MatchingExplorer.playwright.config.ts`.
3. Some Electron Matching journeys still assume pre-SetView chrome (`matching-apply-plan` visibility / unavailable copy).

## Commands

```bash
(cd frontend && npm ci)
(cd frontend && npm run typecheck && npm run test:unit && npm run test:component)
unset CARGO_TARGET_DIR
(cd backend && cargo test -p dwh-pipeline --lib && cargo test -p dwh-host --lib)
(cd frontend && npm run types:check && npm run build && npm run test:dist-independence)
(cd frontend && npm run cli:test && npm run opencode:test)
ELECTRON_DISABLE_SANDBOX=1 xvfb-run -a npm run test:e2e:electron --prefix frontend
(cd frontend && npm run electron:pack)
(cd frontend && npm run capture:website)
DWHQ_RUN_REAL_E2E=1 node --test frontend/tests/dwhq-sales-e2e.spec.mjs
```
