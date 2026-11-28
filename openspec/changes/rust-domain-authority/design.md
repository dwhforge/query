# Design: Rust domain authority migration

Companion audit: [`docs/plans/rust-domain-migration-audit.md`](../../../docs/plans/rust-domain-migration-audit.md).  
Decision: [ADR-0056](../../../docs/adr/0056-rust-domain-authority.md). Layout: [ADR-0055](../../../docs/adr/0055-application-sdk-and-hosts.md).

## Principles

1. **Responsibility first** — place logic by owner (Rust domain / TS orchestration / UI presentation), not by “small pure helper stays in TS.”
2. **Reuse before rewrite** — call existing `dwh-pipeline` / `dwh-engine` symbols; reconcile golden fixtures when TS and Rust disagree; only add domain ops where Rust has no equivalent.
3. **Coarse RPC** — one typed command per cohesive mutation; private helpers stay inside crates, not as Host methods.
4. **Draft ≠ durable** — UI may stage incomplete drafts; Rust owns executable and durable validity; never skip Rust for CLI/MCP/raw RPC.
5. **No restructure** — keep `packages/*` and `hosts/*`; Application becomes thinner orchestration over time.

## Crate ownership (reuse)

| Crate | Owns |
|-------|------|
| `dwh-pipeline` | Project/document model, graph authoring/compile deps, KeyMap model validate/eff/SCD, key_map_sync, mapping_check IR, references / `project_revision` |
| `dwh-engine` | Execution-dependent rules, key_map_delta/write, matching validate/merge/caps, dataset matching, publication, join_fuzzy |
| `dwh-host` | Typed commands coordinating the above; no new business rules in RPC handlers |

Do not put reusable domain rules into RPC handlers merely to relocate them from TypeScript.

## Phase plan (ordered)

### Phase 0 — boundary lock (prerequisite)

| Work | Affected files (indicative) | Dependencies | Acceptance | Regression risks |
|------|----------------------------|--------------|------------|------------------|
| HostClient decoded payload + structured errors | `packages/application/src/rpc/{createInvoker,hostRpc,hostOperations}.ts`, `ports/hostClient.ts`, node-adapter tests | None | Dual clients; payload containing `ok` is not an envelope; adapter tests | CLI/Desktop invoke breakage |
| Strong contracts for five opaque families | `packages/contracts/opaqueWire.ts`, generated DTOs, Rust `#[ts]` exports in pipeline/engine models | ts-rs / ADR-0029 | No `unknown` for Project/KeyMap*/DirtyDelta/PgImportRegistry; Serde fixtures; freshness CI | Legacy project load; ObjectTarget custom serde; `root_path` skip |
| Freeze layout; baseline perf | scripts + delivery notes | Phase 0 contracts | Snapshot RPC counts/bytes, startup, preview, JOIN, matching, mapping save | Measurement noise |

### Phase 1 — reuse existing Rust authority

| Slice | Reuse | New? | TS cut-over | Acceptance | Risks |
|-------|-------|------|-------------|------------|-------|
| **1a KeyMap identity / validate / SCD / dirty-delta** | `model.rs` `*_eff`/`validate`/`parse_scd_bound`; `key_map_delta`; existing `write_key_map` | Optional validate/expose for parity | Application `keyMap.ts` / `scdBound.ts` become non-authoritative or call Host; UI `keyMapEditStore` / `keyMapQuery` must not be sole gate | Golden fixtures vs TS; mutation boundary rejects invalid | Editor draft feedback lag; significant-blank / composite arity diffs |
| **1b Matching batch accept+plan** | `accept_draft_decision`, `plan_bulk_confirm`, `gate_commit_write_policy` | **Yes:** one Host command batching accept+plan | `commitSave.ts` stops per-decision registry re-send | Stale/conflict/ambiguous/saved/demo/incomplete/replacement; bench 10/100/1000 | Trust semantics of caller registries; all-or-none plan vs save |
| **1c Graph authoring deps + caps** | Caps: `matching/caps.rs` + `matching_caps`. Graph: do **not** raw-swap `direct_deps_ex` | **Yes:** authoring-deps op (encounter order / `targetKey` / unresolved refs) | `graphDeps.ts` + mappingCreate duplicate; `matchingCaps.ts` → fetch/generated | Cycles, missing IDs, external refs, SQL placeholders, query-backed maps | Compiler vs authoring confusion |
| **1d Tuple mapping (unlisted gap)** | KeyMap validate + existing batch tuple Host paths where present | Domain plan ops if missing | `keyMap/tupleMapping.ts` | ADR-0050/0051 arity/overwrite/all-or-nothing | Partial batch apply |

