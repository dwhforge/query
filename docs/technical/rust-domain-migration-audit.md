# DWHQuery — domain ownership audit and migration plan

Baseline: `feature/moving_to_rust` @ `bf7d018e9c8b016328ff58083e710e68bc8f2377` (same tree as `feature/application-sdk` @ that SHA). Companion: [ADR-0056](../adr/0056-rust-domain-authority.md) (**Accepted**). OpenSpec: [`openspec/changes/rust-domain-authority/`](../../openspec/changes/rust-domain-authority/).

## Scope and evidence

Static review through GitHub: tree, selected full function bodies, function inventories and previously reviewed RPC/contract code. This is a targeted operation-level audit, not a complete call-graph audit of every function or runtime verification. No builds or benchmarks were executed independently. Rows marked candidate require semantic comparison before implementation. All paths below are relative to the pinned commit; source links use https://github.com/dwhforge/query/blob/bf7d018e9c8b016328ff58083e710e68bc8f2377/ as prefix. Decisions specify target ownership, not proof that a bug currently reaches production.

## Validation addendum (2026-11-28, HEAD `bf7d018`)

Re-validated against the live workspace. **Do not begin wholesale TypeScript→Rust migration; no repository restructure.**

### Verdict

| Check | Result |
|-------|--------|
| Baseline SHA | Matches HEAD |
| Matrix Application paths | All cited paths exist; line bands mostly accurate (cosmetic EOF / `commitSave` start ~43 drift) |
| R/T/U/S classifications | Still sound; no wholesale R↔T mis-tags |
| Opaque contracts | Still five `unknown` aliases in `packages/contracts/opaqueWire.ts` |
| Rust reuse anchors | Confirmed under correct crates (qualify `dwh-pipeline` vs `dwh-engine` vs `dwh-host`) |

### Corrections to original matrix

1. **Rust path shorthand** — matching validate/merge/caps, `matching_*`, `join_fuzzy`, `key_map_delta` live under **`dwh-engine`**; Host wrappers under **`dwh-host/src/commands/`**. `graph.rs` / `model.rs` / `key_map_sync` / `mapping_check` IR / `project.rs` / `references.rs` under **`dwh-pipeline`**. `Project.root_path` skip_serializing is in **`project.rs`**, not `model.rs`.
2. **`commitMatchingSession`** — starts ~L43 (was cited 49–166); still per-decision `acceptDraft` then `planCommit` → O(D×B) finding stands.
3. **`models/mappingCheck.ts` as S** — correct for that thin file; domain lives in unlisted **`mappings/mappingCheck.ts`**.

### Missing Application candidates (add to matrix)

| TS source | Operations | Target | Priority |
|-----------|------------|--------|----------|
| `mappings/mappingCheck.ts` | revision, remap confirmability, frozen remap, comparability | R | P2 (with mappingChecks service) |
| `mappings/keyMap/tupleMapping.ts` | resolve/plan batch tuple mapping, overwrite refusal | R | P1 |
| `mappings/mappingQuality.ts` | quality summary parse / metric contracts | S→R semantics | P2 |
| `mappings/dirtyDelta.ts` | dirty baseline/upsert/delete wire shapes | S / P0 contracts | P0 |
| `mappings/mappingCreate/types.ts` | `fingerprintSteps`, `schemaDigest` | R (fold into create) | P2 |
| `lib/previewTransport.ts` | focus-closure map need / heavy-sample policy | S | P2 candidate |
| `lib/joinLensLlmPrompt.ts` | prompts + suggested-pair parse | S | P2 candidate |
| `keyMap.ts` ~308–409, `mergeLensOutputCells` | join→map discovery / lens cells | R/S | P1/P2 |

### Domain ops in UI / CLI (not only Application)

**UI (local authority / bypass risk):**

