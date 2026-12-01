# Rust SoT — deleted TypeScript invariant coverage matrix

**Branch:** `feature/moving_to_rust`  
**Source:** audit of deleted tests (`905912c`, `2af4b6f`, `3ecd77b`, `6a0473e`) + [coverage audit](../plans/rust-sot-invariant-coverage-matrix.md) follow-up  
**Rule:** do not restore obsolete TypeScript domain implementations merely for testing; cover invariants in Rust / cross-host tests.

Status legend: **Covered** | **Partial** | **Missing** | **N/A**

Paths under `backend/crates/`: `pipe` = `dwh-pipeline/src`, `eng` = `dwh-engine/src`, `host` = `dwh-host`.

---

## Query Editing / integrity (`operations.test.ts`, `integrity.test.ts`)

| Original invariant | New authoritative test | Status |
|---|---|---|
| Delete scrubs local Join/Append; no cascade; empty Append removed; partial Append loses one input | `pipe/query_edit.rs` prepare/remove | **Partial** — Append depth ≥2 / full consequence order still thin |
| `prepareRemove` matches `removeQuery`; inspection does not commit | `query_edit.rs` | **Covered** |
| Unrelated empty Append draft is not a deletion consequence | — | **Missing** |
| Delete blocked: FromQuery / SqlModel / CustomSql / query-backed Mapping / Mapping Check | `query_edit.rs` (+ Attrs/`input_refs` test) | **Covered** |
| Seed Mapping `authoring_context` is provenance (does not block delete) | `remove_query_scrubs_outputs_canvas_and_ignores_seed_mapping_provenance` | **Covered** |
| Stale deletion token refused; new consumer without touching target | `prepare_remove_stales_when_new_consumer_appears` | **Covered** |
| Delete removes query from `outputs`; canvas scrub; `key_maps` untouched | `remove_query_scrubs_outputs_canvas_and_ignores_seed_mapping_provenance` | **Covered** |
| Focus repaired on delete; empty project navigation | — | **Missing** |
| Selection follows retained step after scrub | `query_edit.rs` prepare/remove | **Partial** |
| Missing query delete no-op; empty/dup IDs refused | `query_edit.rs` | **Partial** |
| `applyJoin` refusals: self-join, missing host/right, missing xref | `query_edit.rs` | **Covered** |
| `applyJoin` upsert/trim/defaults/no-op when identical | `query_edit.rs` | **Covered** |
| `applyJoin` to valid external reference appends distinct Join | `apply_join_to_registered_external_reference_appends_distinct_join` | **Covered** |
| Root-required remove/move guards | `query_edit.rs` | **Covered** / **Partial** (not all 6 root types) |
| `removeEdge` with step index; no fallback on stale index | `remove_edge_duplicate_join_honors_step_index_without_fallback` | **Covered** |
| Derive allocates fresh id/name; preserves key_maps | `query_edit.rs` | **Partial** |
| Successful ops preserve `key_maps`; error returns input snapshot | seed provenance test asserts maps | **Partial** |
| Domain validation wins over stale revision | `query_edit.rs` | **Covered** |
| Sources sync near-linear for large unsynced catalog | `sync_sources_from_queries_near_linear_for_large_unsynced_catalog` | **Covered** |

## Graph Authority (`graphDeps.test.ts`)

| Original invariant | New authoritative test | Status |
|---|---|---|
| Shared ancestors + cycle walk | `pipe/graph_authoring.rs` ~298; `pipe/graph.rs` ~318 | **Covered** |
| Downstream / reverse closures | `graph_authoring.rs` ~298 | **Partial** |
| Topological order stable; cycles refused | `graph.rs` ~337, ~350 | **Covered** |
| Missing / xref / unknown-map upstreams refused as basis | `graph_authoring.rs` ~423 | **Covered** |
| 12k-node chain no stack overflow | `graph_authoring.rs` ~307 | **Covered** |
| Query-backed + seed Mappings in closure/basis | `graph_authoring.rs` ~378+; `graph.rs` ~371 | **Covered** |

## Mapping apply / tuple (`applyPlan`, `tupleMapping`, `keyMapFindApply`)