### Phase 2 — vertical domain operations

| Slice | Reuse / gap | Notes |
|-------|-------------|-------|
| Query edit/remove | **Gap:** derive/join/step/prepare-remove/protect consumers | Preserve empty ON draft; focused-preview isolation; selection stays TS/UI |
| Mapping create / ApplyPlan / save | Pieces in model+graph; **gap** for evidence fingerprints, patch plan, allocate/merge | Keep seed/source/ref/query and SCD distinctions |
| MappingCheck ops | IR only today — **gap** create/allow/frozen remap/freshness | `mappingCheck.ts` + `mappingChecks/service.ts` |
| Acquired-eval metrics/sampling | **Do not** substitute `matching_dataset` compare/estimate | Port deliberately |
| Seed publication | Source publisher exists; **seed path gap** | Separate from `publish_confirmed_source` |
| UI/CLI local domain | Move or demote: `keyMapQuery`, `pgImport` write gates, `joinKeys` duplicate, CLI join arity/SQL schema rules | Opt-ins stay at CLI boundary |

### Phase 3 — debt close

Remove superseded TS authoritative functions; keep presentation projections and orchestration. Desktop/CLI equivalence gates; contracts freshness; architecture import checks; portable Electron acceptance per ADR-0056.

## UI / CLI domain still outside Application (must enter plan)

| Location | Domain rule | Target |
|----------|-------------|--------|
| `packages/ui/src/lib/keyMapQuery.ts` | Query-backed map binding/row validation | Rust (`keymap_query` already related) |
| `packages/ui/src/lib/keyMapEditStore.ts` | Dirty-delta construction / sendable keys | Rust validates; UI draft staging only |
| `packages/ui/src/lib/pgImport.ts` | Write-back refusal / constraint coverage | Rust enforce; TS messaging |
| `packages/ui/src/lib/joinKeys.ts` | Duplicate of Application join key helpers | Single owner → eventually Rust semantics |
| `packages/ui/src/lib/joinAutoDiag.ts` | Auto-diag caps + local dep closure | Caps/eligibility Rust; orchestration TS |
| `packages/ui/src/lib/bridge.ts` + App save paths | Parallel Host mutation surface | Same domain commands; no bypass |
| `hosts/cli/src/main.ts` | Join 1–5 arity, step SQL opt-in, `query add` local Project mutate | Arity/schema → Rust; `DWHQ_ALLOW_*` stay CLI |

Desktop host remains bootstrap-only (no domain).

## Unlisted Application modules to add to ownership matrix

- `mappings/mappingCheck.ts` — revision/remap/comparability (**R**)
- `mappings/keyMap/tupleMapping.ts` — batch tuple plan (**R**, P1 with matching/keymap)
- `mappings/mappingQuality.ts` — metric/parse contracts (**S→R** for semantics)
- `mappings/dirtyDelta.ts` — wire shapes (**P0** with contracts)
- `mappings/mappingCreate/types.ts` — evidence fingerprints (fold into mappingCreate **R**)
- `lib/previewTransport.ts` — focus-closure map need (**S**)
- `lib/joinLensLlmPrompt.ts` — prompts + parse (**S**)

## Performance / responsiveness constraints

- No sync RPC per keystroke; debounce/batch draft validation if needed.
- Matching batch: measure RPC count, bytes, memory at 10/100/1000 decisions.
- Prefer project patch / revision check over full document round-trip.
- Application services keep explicit context; no mutable global client for headless callers.

## Explicit non-goals this change

No new crate, no MCP, no Docker, no package moves, no blanket file ports, no equating dataset preflight APIs with acquired-evaluation APIs by name alone.
