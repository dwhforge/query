# ADR-0055 — Application SDK and Host architecture

## Status

**Accepted** (2026-11-28). Supersedes the npm-package shape of [ADR-0054](0054-repository-layout.md) for TypeScript layout; Rust workspace placement from ADR-0054 remains.

## Context

ADR-0054 split `backend/`, `frontend/{app,desktop,cli}`, and `common/contracts`. The CLI still depended on `@dwhforge/app` (React package) for Query Editing and pipeline types. Application workflows, Host transport, UI, and wire contracts remained coupled enough that a future MCP Host (Streamable HTTP) or browser host would either duplicate logic or pull React. Global `setHostPlatform()` blocks independent Application instances.

Baseline: `feature/repository-layout` @ `abfe796d254bcdde4992542fe1cb95699f15d221`.

## Decision

### Packages vs Hosts

| Kind | Path | Package | Role |
|------|------|---------|------|
| Package | `packages/application/` | `@dwhforge/application` | Platform-independent application operations and workflows |
| Package | `packages/contracts/` | `@dwhforge/contracts` | Generated wire DTOs (Rust authoritative) |
| Package | `packages/node-adapter/` | `@dwhforge/node-adapter` | Rust Host process lifecycle + framed RPC (Node) |
| Package | `packages/ui/` | `@dwhforge/ui` | React components, hooks, workbench state, presentation |
| Host | `hosts/desktop/` | `@dwhforge/desktop` | Electron main/preload/renderer bootstrap, packaging |
| Host | `hosts/cli/` | `@dwhforge/cli` | Argv, JSON I/O, exit codes, CLI policies |
| Future | `hosts/mcp/`, `hosts/browser/` | — | Not implemented |

npm Workspace moves to the **repository root** (`packages/*`, `hosts/*`). One lockfile. Cargo workspace stays under `backend/` (ADR-0054).

### Dependency direction (enforced in CI)

```text
Desktop ──► UI ───────────────┐
Browser ──► UI ───────────────┤
                              ▼
CLI / MCP ────────────► Application
                              ▲
                              │
                              ▼
                          Contracts

Node Adapter ──► (implements HostClient ports; no workflows)
Hosts compose packages and inject concrete ports.
```

Forbidden: Application→UI/React/Electron/MCP/Node/browser APIs; UI→Desktop; CLI→UI/Electron; Contracts→application; circular packages.

### Application SDK responsibilities

Orchestration and interoperability only ([ADR-0056](0056-rust-domain-authority.md) owns domain semantics):

- Sequencing query-edit / graph / mapping / matching **workflows** against Host commands (not re-implementing legality).
- Project document I/O orchestration at the Application boundary (Rust validates CURRENT format).
- Matching Basic/Advanced review/decision/commit **orchestration** (eligibility and merge classify are Rust).
- Mapping create/apply/save orchestration separable from editor chrome.
- Diagnostics result presentation helpers (not panel hooks).
- Explicit `HostClient` (and narrow ports) via DI — no mandatory native dialogs.

### Rust Backend responsibilities

Domain models, validation, graph mutations, mapping/matching decision eligibility, computation, DuckDB execution, transactional persistence, authoritative concurrency ([ADR-0056](0056-rust-domain-authority.md)).

### Contracts ownership

Rust remains SoT for generated wire types. Generated TS lives in `packages/contracts/`. Application-owned and UI view models stay out of Contracts.

### Node Adapter

Extract CLI `LocalHost` (spawn, readiness, length-prefixed JSON RPC, timeouts, cleanup). Explicit `DWHQ_HOST_BIN` / resource paths. No unrestricted RPC CLI command. Electron may reuse adapter where risk is low; otherwise document remaining duplication.

### Platform-specific interfaces

Desktop-only: file dialogs, reveal-in-folder, window actions. These must not be required by Application. Split `invoke` (`HostClient`) from desktop chrome ports.

### Application state ownership

Callers own project/workspace snapshots. Services take explicit context; no global current project. Migrate away from singleton `setHostPlatform()` for headless/multi-instance paths (compat shim allowed during migration).

### Runtime execution model

Application runs **in-process** with its host. No extra processes, IPC hops, HTTP, or serialization layers from this extraction. Existing Desktop/CLI Host lifecycle preserved.

### Future MCP (Streamable HTTP)

MCP Host will call Application SDK + Node Adapter directly — not CLI as a subprocess. This ADR forbids architecture that assumes one global platform or React construction for tools. MCP itself is out of scope.

### Performance constraints

No additional Host startups per operation, wrapper chains, or heavyweight DI frameworks. Regressions measured against baseline fixtures are defects.

### Migration

Prefer mechanical moves of already-pure modules; decompose bridge/platform and App.tsx orchestration incrementally. Preserve product behavior and wire/CLI contracts.

## Consequences

- Update AGENTS.md paths: `packages/`, `hosts/`, root `npm ci`.
- ADR-0054 §3–7 TypeScript layout superseded by this ADR; artifact paths `dist/desktop`, `dist/cli`, `target/` unchanged.
- Architecture dependency checks run in CI (not docs-only).
- CLI depends on `@dwhforge/application` + `@dwhforge/node-adapter` + `@dwhforge/contracts`, not `@dwhforge/ui`.
- **Domain authority:** [ADR-0056](0056-rust-domain-authority.md) supersedes this ADR **only** where Application SDK responsibilities assigned authoritative domain semantics to TypeScript. Package layout, hosts, and dependency direction from this ADR remain.



## Implementation status (2026-11-28 completion pass)

Completed on `feature/application-sdk`:

- Root npm workspaces `packages/*` + `hosts/*`; CLI no longer depends on UI.
- `@dwhforge/application`: Query Editing, pipeline/pgImport models, project lifecycle helpers, Matching (leaves + Basic/Advanced/review/commit/LLM with injected Host ports), KeyMap / mappingCreate / mappingChecks, join diagnostics + query preview controllers, `createApplication({ host })` + `createHostOperations`, HostRpcError/unpack helpers.
- Join Lens pure libs (`joinLens*`, `matchingCaps`) and Matching/Join wire types live under Application; UI keeps thin shims + React hooks.
- `@dwhforge/node-adapter`: hardened `HostProcess` lifecycle (idempotent close, failed-start cleanup, structured `error_detail`, start re-entrancy guard).
- Contracts: opaque wire placeholders — **no** Application/UI imports.
- Architecture gate scans package.json **and** source imports (with `--self-test` negative proofs).
- UI bridge: optional `setBridgeHostClient` for explicit HostClient; platform singleton remains UI bootstrap compat.
- CLI validate/preview/diagnose/export delegate through Application host operations.

Remaining limitations:

- Electron main still duplicates framed RPC (documented; optional unify onto Node Adapter).
- Global `setHostPlatform` still used by Desktop renderer path; headless paths must use `createApplication` / `setBridgeHostClient`.
- Some editor chrome / React hooks and bridge RPC wrappers remain in UI by design.

## Out of scope

MCP/browser/HTTP/Docker, Matching algorithm or UI redesign, RPC protocol change, product features.

## References

- [ADR-0054](0054-repository-layout.md), [ADR-0029](0029-typed-wire-contract.md), [ADR-0032](0032-ui-host-decomposition.md), [ADR-0052](0052-matching-relationship-workbench.md), [ADR-0053](0053-opencode-harness-adapter.md), [ADR-0056](0056-rust-domain-authority.md)
- OpenSpec change `openspec/changes/application-sdk/`
- Domain migration OpenSpec: `openspec/changes/rust-domain-authority/`