| Original invariant | New authoritative test | Status |
|---|---|---|
| Left default plan; Apply splice; second apply in place | `pipe/mapping_apply.rs` | **Covered** |
| Right-side plan / bindings | `right_side_plan_binds_outputs_on_the_dim_query` | **Covered** |
| Multi-key `joinRewrite`; two Joins same right → rewrite Join #2 only | `multi_key_rewrite_keeps_untouched_keys_and_only_targeted_join` | **Covered** |
| Confirmed empty / unknown col / duplicate dest refused | `mapping_apply.rs` | **Covered** |
| Stale Mapping (value change same row count; whitespace) | `stale_when_entry_value_or_whitespace_changes_at_same_row_count` | **Covered** |
| Join type change → `JoinGone` | `mapping_apply.rs` ~845 | **Covered** |
| Find Apply by rename tracing | `mapping_apply.rs` ~900 | **Partial** |
| Join-bindings index | `mapping_apply.rs` ~796 | **Covered** |
| Overwrite refusal / authorized replace / duplicate From | `eng/mapping_tuple_plan.rs` ~329–374 | **Covered** |
| Atomic Mapping + Apply context | `mapping_tuple_plan.rs` ~318; `host/.../mapping.rs` | **Covered** |
| Incompatible attached map / trim collision / idempotent reapply | `mapping_tuple_plan.rs` | **Partial** / **Missing** |
| Batch n=1..6 lifecycle via Rust plan | `host/tests/join_tuple_lifecycle.rs` | **Partial** |

## Mapping create / checks / KeyMap (reduced suites)

| Original invariant | New authoritative test | Status |
|---|---|---|
| Create plan pure; commit once; stale duplicate | `pipe/mapping_create.rs` ~651+ | **Covered** / **Partial** |
| Check revision / attribution / confirm gate / remap | `pipe/mapping_check.rs`; `eng/mapping_check_remap.rs` | **Covered** / **Partial** |
| SCD bounds; dirty delta; seed sync | `pipe/model.rs`; `eng/key_map_delta.rs`; `pipe/key_map_sync.rs` | **Covered** |

## Matching / wire

| Original invariant | New authoritative test | Status |
|---|---|---|
| Commit stops on stale baseline; replace key required; forged evidence refused | host matching + `eng/matching/*` | **Covered** |
| Pre-Join workspace isolation | `matching_advanced_join.rs` | **Covered** |
| `fullJoinContext` null for self-join / wrong step / external RIGHT | — | **Missing** |
| Dead Matching Save path tests | removed intentionally (ADR-0050/0051) | **N/A** |
| `format_version` / no migrate | `pipe/project.rs`; fixtures | **Covered** |
| `matching_validate_llm_intake` → `MatchingCandidate` | catalog + registry type bind | **Covered** |

## Host / concurrency / contracts

| Original invariant | New authoritative test | Status |
|---|---|---|
| Preview/Analysis supersession of pending only | `heavy_scheduler` tests | **Covered** |
| Mutation FIFO; queue admission bound + Conflict | `heavy_scheduler` | **Covered** |
| Heavy panic → Internal; scheduler survives | `heavy_scheduler` | **Covered** |
| Every `COMMANDS` entry in typed `REGISTRY` (93/93) | `command_registry` tests | **Covered** |
| Catalog ↔ registry request/response/exec metadata | `command_registry` drift tests | **Covered** |
| DTO field change alters API fingerprint | fingerprint pipeline | **Covered** |
| Zero `UNTYPED_HOST_COMMAND_TYPES` | export + contracts | **Covered** (intentional `JsonValue` rows remain only where payload is dynamic SQL) |

---

## Priority gaps remaining

1. **Tuple plan** — trim-collision message, idempotent reapply, incompatible attached maps, n=1..6 via Rust plan.
2. **Matching** — pure Join-context refusals for self-join / wrong step / external RIGHT (acquire path covered indirectly by Host advanced tests).
3. Thin query_edit Partials — empty Append non-consequence, empty-project navigation, all 6 root types.

---

## Follow-ups before calling migration done

1. Electron E2E + packaged Desktop fingerprint (in progress / verify green).
2. Optional: compact `query_edit` request DTO (deferred — sync pathology fixed; needs ADR for contract change).
