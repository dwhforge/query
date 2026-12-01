# DWHQuery — Architecture

Current layout at HEAD. Decisions live in [`docs/adr/`](../adr/); behavior contracts in [`openspec/specs/`](../../openspec/specs/). This document describes **what is implemented**, not future hosts.

## 1. Runtime shape

```text
Desktop / CLI
      │
      ▼
Application SDK
      │
      ▼
Generated RPC Contracts
      │
      ▼
Tokio Rust Host
      │
      ├── dwh-pipeline
      └── dwh-engine
```

| Layer | Path | Role |
|-------|------|------|
| Desktop host | `hosts/desktop/` | Electron main/preload/renderer; spawns Host; IPC to UI |
| CLI host | `hosts/cli/` | Node argv/JSON; no React; uses Application + node-adapter |
| Application SDK | `packages/application/` | Sequencing, composition, cancellation orchestration |
| UI | `packages/ui/` | Presentation, drafts, tabs — not domain authority |
| Contracts | `packages/contracts/` | Generated TS DTOs + Host fingerprint constants |
| Node adapter | `packages/node-adapter/` | Spawn/attach `dwh-host`, framed JSON RPC |
| Rust Host | `backend/crates/dwh-host/` | Command registry, Tokio transport, ResourceGate |
| Domain IR / compile | `backend/crates/dwh-pipeline/` | Workspace/project models, graph, SQL/dbt producers |
| Execution | `backend/crates/dwh-engine/` | DuckDB session, preview, join prepare, warehouse I/O |

Dependency direction (CI: `npm run test:architecture`):

```text
hosts/desktop → ui → application → contracts
hosts/cli     → application → contracts
hosts/*       → node-adapter → (Host process)
dwh-host → dwh-engine → dwh-pipeline
```

Forbidden: Application→UI/Electron; CLI→UI; Contracts→Application; UI→Desktop.

## 2. Rust crates

### `dwh-pipeline`

Authoritative domain IR: project/workspace, steps, graph mutations, CTE/SQL compile, dbt producers, mapping create/apply/check planning, query-edit legality, references, domain errors. No DuckDB. No Tokio. Exports domain TS via `export-ts`.

### `dwh-engine`

One in-memory DuckDB `DbSession` API: preview/describe, join prepare/diagnostics, KeyMap warehouse read/write, matching datasets/progress/publication, Postgres catalog ops, interrupt/cancel mapping. Depends on `dwh-pipeline` only.

### `dwh-host`

Local sidecar binary: framed JSON-RPC over Unix socket (default) or TCP, Tokio accept/reader/writer, `command_registry` / `command_catalog`, `HeavyScheduler`, `ResourceGate`, settings/secrets/connections I/O, LLM HTTP, wire fingerprint. Depends on `dwh-engine` + `dwh-pipeline`. Exports Host DTOs via `export-ts-host`.

**Domain authority ([ADR-0056](../adr/0056-rust-domain-authority.md)):** Rust owns models, validation, mutation legality, mapping/matching decision eligibility, semantic metrics, persistence, and concurrency. Application does not re-implement those rules.

## 3. TypeScript packages and hosts

| Package | Responsibility |
|---------|----------------|
| `@dwhforge/contracts` | Leaf generated types; `HOST_API_FINGERPRINT`, protocol/format versions |
| `@dwhforge/application` | HostClient ports, project/query/mapping/matching workflows, handshake |
| `@dwhforge/node-adapter` | `HostProcess` lifecycle + framing (CLI; Desktop main still has a parallel client — see plans) |
| `@dwhforge/ui` | React workbench; consumes Application + contracts |

**Zero manual domain mapping:** equivalent domain structures come from contracts (`ts-rs`). Residual converters require an exception-register entry ([audit](zero-manual-domain-mapping-audit.md)).

**Canonical models ([ADR-0057](../adr/0057-canonical-domain-no-dual-representation.md)):** one clean shape on wire/runtime; no automatic project document migration — only current `format_version` (6) is accepted.

## 4. RPC architecture

