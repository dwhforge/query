# Repository layout acceptance report (ADR-0054)

Branch: `feature/repository-layout` @ `72e93ae`  
Reviewed baselines: layout migration `9038cbf`; product `3f108b0535f6c1011124e4ac16ab15491bb8a000` (matching_progress)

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
| Component Playwright | `frontend/app/vite.component.config.ts` + cwd-independent harnesses; `npm run test:component` includes FindRight + Matching + Candidates by default. |
| Matching UI coverage (P1) | `MatchingWorkspace.ui.spec.ts` / `MatchingWorkflow.ui.spec.ts` adapted to MatchingSetView (Details `aria-pressed`, set write / bulk). No unconditional skip; default gate cannot succeed by excluding them. Suite shortened (2-key / 1&5-field) → ~24–28s. |
| App ↛ desktop | App CSS `@source` scans app only; desktop imports `@dwhforge/app/index.css`. |
| Fixture paths | Rust `include_str` + Electron specs updated for `frontend/e2e/` and `../fixtures/labs`. |
| Portable acceptance | `frontend/scripts/verify-portable-runtime.mjs` + `npm run test:portable` copies pack outside repo, starts host, runs preview. |
| UX docs links | `docs/stabilization/UX_IMPACT_REPORT.md` e2e links → `frontend/e2e/electron/`; `test-ux-docs.mjs` root = repo. |
| Extensions fetch | Fixed corrupted `ROOT=` in `infra/scripts/fetch-duckdb-extensions.sh` (layout merge damage). |

## Verification results (2026-11-28, post Matching restore)

Environment: Linux, Node 20.20.2, rustup stable cargo. Unset `CARGO_TARGET_DIR` for Cargo.

| Gate | Result |
|------|--------|
| TypeScript typecheck | Pass |
| Frontend unit tests | Pass |
| Component Playwright (`test:component`) | Pass — FindRight + Matching **36** (~27s) + JoinLensCandidates **23** (~15s) |
| Matching-only suite after plan-collapse speed fix | Pass — 36 / ~24s, EXIT 0 |
| Rust `dwh-pipeline --lib` | Pass (prior run) |
| Rust `dwh-host --lib` | Pass (prior run) |
| Rust `dwh-engine` `matching_progress::…checkpoint_restores…` | **Pass** — unique temp root (stale `/tmp` collision) + finish-after-`no_target` (defer cannot finish) |
| Electron `workspace-tabs` | **Pass (5/5)** — open MatchingWorkspace via `targetMapId` (Dataset Matching is default without JOIN/map) |
| Desktop / CLI dist independence | Pass |
| CLI fake-host tests | Pass |
| OpenCode integration tests | Pass (7) |
| UX docs link check (`test-ux-docs.mjs`) | Pass (after e2e path fix) |
| Portable runtime outside repo (`test:portable`) | Pass — pack copied under `/tmp`, host ready + query preview |
| CI workflow gates | `typecheck`, `test:unit`, `test:component`, `cli:test`, `opencode:test`, `test:dist-independence`; rust-cache `backend -> ../target`; `unset CARGO_TARGET_DIR` |

## Environment blockers

- **Snap cargo** (`/snap/bin/cargo`) fails in this environment; use rustup toolchain on `PATH`.
- **Sandbox `CARGO_TARGET_DIR`**: Cursor agent sandbox injects a temp target dir; scripts now unset it.
- **Sandbox TCP**: Node CLI fake-host tests hang under restricted sandbox; pass with full permissions.
- **Playwright browsers**: first run needs `npx playwright install`.

## Matching UI notes (post-fix)

1. **Basic** Find Matches → `MatchingSetView` (set-first). Electron Basic helpers use SetView row/write/bulk testids; Advanced residual lookup stays on LeftExplorer until migrated.
2. **Dataset Matching** is the default tab when there is no JOIN binding / target map; JOIN-bound and map-targeted sessions still open MatchingWorkspace.
3. Component Matching suite: **36 passed ~30s**. `matching_progress` unit tests: **3 passed**.

## Obsolete-path audit (residual)

- Live code/CI: layout paths OK (`frontend/`, `backend/`, `dist/desktop|cli`, `infra/scripts`).
- Historical docs/openspec still say bare `crates/dwh-*` or pre-move `src/app` — narrative/archive only; not gate-breaking.
- Fixed: UX e2e links; corrupted `fetch-duckdb-extensions.sh` ROOT line.

## Commands

```bash
(cd frontend && npm ci)
(cd frontend && npm run typecheck && npm run test:unit && npm run test:component)
unset CARGO_TARGET_DIR
(cd backend && cargo test -p dwh-pipeline --lib && cargo test -p dwh-host --lib)
(cd frontend && npm run types:check && npm run build && npm run test:dist-independence)
(cd frontend && npm run cli:test && npm run opencode:test)
(cd frontend && npm run test:portable)   # requires existing dist-portable pack
ELECTRON_DISABLE_SANDBOX=1 xvfb-run -a npm run test:e2e:electron --prefix frontend
(cd frontend && npm run electron:pack)
(cd frontend && npm run capture:website)
DWHQ_RUN_REAL_E2E=1 node --test frontend/tests/dwhq-sales-e2e.spec.mjs
```
