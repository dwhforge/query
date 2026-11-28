# ADR-0054 — Repository layout (backend / frontend / common / infra)

## Status

**Accepted** (2026-11-27). Updated 2026-11-28 for acceptance layout.

**Supersession note (2026-11-28):** TypeScript npm package layout and `frontend/` workspace shape are superseded by [ADR-0055](0055-application-sdk-and-hosts.md) (`packages/*`, `hosts/*`, root npm workspaces). Rust workspace under `backend/`, artifact paths (`target/`, `dist/desktop`, `dist/cli`), and Cargo `cwd=backend` rules in this ADR remain in force.

## Context

The repository mixed a Cargo workspace, a single npm package, Electron host files, generated wire contracts, and infra scripts at the monorepo root. That blocked a clean split between a shared React application and a Desktop (Electron) host, and conflicted with DWH Portal monorepo conventions needed for a future browser deployment.

## Decision

1. **Rust workspace** lives under [`backend/`](../../backend/) (`Cargo.toml`, `.cargo/`, `crates/*`). Crate names, binaries, and responsibility boundaries are unchanged. Cargo artifacts stay at repo-root [`target/`](../../target/) via `backend/.cargo/config.toml` `build.target-dir = "../target"` so Electron, CLI, and CI keep consuming `target/release/dwh-host`.

2. **Cargo configuration discovery:** agents, CI, npm scripts, Electron/E2E launchers, and type exporters run Cargo with **`cwd=backend`** (or `node frontend/scripts/cargo-in-backend.mjs …`). Using `--manifest-path backend/Cargo.toml` from the repo root alone does **not** load `backend/.cargo/config.toml` (RPATH / `target-dir`).

3. **npm workspace** is rooted at [`frontend/`](../../frontend/) with one authoritative `package-lock.json`. Packages:
   - `@dwhforge/app` — shared React application (components, state, services, platform-independent interfaces).
   - `@dwhforge/desktop` — Electron main/preload, Vite entry, desktop packaging.
   - `@dwhforge/cli` — standalone Node CLI (`dwhq`), no Electron runtime.
   - Electron E2E lives under `frontend/e2e/`; CLI/OpenCode Node tests under `frontend/tests/`.
   - Component Playwright suites live under `frontend/app/src/components/*.ui.spec.ts` with cwd-independent configs; run via `npm run test:component`.

4. **Root `package.json`** is a dependency-free command forwarder into `frontend/` only. It is not a second npm install environment.

5. **Dependency direction:** `desktop → app`, `cli → app`. The shared app **must not** depend on the desktop package. A future `frontend/browser/` may depend on `app` the same way; it is **not** implemented here.

6. **Host platform seam:** Desktop injects a `DwhHostPlatform` (same surface as historical `window.dwh`) via `setHostPlatform()` before render. Shared `bridge.ts` uses the injected platform only. IPC command names, envelopes, and HostError semantics are unchanged ([ADR-0029](0029-typed-wire-contract.md)).

7. **Wire contracts:** Rust remains authoritative. Generated TypeScript lives in [`common/contracts/typescript/`](../../common/contracts/typescript/) (`@dwhforge/contracts`). UI-only TypeScript types stay under `frontend/app`. App may re-export contracts under `types/generated/` for local import stability.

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
- ADR-0029 path references for generated TS update to `common/contracts/typescript/`.
- No permanent compatibility symlinks for obsolete root paths.

## Out of scope

Browser app, HTTP backend, Docker deployment, product feature work.

## References

- [ADR-0029](0029-typed-wire-contract.md), [ADR-0032](0032-ui-host-decomposition.md), [ADR-0053](0053-opencode-harness-adapter.md)
- AGENTS.md repository layout notes