- `packages/ui/src/lib/keyMapQuery.ts` — query-backed binding/row validation (comments mirror Rust `keymap_query`)
- `packages/ui/src/lib/keyMapEditStore.ts` — dirty-delta construction / sendable drafts
- `packages/ui/src/lib/pgImport.ts` — write-back refusal / constraint coverage (Application `models/pgImport.ts` is types-only)
- `packages/ui/src/lib/joinKeys.ts` — **duplicate** of Application `queries/joinKeys.ts` (not a re-export)
- `packages/ui/src/lib/joinAutoDiag.ts` — auto-diag row caps + local dependency closure
- `packages/ui/src/lib/filePath.ts`, `projectRefs.ts`, join column/map-effect helpers — path/provenance semantics
- Matching/Lens components — local arity/eligibility gates before Host
- `packages/ui/src/lib/bridge.ts` + App save paths — parallel Host mutation surface beside Application

**CLI:** `hosts/cli/src/main.ts` — join 1–5 arity, step SQL/`DWHQ_ALLOW_*`, local `query add` / connection Project patches. Opt-ins stay at CLI; arity/schema should converge on Rust.

**Desktop:** bootstrap only — no domain.

Many `packages/ui/src/app/*` and `lib/{keyMap,scdBound,joinLens*,matchingCaps}.ts` are correct Application re-export shims.

### Existing Rust to reuse (do not duplicate)

| Concern | Reuse | Host exposed? | Gap |
|---------|-------|---------------|-----|
| KeyMap eff/validate/SCD | `dwh-pipeline` `model.rs` | Indirect on load/write | Optional parity RPC |
| Dirty delta / WH write | `dwh-engine` `key_map_delta` / `key_map_write` | `write_key_map` | — |
| Seed sync | `key_map_sync` | Yes | — |
| Accept / bulk plan / write gate | `accept_draft_decision`, `plan_bulk_confirm`, `gate_commit_write_policy` | Single accept + separate plan | **Batch accept+plan command** |
| Caps | `matching/caps.rs` | `matching_caps` | — |
| Source publish | `publish_confirmed_source` | Yes | **Seed publish** separate |
| Dataset compare/estimate | `matching_dataset` | Yes | **≠** acquired-eval APIs |
| Fuzzy / join matching | `join_fuzzy`, `matching_join` | Yes | Parity audit |
| Compiler graph deps | `direct_deps_ex` | No | **Authoring-deps** op needed |
| `project_revision` | `references.rs` | **Not** Host-wrapped | Expose at mutation boundaries |
| MappingCheck | IR only | No | **Create/remap domain ops** |
| Query mutate/remove / mapping create / ApplyPlan | Fragments only | No | **New domain ops** |

### Implementation order (for review; no runtime until approved)

See OpenSpec [`design.md`](../../openspec/changes/rust-domain-authority/design.md) and [`tasks.md`](../../openspec/changes/rust-domain-authority/tasks.md).

1. **Phase 0** — HostClient payload semantics; strong contracts; baselines.
2. **Phase 1** — KeyMap validate/SCD/delta → matching batch commit → authoring graph deps + caps → tuple mapping.
3. **Phase 2** — query edit; mapping create/ApplyPlan/checks; acquired-eval; seed publish; UI/CLI demotion.
4. **Phase 3** — remove superseded TS authority; equivalence + portable gates; merge OpenSpec into `openspec/specs/`.

## Ownership matrix

R = Rust authority; T = TypeScript orchestration/interop; U = UI; S = split. P0 = prerequisite; P1 = first domain migration; P2 = subsequent vertical slice. No blanket move of whole files.

