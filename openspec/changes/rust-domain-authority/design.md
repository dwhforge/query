# Design: Rust domain authority migration

Companion audit: [`docs/technical/rust-domain-migration-audit.md`](../../../docs/technical/rust-domain-migration-audit.md).  
Decision: [ADR-0056](../../../docs/adr/0056-rust-domain-authority.md). Layout: [ADR-0055](../../../docs/adr/0055-application-sdk-and-hosts.md).

**Architecture review approved** at HEAD `9b58af157ae03ecf024b0ba5725a0096a7f94657`. Phase 0 / 0.1 shipped. **Zero manual domain mapping** audit supersedes “retain toWire converters” as the default; Phase 1a+ **suspended** until that audit is reviewed.

## Principles

1. **Responsibility first** — place logic by owner (Rust domain / TS orchestration / UI presentation), not by “small pure helper stays in TS.” Ownership is independent of function size and RPC granularity.
2. **Zero manual domain mapping** — Rust models → ts-rs → `@dwhforge/contracts` → direct Application/UI/CLI use. No parallel TS IR; no conversion modules for equivalent structures. Maximize ts-rs annotations / directional DTOs. Residual mappers need exception-register analysis ([audit](../../../docs/technical/zero-manual-domain-mapping-audit.md)).
3. **Reuse before rewrite** — call existing `dwh-pipeline` / `dwh-engine` symbols; reconcile golden fixtures when TS and Rust disagree; only add domain ops where Rust has no equivalent.
4. **Coarse RPC** — one typed command per cohesive mutation; private helpers stay inside crates, not as Host methods. Do not add RPCs merely to replace local structural transforms.
5. **Draft ≠ durable** — incomplete editor state via Partial/form-local or generated draft DTOs — not a second full domain hierarchy. Rust owns executable and durable validity.
6. **No restructure** — keep `packages/*` and `hosts/*`; Application becomes thinner orchestration over time.

## State ownership (domain ≠ runtime state)

Distinguish **domain authority** from **runtime state ownership**.

| Concern | Owner |
|---------|--------|
| Editable project/workspace snapshots, incomplete drafts, request-generation counters, cancellation tokens, local provisional feedback | Application / UI |
| Authoritative mutation semantics, revision validation, durable validity, conflict decisions | Rust |

**Preserve the current snapshot-based editing architecture.** Callers own snapshots; services take explicit context. Do **not** introduce stateful Rust editing sessions unless justified by measured requirements and separately approved. A definition fingerprint is not proof of immutable external data.

## Strong typing for domain commands

All **new** structured domain RPC requests and results MUST have authoritative Rust-defined types exported through the existing **ts-rs** mechanism. Do not introduce opaque `unknown`, `any`, or generic `Record<string, unknown>` as public domain contracts for known structured payloads. Generic transport internals (framed envelopes, adapter plumbing) remain permitted. Contracts must not depend on Application or UI.

## Temporary TypeScript domain duplication

Any retained TypeScript implementation of a migrated domain rule MUST have:

1. Explicit **non-authoritative** status (comment + docs).
2. A documented **reason for retention**.
3. **Parity tests** against Rust.
4. A defined **removal condition**, or a justified permanent **presentation-only** purpose.

Do not retain independent authoritative domain implementations in both languages.

## Matching batch efficiency (Phase 1b constraint)

The batch Matching commit operation must **not** merely relocate the existing per-decision loop into Rust. It MUST:

- Receive shared registries **once**.
- Build reusable indexes **once**.
- Validate decisions and build the commit plan without repeated registry serialization, reconstruction, or unnecessary cloning.
- Preserve candidate provenance, revision validation, replacement consent, and all existing refusal semantics.
- Return structured per-key outcomes / blocked reasons.

**Commit planning ≠ durable persistence.** Plan must not be treated as a save receipt.

## Crate ownership (reuse)

| Crate | Owns |
|-------|------|
| `dwh-pipeline` | Project/document model, graph authoring/compile deps, KeyMap model validate/eff/SCD, key_map_sync, mapping_check IR, references / `project_revision` |
| `dwh-engine` | Execution-dependent rules, key_map_delta/write, matching validate/merge/caps, dataset matching, publication, join_fuzzy |
| `dwh-host` | Typed commands coordinating the above; no new business rules in RPC handlers |

Do not put reusable domain rules into RPC handlers merely to relocate them from TypeScript.

## Phase plan (ordered)

### Phase 0 — boundary lock (authorized)

Carry forward **Application SDK acceptance debt** so it does not disappear under ADR-0056:

