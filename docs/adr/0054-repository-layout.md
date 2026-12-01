# ADR-0054 — Repository layout (backend / frontend / common / infra)

## Status

**Accepted** (2026-11-27). Updated 2026-11-28 for acceptance layout.

**Supersession note (2026-11-28):** TypeScript npm package layout and `frontend/` workspace shape are superseded by [ADR-0055](0055-application-sdk-and-hosts.md) (`packages/*`, `hosts/*`, root npm workspaces). Rust workspace under `backend/`, artifact paths (`target/`, `dist/desktop`, `dist/cli`), and Cargo `cwd=backend` rules in this ADR remain in force.

## Context

The repository mixed a Cargo workspace, a single npm package, Electron host files, generated wire contracts, and infra scripts at the monorepo root. That blocked a clean split between a shared React application and a Desktop (Electron) host, and conflicted with DWH Portal monorepo conventions needed for a future browser deployment.

## Decision

1. **Rust workspace** lives under [`backend/`](../../backend/) (`Cargo.toml`, `.cargo/`, `crates/*`). Crate names, binaries, and responsibility boundaries are unchanged. Cargo artifacts stay at repo-root [`target/`](../../target/) via `backend/.cargo/config.toml` `build.target-dir = "../target"` so Electron, CLI, and CI keep consuming `target/release/dwh-host`.

2. **Cargo configuration discovery:** agents, CI, npm scripts, Electron/E2E launchers, and type exporters run Cargo with **`cwd=backend`** (or `node frontend/scripts/cargo-in-backend.mjs …`). Using `--manifest-path backend/Cargo.toml` from the repo root alone does **not** load `backend/.cargo/config.toml` (RPATH / `target-dir`).

3. **npm layout (historical in this ADR; authoritative detail in [ADR-0055](0055-application-sdk-and-hosts.md)):** packages live under `packages/{application,ui,contracts,node-adapter}/` and hosts under `hosts/{desktop,cli}/` with a **root** npm workspace + lockfile. Electron E2E remains under `frontend/e2e/`; CLI/OpenCode Node tests under `frontend/tests/`. Component Playwright suites run via `npm run test:component`.

4. **Root `package.json`** forwards developer commands (`npm run …`) and hosts the workspace. It is not a second install environment beyond the single root lockfile.

5. **Dependency direction:** see ADR-0055 (Desktop→UI→Application→Contracts; CLI→Application; CLI must not depend on UI). Enforced by `npm run test:architecture`.

6. **Host platform seam:** Desktop injects a host platform for the renderer (historical `window.dwh` / `setHostPlatform` evolution). IPC command names, envelopes, and HostError semantics remain as in [ADR-0029](0029-typed-wire-contract.md).

7. **Wire contracts:** Rust remains authoritative. Generated TypeScript lives in [`packages/contracts/`](../../packages/contracts/) (`@dwhforge/contracts`).

8. **Build artifacts (independent):**
   - Desktop UI → `dist/desktop/`
   - CLI → `dist/cli/dwhq.mjs`
   - Portable pack → `dist-portable/` (runtime still flattens UI into pack-local `dist/` for compatible Electron resolution)
   Desktop builds must not delete CLI artifacts and vice versa (`npm run test:dist-independence`).

9. **OpenCode** integration stays under [`integrations/opencode/`](../../integrations/opencode/); install/launch scripts under `frontend/scripts/`.

10. **Infrastructure scripts** for DuckDB/dbt/CI host support live under [`infra/scripts/`](../../infra/scripts/). Frontend build/test/pack scripts live under `frontend/scripts/`. Docker images/Compose are out of scope.

11. **Unchanged at repo root (shared assets):** `docs/`, `openspec/`, `fixtures/`, `extensions/`, `examples/`, `website/`, `dist/`, `dist-portable/`.

## Consequences

- Prefer `(cd backend && cargo …)` over `--manifest-path` from the repo root.
- Prefer `(cd frontend && npm …)` or root forwarder scripts.
- Path joins from crates to fixtures/extensions/dbt/contracts gained one `../` level.
- ADR-0029 path references for generated TS update to `packages/contracts/`.
- No permanent compatibility symlinks for obsolete root paths.

## Out of scope

Browser app, HTTP backend, Docker deployment, product feature work.

## References

- [ADR-0029](0029-typed-wire-contract.md), [ADR-0032](0032-ui-host-decomposition.md), [ADR-0053](0053-opencode-harness-adapter.md)
- AGENTS.md repository layout notes