| TS source under packages/application/src | Operations / decision | Target | Existing Rust anchor / action | Priority |
|---|---|---|---|---|
| queries/graphDeps.ts:4–46; mappings/mappingCreate/service.ts:36–102 | placeholder extraction, upstream dependency identity | R | dwh-pipeline/graph.rs:5–79; consolidate authoring vs resolved compiler reference handling and order | P1 |
| queries/operations.ts:55–85, 95–245 | root rules, derive, protected owners, prepare/remove query/edge | R | graph.rs + project.rs + references.rs; implement authoring domain operations, protect maps/checks/outputs | P2 |
| queries/operations.ts:86–94, 245–348 | selection after edit, JOIN/step mutations | S | Rust owns mutation; TS/UI owns selection. Preserve empty ON draft | P2 |
| queries/service.ts:13–53 | expected revision, bound snapshot | S | Rust authoritative revision and mutation; TS binds context | P2 |
| queries/joinKeys.ts, queryNavigation.ts, navigation.ts | key binding semantics vs navigation | S | compare model.rs JOIN representation; navigation stays TS/UI | P2 candidate |
| models/pipeline.ts, pgImport.ts, mappingCheck.ts | known wire types, migration and helpers | S | model.rs, project.rs, pg_import.rs, mapping_check.rs; generated wire types; distinguish application-only state | P0/P2 |
| mappings/keyMap.ts:18–74, 288–307 | effective columns/parts/outputs, binding rules | R | model.rs:377–469, 642–704; reconcile legacy fallbacks | P1 |
| mappings/keyMap.ts:75–287 | review defaults, state, confirm bindings | S | Rust validates actual binding; UI selection/default presentation remains | P1 candidate |
| mappings/keyMap.ts:410–522; scdBound.ts | entry validation, temporal semantics | R | model.rs:705–965; compare significant blanks, composite arity, overlap/open intervals and date precision | P1 |
| mappings/keyMap.ts:523–577 | pasted text ingestion | S | UI paste parsing may remain; Rust owns entry normalization and validation | P2 |
| mappings/keyMap.ts:578–869, 966–1029 | apply/normalize steps, entry sync, map deletion/merge | R | model.rs, key_map_sync.rs:21–226; extend project mutation operations | P2 |
| mappings/keyMap.ts:870–965 | connection resolution | S | model.rs and references.rs own binding semantics; credential resolution via trusted backend/adapter | P2 candidate |
| mappings/keyMap/service.ts:45–105, 174–254, 301–324, 455–478 | identity, durable mutations, revision fingerprints | R | model.rs, key_map_delta.rs, project.rs; don't conflate editor fingerprint with storage revision | P1/P2 |
| mappings/keyMap/service.ts:106–148, 255–270, 325–454, 490–557 | busy state, editor normalization/merge, save messaging | S | TS owns draft and presentation; Rust owns conflicting durable updates | P2 |
| mappings/keyMap/service.ts:565–779 | plan fill/merge values, editor snapshots | S | Rust owns fill eligibility and merge; UI snapshots stay local | P2 |
| mappings/keyMap/applyPlan.ts:51–345 | revision, map/binding validation, resolve apply plan | R | model.rs validation + graph/references; typed plan result with revision | P2 |
| mappings/mappingCreate/service.ts:103–250, 297–829 | evidence fingerprints, patch planning, map allocation, validation | R | graph.rs, model.rs; preserve evidence freshness, local/reference identity, field restoration | P2 |
| mappings/mappingCreate/service.ts:251–296, 830–940 | schema probing/restoration, apply, evidence | S | TS coordinates describe; Rust decides plan/patch semantics | P2 |
| mappings/mappingChecks/service.ts:335–568, 669–988 | create check, record/allow, remap plan/delta, confirm freshness | R | mapping_check.rs and key_map_delta.rs; Rust authority for frozen remap and revision, keep external sequencing TS | P2 |
| mappings/mappingChecks/service.ts:43–334, 569–668, 989–1058 | active selection, suggested attrs, inspect, aggregate and staging | S | UI selection and suggestions vs domain projection and metrics; inspect full bodies before move | P2 candidate |
| matching/reviewLogic.ts:24–172 | review sort/filter/page, counters | S | UI filter/page; Rust defines semantic outcomes and counters | P1/P2 |
| matching/reviewLogic.ts:173–422 | bulk preview, confirm/undo, decision eligibility | S | matching/validate.rs:136; merge.rs:142–205; authoritative acceptance Rust, UI draft undo TS | P1 |
| matching/reviewLogic.ts:423–559 | final diff, summary, materialization | R | matching/merge.rs:41–205; reuse classification, compare outcome matrices | P1 |
| matching/commitSave.ts:49–166 | per-decision RPC, commit planning | S | matching.rs:297–399; batch Rust validation/materialization/plan, TS chooses next step | P1 |
| matching/persistSave.ts, executionPolicy.ts | save workflow and demo/read-only refusal | S | Rust enforces trusted write policy and mutation; TS handles contextual messaging and sequence | P1 |
| matching/basic.ts, advanced.ts, runTrial.ts | adapt acquisition, eligibility, revision/receipt rules, fixture/live orchestration | S | matching_join.rs, matching/validate.rs and commands/matching.rs; compare existing modes before consolidating; TS orchestration remains | P2 candidate |
| matching/setEvaluation.ts:71–164; sessionEvaluation.ts | outcome validation, coverage, semantic comparison | R | matching_dataset.rs:504–558 related but different comparison contract; preserve unknown vs zero, acquired identity and provisional same-data warning | P2 |
| matching/estimateSampling.ts:9–79 | acquired-evaluation sample projection | R | distinct from dataset preflight sampling in matching_dataset.rs; preserve distinct basis and deterministic sampling | P2 |
| matching/saveDatasetMapping.ts:34–200 | approved pairs, arity, overwrite checks, seed merge | S | matching_publication.rs:56–158 already owns source publisher; seed path requires separate domain operation; preserve external sync receipts | P1/P2 |
| matching/saveRevision.ts, fullJoinContext.ts, joinSnapshot.ts | context identity and evidence freshness | S | Rust validates mutation/evidence; TS request context and local invalidation | P2 candidate |
| matching/llmRank.ts, semanticExpand.ts, attributeSuggestions.ts, planDefaults.ts, relationships.ts, cascade.ts | prompts/integration vs semantic eligibility/default policies | S | matching/validate.rs owns intake; TS prepares prompts and suggestions, Rust validates; audit function bodies before migration | P2 candidate |
| matching/fixtures.ts, abortable.ts | demo fixtures and cancellation | T/U | enforce demo never writes in Rust; cancellation orchestration remains TS | P2 candidate |
| lib/joinLensBatch.ts, joinLensConfirm.ts, joinLensTuple.ts, joinLensBatchCommit.ts | tuple identity, bulk eligibility, commit intent vs presentation | S | join_fuzzy.rs, matching/validate.rs, merge.rs; inspect legacy/basic mode parity | P2 candidate |
| lib/matchingCaps.ts | limits | R | matching/caps.rs + matching_caps command; generated or fetched constants | P1 |
| diagnostics/joinDiagnosticsController.ts, queries/queryPreviewController.ts, lib/requestGen.ts, preview/previewState.ts | request lifecycle, cancellation, panel state | T/U | keep orchestration; Rust owns metrics and execution | P2 candidate |
| projects/lifecycle.ts:10–83; UI projectController.ts | document fingerprint, replacement workflow, persistence | S | project.rs owns document format/authoritative revision; TS prompts and context switch | P2 |
| rpc/createInvoker.ts, hostRpc.ts, hostOperations.ts, createApplication.ts | transport normalization, typed invocation, composition | T | fix envelope ambiguity; no domain policy in generic transport | P0 |

