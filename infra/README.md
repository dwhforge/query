# Infrastructure ownership

DWHQuery is a **local desktop/CLI** product. Infrastructure here means build, packaging, dependency provisioning, CI, and developer utilities — not Docker Compose deployment environments.

Artifact locations stay fixed ([ADR-0054](../docs/adr/0054-repository-layout.md) / [ADR-0055](../docs/adr/0055-application-sdk-and-hosts.md)):

- Rust binaries → repo-root `target/` (Cargo cwd `backend/`)
- Desktop UI → `dist/desktop/`
- CLI → `dist/cli/`
- Portable pack → `dist-portable/` (when produced)

## Ownership by tree

| Tree | Owns |
|------|------|
| `infra/scripts/` | Cross-cutting CI/provisioning and package-architecture gates |
| `frontend/scripts/` | npm-invoked build, packaging, test runners, contract export, docs checks |
| `scripts/examples/` | Demo/example generation helpers (not product runtime) |
| `scripts/stress/` | Scale/stress fixtures and RPC smoke (developer utility) |
| `.github/workflows/` | CI / Pages / Release orchestration |

Physical relocation is optional. Scripts remain where callers already expect them unless ownership is clearly wrong.

## Inventory

### `infra/scripts/` — CI integration & dependency provisioning

| Script | Class |
|--------|-------|
| `check-package-architecture.mjs` | CI integration — package import edges (ADR-0055); `npm run test:architecture` |
| `ci-duckdb-pg-attach.sh` | CI integration — DuckDB Postgres attach smoke |
| `fetch-dbt-venv.sh` | Dependency provisioning — offline/local dbt venv |
| `fetch-duckdb-extensions.sh` | Dependency provisioning — DuckDB extensions |
| `sync-duckdb-lib.sh` | Dependency provisioning — native DuckDB lib sync |

### `frontend/scripts/` — build, packaging, contracts, tests

| Script | Class |
|--------|-------|
| `cargo-in-backend.mjs` | Build tooling — run Cargo with cwd `backend/` |
| `export-ts-types.sh` | Contract generation — `npm run types:generate` |
| `check-generated-types.sh` | Contract generation — `npm run types:check` |
| `vite-build-electron.mjs` | Desktop packaging — Vite Electron UI build |
| `electron-dev.mjs` | Developer utilities — `npm run electron:dev` |
| `build-desktop-host-runtime.mjs` | Desktop packaging — bundle HostProcess runtime for Electron |
| `pack-portable-electron.mjs` | Desktop packaging — portable pack |
| `verify-portable-runtime.mjs` | Desktop packaging — portable runtime check |
| `build-dwhq-cli.mjs` | CLI packaging — `dwhq` bundle |
| `verify-dist-independence.mjs` | CI integration — Desktop/CLI artifact isolation |
| `run-unit-tests.mjs` | Test orchestration — `npm run test:unit` |
| `run-component-tests.mjs` | Test orchestration — Playwright components |
| `run-electron-e2e.mjs` | Test orchestration — Electron E2E |
| `test-ux-docs.mjs` | Developer utilities / CI-capable — docs link & asset verification |
| `prepare_examples.sh` | Example generation — fixture prep |
| `install-opencode-dwhquery.mjs` | Developer utilities — OpenCode adapter install |
| `run-opencode-dwhquery-web.mjs` | Developer utilities — OpenCode web launch |
| `capture-website-shots.mjs` / `run-website-capture.mjs` | Developer utilities — marketing/site captures |

### `scripts/` — examples & stress

| Path | Class |
|------|-------|
| `scripts/examples/*` | Example generation / demo runners |
| `scripts/stress/*` | Developer utilities — large fixture generation, benchmarks, RPC smoke |

### `.github/workflows/`

| Workflow | Class |
|----------|-------|
| `ci.yml` | CI integration — architecture, typecheck, unit, component, CLI, OpenCode, dist independence, build, Rust |
| `pages.yml` | CI integration — documentation/site pages |
| `release.yml` | CI integration — release packaging |

## Common developer entrypoints

```bash
npm ci
npm run host:build
npm run electron:dev
npm run build
npm run test:architecture
npm run types:check
npm run test:unit
npm run cli:test
node frontend/scripts/test-ux-docs.mjs
```

Verification policy: [`rules/workflows/verification.md`](../rules/workflows/verification.md).