| Work | Affected files (indicative) | Acceptance | Regression risks |
|------|----------------------------|------------|------------------|
| Performance + test **baseline before runtime changes** | scripts / delivery notes | Paired fixtures: Query Editing responsiveness; Query Preview + JOIN diagnostics; Matching Commit; Mapping Save; RPC counts + transferred bytes; startup + peak memory | Measurement noise |
| HostClient **decoded-payload** semantics + structured errors | `packages/application/src/rpc/*`, `ports/hostClient.ts`, node-adapter tests | Dual clients; payload containing `ok` is not an envelope; adapter tests | CLI/Desktop invoke breakage |
| Strong contracts for five opaque families | `packages/contracts/opaqueWire.ts`, generated DTOs, Rust `#[ts]` exports | No `unknown`/`any`/`Record<string, unknown>` for Project/KeyMap*/DirtyDelta/PgImportRegistry; Serde fixtures; freshness CI | Legacy project load; ObjectTarget custom serde; `root_path` skip |
| Reusable **RPC wrapper consolidation** | Application `createInvoker` / `hostOperations`; UI bridge overlap where low-risk | Explicit context; no domain policy in generic transport | Duplicate wrappers diverge |
| Node Adapter lifecycle limitations (track; harden if blocking Phase 0) | `packages/node-adapter` | Documented; known races not introduced as regressions | Host start/shutdown |
| Portable Electron + outstanding regression verification | portable / e2e gates | Track blockers; run focused + existing gates; do not silently drop | CI flakiness |

Freeze layout; no new crate/service; no arbitrary MCP RPC escape hatch.

### Phase 1 — reuse existing Rust authority (**SUSPENDED** until zero-manual-mapping audit acceptance; then one slice at a time, prefer after Z1)

| Slice | Reuse | New? | TS cut-over | Acceptance | Risks |
|-------|-------|------|-------------|------------|-------|
| **1a KeyMap identity / validate / SCD / dirty-delta** | `model.rs` `*_eff`/`validate`/`parse_scd_bound`; `key_map_delta`; existing `write_key_map` | Optional validate/expose for parity | Application `keyMap.ts` / `scdBound.ts` non-authoritative or Host; UI edit-store / `keyMapQuery` not sole gate | Golden fixtures; mutation boundary rejects invalid | Editor draft feedback; blank/arity/SCD diffs |
| **1b Matching domain authority** | `accept_draft_decision`, `plan_bulk_confirm`, acquire/verify, caps; Phase 1a KeyMap write | **Yes:** process-local run cache; auto vs manual eligibility; commit-plan→dirty delta; Host LLM register | Eliminate dead `commitSave` path; Basic/Advanced Save cut over; generated observational DTOs | See [phase1b-plan](../../../openspec/changes/rust-domain-authority/); bench 10/100/1000; plan ≠ save; Saved after persist | Cache bounds/late-install; freshness ≠ membership; Dataset scorer deferred |
| **1c Graph authoring deps + caps** | Caps: `matching/caps.rs` + `matching_caps`. Graph: do **not** raw-swap `direct_deps_ex` | **Yes:** authoring-deps op | `graphDeps.ts` + mappingCreate dup; caps → fetch/generated | Cycles, missing IDs, external refs, placeholders, query-backed maps | Compiler vs authoring |
| **1d Tuple mapping** | KeyMap validate + existing batch tuple paths | Domain plan ops if missing | `keyMap/tupleMapping.ts` | ADR-0050/0051 arity/overwrite/all-or-nothing | Partial batch apply |

Each Phase 1 slice: baseline SHA, implementation SHA, before/after behavior, tests, unresolved limitations. Temporary TS duplicates follow the four-point retention rule above.

### Phase 2 — vertical domain operations (not started)

| Slice | Reuse / gap | Notes |
|-------|-------------|-------|
| Query edit/remove | **Gap:** derive/join/step/prepare-remove/protect consumers | Preserve empty ON draft; focused-preview isolation; selection stays TS/UI |
| Mapping create / ApplyPlan / save | Pieces in model+graph; **gap** for evidence fingerprints, patch plan, allocate/merge | Keep seed/source/ref/query and SCD distinctions |
| MappingCheck ops | IR only today — **gap** create/allow/frozen remap/freshness | `mappingCheck.ts` + `mappingChecks/service.ts` |
| Acquired-eval metrics/sampling | **Do not** substitute `matching_dataset` compare/estimate | Port deliberately |
| Seed publication | Source publisher exists; **seed path gap** | Separate from `publish_confirmed_source` |
| UI/CLI local domain | Move or demote: `keyMapQuery`, `pgImport` write gates, `joinKeys` duplicate, CLI join arity/SQL schema rules | Opt-ins stay at CLI boundary |

### Phase 3 — debt close

Remove superseded TS authoritative functions; keep presentation projections and orchestration. Desktop/CLI equivalence; contracts freshness; architecture import checks; **portable Electron acceptance** and outstanding regression verification carried from Application SDK debt.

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

Capture **baseline before** Phase 0 runtime edits; pair baseline/final against identical fixtures:

- Query Editing responsiveness
- Query Preview and JOIN diagnostics
- Matching Commit and Mapping Save
- RPC counts and transferred bytes
- Startup and peak memory

No sync RPC per keystroke; debounce/batch draft validation if needed. Matching batch (Phase 1b): measure at 10/100/1000 decisions. Prefer project patch / revision check over full document round-trip. Application services keep explicit context; no mutable global client for headless callers.

## Explicit non-goals this change

No new crate, no MCP, no Docker, no package moves, no blanket file ports, no equating dataset preflight APIs with acquired-evaluation APIs by name alone. Process-local Matching **evidence** cache is approved for Phase 1b (not a stateful editor session; no disk Matching session store).