## Concrete findings and risks

1. Graph overlap: TS `directUpstreamQueryIds` preserves encounter order and uses `targetKey`; Rust `direct_deps_ex` sorts/deduplicates and uses `compiler_id`. External refs are rewritten before compilation. Do not substitute compiler dependency extraction directly for authoring: test unresolved references and stable ordering. There are at least two TS graph helpers (queries and mappingCreate).
2. Mapping overlap: Rust already owns effective tuple/column normalization, canonicalization, validation and SCD parser. The TS module implements corresponding operations. Reconcile differences with golden fixtures, not simply choose one algorithm without reviewing product behavior.
3. Matching commit: TS `commitMatchingSession` sends full proposals/candidates for each selected confirming decision, then plans commit. For D decisions and a registry size B, request payload work can scale as O(D × B). Rust already has accept_draft_decision and plan_bulk_confirm. Build a batched typed operation; index and validate once where possible. Preserve saved-row handling, replacement consent, candidate provenance and all-or-none planning. Do not equate plan with durable save or trust caller-provided registries without documenting existing trust semantics.
4. Source publication: Rust bounded publisher already exists. TS `saveDatasetMatching` explicitly rejects source storage before renderer-side loadApprovedPairs; the later source-delta path appears unreachable in that function. Confirm call sites and tests before removing dead code. Seed publication has different persistence/sync semantics; do not conflate them.
5. Matching comparisons: acquired-evaluation projection is not full-dataset preflight. `compareSetEvaluations` explicitly refuses incomplete/different identities and cannot establish same-data comparison. Rust dataset comparison is a separate API. Port or reconcile deliberately; do not replace one with the other merely because names match.
6. Contracts (Z4): opaqueWire families closed; SaveProjectArgs / KeyMapWhArgs / engine `KeyMapWriteResult` / `KeyMapReadResult` / `MatchingMergeItem` are generated SoT (thin Host Dto wrappers removed). ObjectTarget remains pinned TS (X-021). `Project.root_path` skips on disk serialize; Host `project_to_ipc_value` reinjects for IPC (X-022).
7. Existing acceptance gaps: HostClient raw payload/envelope ambiguity; bridge global override and duplicate wrappers; HostProcess lifecycle race and synchronous shutdown; portable verifier does not launch Electron. These remain separate from migration, but P0 correctness gates must not regress.

