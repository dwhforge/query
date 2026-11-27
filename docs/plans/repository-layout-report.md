# Repository layout unification — implementation report

**Branch:** `feature/repository-layout`  
**Baseline:** `feature/matching_redesign` @ `3f108b0535f6c1011124e4ac16ab15491bb8a000`  
**ADR:** [ADR-0054](../adr/0054-repository-layout.md)

## Actual tree (implemented)

```text
backend/                 Cargo workspace + .cargo + crates/
frontend/
  app/                   @dwhforge/app (shared React)
  desktop/               @dwhforge/desktop (Electron + Vite)
  cli/                   @dwhforge/cli (dwhq source)
  scripts/               FE/build/e2e/types/cli/opencode helpers
  package.json           npm workspaces root
common/contracts/typescript/   @dwhforge/contracts (ts-rs)
infra/scripts/           duckdb/dbt/ci host scripts
integrations/opencode/
docs/ openspec/ fixtures/ examples/ tests/ e2e/ website/
extensions/ third_party/
target/ dist/ dist-portable/   (artifact locations preserved at repo root)
```

Empty `infra/images|compose|environments` and `frontend/browser/` were **not** created.

## Architectural decisions

- Rust workspace under `backend/`; `build.target-dir = "../target"`.
- npm workspaces under `frontend/`; dependency direction `desktop → app`, `cli → app`.
- Minimal platform seam: `setHostPlatform()` / `getHostPlatform()`; desktop wires `window.dwh`.
- Wire contracts in `common/contracts/typescript/`; Rust remains SoT.
- CLI artifact remains `dist/dwhq.mjs`; OpenCode under `integrations/opencode/`.

## Deviations

| Proposal | Actual | Why |
|----------|--------|-----|
| Empty infra image/compose dirs | Omitted | Speculative; Docker is follow-up |
| `frontend/browser/` | Omitted | Explicitly out of scope |
| Root `package.json` | Minimal marker + Playwright for `e2e/` | App workspaces stay in `frontend/`; root only provides `"type":"module"` + `@playwright/test` resolution for repo-root e2e specs |

| Contracts as npm workspace member | `file:` dependency | Workspace packages cannot live outside `frontend/` |
| App `types/generated/` | Thin re-exports of contracts | Keeps existing relative imports stable |

## Build / launch commands

```bash
(cd frontend && npm ci)
cargo build --manifest-path backend/Cargo.toml -p dwh-host --release
./infra/scripts/sync-duckdb-lib.sh
(cd frontend && npm run electron:dev)

(cd frontend && npm run build)          # → dist/
(cd frontend && npm run cli:build)      # → dist/dwhq.mjs
(cd frontend && npm run types:generate)
(cd frontend && npm run electron:pack)
```

## Verification

| Gate | Result |
|------|--------|
| `frontend` npm install | Pass |
| TypeScript typecheck (app + desktop) | Pass |
| Unit tests (`npm run test:unit`) | Pass |
| Production Vite build | Pass → `dist/` |
| Rust `dwh-pipeline` / `dwh-host` lib tests | Pass |
| Rust `dwh-engine` lib tests | 146 pass; **1 baseline failure** (see below) |
| `types:check` | Pass |
| CLI build + contract test | Pass |
| Portable Electron pack | Pass |
| Electron E2E smoke | Pass (`mapping-create` scenario 1) |
| App → desktop imports | None |
| Obsolete path audit | Docs/comments still mention old paths in historical ADR/OpenSpec archives; live scripts/CI updated |

### Baseline failure (not introduced by this refactor)

`dwh-engine` `matching_progress::tests::checkpoint_restores_materialized_evidence_reviews_and_publication_ledger` fails on **both** this branch and `feature/matching_redesign` (concurrency / finish-review assertion). Documented; not fixed here.

## Remaining limitations / risks

- Historical ADR/OpenSpec text still cites `src/types/generated/` and root `scripts/fetch-*` in archived change notes.
- Electron/CLI must resolve monorepo root vs portable pack root carefully (`REPO_ROOT` in `electron/main.mjs`).
- Component Playwright harnesses assume `cwd` under `frontend/app` for `./src/...` resolves.
- Full Electron E2E suite is environment-sensitive (GPU/sandbox); pack + host resolution verified separately.

## Final commit

`f73ef8bfeb0bb9e828bbc74b8f529d66f8dd5c86` — `refactor: unify repository layout and separate frontend application from desktop host`