- **Single registry** in Rust (`command_registry` / `command_catalog`): command name, args/result types, lane flags (heavy / reader-inline / db-free / external I/O).
- **Generated contracts:** `npm run types:generate` → `packages/contracts/` + fingerprint file; CI freshness via `npm run types:check`.
- **Fingerprint handshake:** Application compares Host `host_api_info` to generated `HOST_API_FINGERPRINT` / protocol / `PROJECT_FORMAT_VERSION`.
- **Framing:** `u32` LE length + UTF-8 JSON; max request 64 MiB. Success `{id, ok:true, result}`; failure `{id, ok:false, error, error_detail?}`.
- **Structured errors:** typed `HostError` kinds (conflict, cancelled, …).
- **Tokio transport:** multi-thread runtime; accept with connection semaphore; per connection reader + writer task + serial lane; heavy work via `HeavyScheduler` (see [host concurrency](host-concurrency-model-tokio.md)).
- **Resource-scoped sync:** process-local `ResourceGate` keys; Unix `flock` for cross-process project/settings/export/matching-progress files.

## 5. Project and domain state

| Concern | Owner |
|---------|--------|
| Project IR (workspace, key maps, checks, refs) | Rust (`dwh-pipeline`); persisted by Host handlers |
| Query editing legality / graph authority | Rust domain commands; Application sequences UX |
| Mapping / Matching decisions | Rust authorize / merge / apply paths; UI drafts only |
| Application snapshots | Application holds UI/working copies; Host re-validates on mutation |
| Preview rows | Ephemeral ≤ sample/full limits; never durable project payload |

### Async acceptance (three distinct mechanisms)

1. **RPC correlation** — Framed replies carry request `id`. That associates a response with a request on the wire. It does **not** prove the Project snapshot is still current.
2. **UI / Application stale-result handling** — Controllers keep a request/operation generation (e.g. preview `requestGen`, tab ABA). When a newer operation supersedes an older one, late replies are ignored even if the RPC `id` matched an earlier call ([ADR-0031](../adr/0031-execution-lifecycle.md)).
3. **Project revision / CAS** — Mutating Host commands (notably `query_edit`) may carry `expectedRevision`. Rust accepts the edit only against that snapshot; Application `acceptQueryEditResult` also refuses applying a Host result onto a newer local Project. This is **per-command CAS**, not a global multi-resource transaction.

Limitations: cancel/supersession do not roll back committed mutations; preview cache and pending heavy lanes follow Host concurrency rules; not every read path is revision-gated.

Invariants: Workspace AST is SoT for visual editing; DuckDB SQL and dbt are projections ([ADR-0004](../adr/0004-two-way-visual-text.md) H0). Raw table data is not sent to an LLM.

## 6. Compile / export (unchanged product path)

1. Topo-order queries by Join/Append edges.  
2. Emit CTEs `q_<id>_s<i>`; preview `SELECT * FROM focus [LIMIT …]`.  
3. dbt: Load* → `stg_` (+ sources); intermediates → `int_`; focus → `mart_`.

## 7. Integrations (implemented vs future)

| Integration | Status |
|-------------|--------|
| OpenCode harness adapter | Implemented under `integrations/opencode/` ([ADR-0053](../adr/0053-opencode-harness-adapter.md)) |
| MCP Host / browser Host | **Not implemented** — Application SDK shape allows them later ([ADR-0055](../adr/0055-application-sdk-and-hosts.md)) |
| DWH Portal / DWH Compare | **Not implemented** product integrations; Portal monorepo conventions inform layout only |

## 8. Threat model (local-trust)

Quote paths/idents; never log secrets/DSN; never send preview rows to an LLM; socket mode `0600` when Unix; Host is a local sidecar, not a multi-tenant service.

## 9. Related docs

- [Host concurrency](host-concurrency-model-tokio.md)  
- [GETTING_STARTED](GETTING_STARTED.md) · [DESIGN](DESIGN.md) · [SPEC](SPEC.md)  
- Package matrix: [application-sdk-responsibility-matrix.md](application-sdk-responsibility-matrix.md)  
- Policy: [`../documentation-policy.md`](../documentation-policy.md) · Rules: [`../../rules/`](../../rules/)