## Implementation sequence

### Phase 0 — stabilize and lock the boundary

- Fix HostClient decoded-payload semantics, structured errors and real adapter tests. No generic arbitrary MCP RPC.
- Generate strong contracts for five opaque families and transitive known payloads. Add Serde round-trip fixtures and negative compile tests. Use typed wire/application transformations only where representation differs.
- Complete reusable RPC wrappers with explicit context. Freeze layout; no new service or crate. Capture baseline tests and performance before domain changes.
- If contract generation is blocked by model differences, introduce precise wire DTOs generated from Rust rather than unknown placeholders. Do not force UI-only properties into wire schema.

### Phase 1 — reuse existing Rust authority

1. Mapping identity, effective columns/outputs, SCD parsing/validation and dirty-delta semantics. Audit current Rust write paths; authoritative checks at mutation boundaries. Preserve local draft feedback only as non-authoritative with parity tests.
2. Matching commit/bulk decisions: add a cohesive batch command reusing accept_draft_decision and plan_bulk_confirm. Return structured per-key outcomes and blocked reason, not a persistence receipt. Test stale, conflict, ambiguous, saved, demo, incomplete evidence and explicit replacement. Benchmark 10, 100, 1000 decisions with realistic registry sizes; measure RPC counts, bytes and memory.
3. Graph dependency semantics and matching caps: unify authoring and compiler-compatible identity processing, explicitly retaining distinct resolution contexts. Remove duplicate rules after callers cut over.

### Phase 2 — vertical domain operations

