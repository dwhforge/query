# ADR-0054 — Repository layout (backend / frontend / common / infra)

## Status

**Accepted** (2026-11-27).

## Context

The repository mixed a Cargo workspace, a single npm package, Electron host files, generated wire contracts, and infra scripts at the monorepo root. That blocked a clean split between a shared React application and a Desktop (Electron) host, and conflicted with DWH Portal monorepo conventions needed for a future browser deployment.

## Decision

1. **Rust workspace** lives under [`backend/`](../../backend/) (`Cargo.toml`, `.cargo/`, `crates/*`). Crate names, binaries, and responsibility boundaries are unchanged. Cargo artifacts stay at repo-root [`target/`](../../target/) via `backend/.cargo/config.toml` `build.target-dir = "../target"` so Electron, CLI, and CI keep consuming `target/release/dwh-host`.

2. **npm workspace** is rooted at [`frontend/`](../../frontend/) with packages. A minimal repo-root [`package.json`](../../package.json) remains only as an ESM/`@playwright/test` marker for root `e2e/` (not the application workspace). Workspace packages:
   - `@dwhforge/app` — shared React application (components, state, services, platform-independent interfaces).
   - `@dwhforge/desktop` — Electron main/preload, Vite entry, desktop packaging.
   - `@dwhforge/cli` — standalone Node CLI (`dwhq`), no Electron runtime.

3. **Dependency direction:** `desktop → app`, `cli → app`. The shared app **must not** depend on the desktop package. A future `frontend/browser/` may depend on `app` the same way; it is **not** implemented here.

4. **Host platform seam:** Desktop injects a `DwhHostPlatform` (same surface as historical `window.dwh`) via `setHostPlatform()` before render. Shared `bridge.ts` uses the injected platform only. IPC command names, envelopes, and HostError semantics are unchanged ([ADR-0029](0029-typed-wire-contract.md)).

5. **Wire contracts:** Rust remains authoritative. Generated TypeScript lives in [`common/contracts/typescript/`](../../common/contracts/typescript/) (`@dwhforge/contracts`). UI-only TypeScript types stay under `frontend/app`. App may re-export contracts under `types/generated/` for local import stability.

6. **CLI:** Source under `frontend/cli/`; artifact remains repo-root `dist/dwhq.mjs`. OpenCode integration stays under [`integrations/opencode/`](../../integrations/opencode/).

7. **Infrastructure scripts** for DuckDB/dbt/CI host support live under [`infra/scripts/`](../../infra/scripts/). Frontend build/test/pack scripts live under `frontend/scripts/`. Docker images/Compose are out of scope.

8. **Unchanged at repo root (shared assets):** `docs/`, `openspec/`, `fixtures/`, `extensions/`, `examples/`, `tests/`, `e2e/`, `website/`, `dist/`, `dist-portable/`.

## Consequences

- Agents and CI use `cargo --manifest-path backend/Cargo.toml` (or `cd backend`) and `cd frontend && npm …`.
- Path joins from crates to fixtures/extensions/dbt/contracts gained one `../` level.
- ADR-0029 path references for generated TS update to `common/contracts/typescript/`.
- No permanent compatibility symlinks for obsolete root paths.

## Out of scope

Browser app, HTTP backend, Docker deployment, product feature work.

## References

- [ADR-0029](0029-typed-wire-contract.md), [ADR-0032](0032-ui-host-decomposition.md), [ADR-0053](0053-opencode-harness-adapter.md)
- AGENTS.md repository layout notes