- Query edit command(s): derive, join, step edit, prepare removal, apply removal; typed domain mutation result and revision. Preserve incomplete drafts and focused-preview isolation. Prefer explicit snapshot or compact patch over introducing global Rust state.
- Mapping create/apply/save and checks: move evidence-based planning, binding validation, frozen remap and merge rules; preserve seed/source/ref/query and range SCD differences, transactional and external-sync semantics.
- Matching evaluation and seed publication: Rust owns domain metrics and publication plan, TS orchestrates user decisions. Preserve unknown vs zero and acquisition provenance; avoid round-tripping full result sets for statistics.

### Phase 3 — close migration debt

Remove superseded TS authoritative functions, retain presentation-only projections and contextual orchestration. Complete actual Desktop/CLI equivalence, contracts freshness, architecture checks, full regression and portable execution. Document any explicitly temporary duplicated local feedback. No MCP, Docker or new features in these domain migration slices.

## Test and acceptance matrix

| Area | Required examples |
|---|---|
| Graph | cycles, missing IDs, external references, SQL placeholders, query-backed mappings, protected consumers, empty JOIN draft, focused preview with unrelated broken query |
| Mapping | composite keys/outputs, significant blanks, legacy fields, duplicate entries, SCD calendar/timezone/open interval, optimistic conflict, storage modes, source writes and seed sync failures |
| Matching | three outcomes and incomplete search, candidate identity, stale evidence, duplicate/conflicting decisions, explicit overwrite, saved rows, demo no-write, batch/single equivalence, partial progress |
| Contracts | Serde directional shapes, custom ObjectTarget, transformations, legacy project load, Rust↔TS fixtures, compile rejection and generated freshness |
| Runtime | two distinct clients with overlapping operations, decoded payload containing ok, structured errors, real host and Electron paths |
| Performance | same baseline/final fixtures, RPC count and bytes, p50/p95 or run variability, startup, preview, JOIN, Matching, Mapping save and peak memory |

## Handoff decision

Approve ADR first. Ask implementation agent for Phase 0 and a concrete Phase 1 slice, not the whole audit at once. Each slice needs baseline SHA, implementation SHA, before/after behavior, tests and unresolved limitations. The rows labelled candidate are an investigation backlog, not permission to mechanically port all code. Do not claim runtime equivalence or all-domain completeness from this static review.

## Matching domain boundary — Z3 residual audit (2026-11-28)

Companion: [exceptions](zero-manual-domain-mapping-exceptions.md) X-005/006 CLOSED, X-016–X-022; [matching residuals](../plans/matching-authority-residuals.md).

### Generated wire (Z3 complete for Host DTOs)

Plan/retrieve/Advanced JOIN, Dataset matching + progress/publication, draft accept / plan commit / LLM intake, Explain/NearMiss/Blame, PreviewResult/ColumnMetadata — via `export_ts_host`. `MatchingProposalState` includes `below_threshold`. `MatchingProvenance` includes `fixture` (Host refuses materialization). Matching RPC surfaces no longer use structured `Record`/`unknown` contracts.

### Post-Z3 Matching ownership corrections

1. **X-019 reclassified** — adapt/enrichment/runTrial mix UI install with eligibility, proposal state, search completeness, coverage metrics, run/revision binding → Phase **1b** MOVE (not orchestration-only).
2. **Nullable observational evidence** — `commitMatchingSession` scopes Host registries to the selected decision; unrelated nullable peers must not block valid materialization.
3. **Provenance** — no `fixture→manual` coerce; Rust `DemoEvidenceRefused`; demo session short-circuits.
4. **Revision** — stale state + candidate↔proposal `evidence_revision` mismatch refuse ConfirmProposed and ChooseAlternative.

### Session shell residuals

Display/filter/paging remain TS. FinalDiff ≠ merge (X-016). mapKeyToken dual algorithm (X-018). Phase 1b owns domain projection.

### Typed RPC registry

Open infrastructure task — string dispatch retained; no parallel TS registry; no dispatcher rewrite merely for typing.

### Phase 1

[matching-authority-residuals.md](../plans/matching-authority-residuals.md). Historical Phase 1 handoff lives in Git history.
