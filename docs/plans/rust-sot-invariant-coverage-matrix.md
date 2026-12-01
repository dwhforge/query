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
| Delete scrubs local Join/Append; no cascade; empty Append removed; partial Append loses one input | `pipe/query_edit.rs` `prepare_remove_lists_consequences…`, `multi_input_append_loses_only_deleted_input` | **Covered** |
| `prepareRemove` matches `removeQuery`; inspection does not commit | `query_edit.rs` | **Covered** |
| Unrelated empty Append draft is not a deletion consequence | `unrelated_empty_append_is_not_a_deletion_consequence` | **Covered** |
| Delete blocked: FromQuery / SqlModel / CustomSql / query-backed Mapping / Mapping Check | `query_edit.rs` (+ Attrs/`input_refs` test) | **Covered** |
| Seed Mapping `authoring_context` is provenance (does not block delete) | `remove_query_scrubs_outputs_canvas_and_ignores_seed_mapping_provenance` | **Covered** |
| Stale deletion token refused; new consumer without touching target | `prepare_remove_stales_when_new_consumer_appears` | **Covered** |
| Delete removes query from `outputs`; canvas scrub; `key_maps` untouched | `remove_query_scrubs_outputs_canvas_and_ignores_seed_mapping_provenance` | **Covered** |
| Focus repaired on delete; empty project navigation | `empty_project_after_last_query_delete_repairs_focus_and_navigation` | **Covered** |
| Selection follows retained step after scrub | `query_edit.rs` prepare/remove | **Covered** |
| Missing query delete no-op; empty/dup IDs refused | `invalid_or_duplicate_ids_block_every_edit`; missing ghost no-op in prepare/remove | **Covered** |
| `applyJoin` refusals: self-join, missing host/right, missing xref | `query_edit.rs` | **Covered** |
| `applyJoin` upsert/trim/defaults/no-op when identical | `query_edit.rs` | **Covered** |
| `applyJoin` to valid external reference appends distinct Join | `apply_join_to_registered_external_reference_appends_distinct_join` | **Covered** |
| Root-required remove/move guards | `root_required_when_removing_root_with_later_steps`; `root_required_for_sql_model_and_all_load_variants` | **Covered** |
| `removeEdge` with step index; no fallback on stale index | `remove_edge_duplicate_join_honors_step_index_without_fallback` | **Covered** |
| Derive allocates fresh id/name; preserves key_maps | `derive_query_allocates_name_id_and_navigation`; `derive_query_preserves_key_maps_and_identity` | **Covered** |
| Successful ops preserve `key_maps`; error returns input snapshot | seed provenance + `derive_query_preserves_key_maps_and_identity` | **Covered** |
| Domain validation wins over stale revision | `query_edit.rs` | **Covered** |
| Sources sync near-linear for large unsynced catalog | `sync_sources_from_queries_near_linear_for_large_unsynced_catalog` | **Covered** |

## Graph Authority (`graphDeps.test.ts`)

| Original invariant | New authoritative test | Status |
|---|---|---|
| Shared ancestors + cycle walk | `pipe/graph_authoring.rs` ~298; `pipe/graph.rs` ~318 | **Covered** |
| Downstream / reverse closures | `incomplete_and_cyclic_drafts_do_not_block_projection`; `reverse_closure_covers_fan_in_and_downstream_traversal`; `deep_chain_uses_iterative_traversal` | **Covered** |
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
| Find Apply by rename tracing | `find_binding_traces_renames_and_does_not_fall_back`; `find_apply_traces_rename_chains_before_join` | **Covered** |
| Join-bindings index | `mapping_apply.rs` ~796 | **Covered** |
| Overwrite refusal / authorized replace / duplicate From | `eng/mapping_tuple_plan.rs` ~329–374 | **Covered** |
| Atomic Mapping + Apply context | `mapping_tuple_plan.rs` ~318; `host/.../mapping.rs` | **Covered** |
| Incompatible attached map / trim collision / idempotent reapply | `incompatible_attached_map_blocks_batch…`, `trim_collision_on_from_tuple_is_refused`, `batch_tuple_lifecycle_for_n_1_through_6` | **Covered** |
| Batch n=1..6 lifecycle via Rust plan | `eng/mapping_tuple_plan.rs::batch_tuple_lifecycle_for_n_1_through_6` (+ host lifecycle) | **Covered** |

## Mapping create / checks / KeyMap (reduced suites)

| Original invariant | New authoritative test | Status |
|---|---|---|
| Create plan pure; commit once; stale duplicate | `plan_is_pure_and_commit_creates_map_once`; `stale_query_definition_blocks_commit` | **Covered** |
| Check revision / attribution / confirm gate / remap | `confirm_commit_gate_checks_project_binding_and_revision`; eng `mapping_check_remap` | **Covered** |
| SCD bounds; dirty delta; seed sync | `pipe/model.rs`; `eng/key_map_delta.rs`; `pipe/key_map_sync.rs` | **Covered** |

## Matching / wire

| Original invariant | New authoritative test | Status |
|---|---|---|
| Commit stops on stale baseline; replace key required; forged evidence refused | host matching + `eng/matching/*` | **Covered** |
| Pre-Join workspace isolation | `matching_advanced_join.rs` | **Covered** |
| `fullJoinContext` null for self-join / wrong step / external RIGHT | `host/tests/matching_advanced_join.rs::join_context_refusals_for_self_join_wrong_step_and_external_right` | **Covered** |
| Dead Matching Save path tests | removed intentionally (ADR-0050/0051) | **N/A** |
| `format_version` / no migrate | `pipe/project.rs`; fixtures | **Covered** |
| `matching_validate_llm_intake` → `MatchingCandidate` | catalog + registry type bind | **Covered** |

## Host / concurrency / contracts

| Original invariant | New authoritative test | Status |
|---|---|---|
| Preview/Analysis supersession of pending only | `heavy_scheduler` tests | **Covered** |
| Mutation FIFO; queue admission bound + Conflict | `heavy_scheduler` | **Covered** |
| Heavy panic → Internal; scheduler survives | `heavy_scheduler` | **Covered** |
| Every command in typed `REGISTRY` (single declaration) | `command_registry` tests; `COMMANDS` table removed | **Covered** |
| Catalog helpers derive from `REGISTRY` + explicit `DbAffinity` | `every_registration_has_explicit_execution_policy` | **Covered** |
| DTO field / nested / optional change alters API fingerprint; embed is compile-time (no repo mutation) | `wire_fingerprint_*`; `fingerprint_fails_*`; `fingerprint_handles_cyclic_*`; `embedded_fingerprint_matches_compile_time_fixture` | **Covered** |
| Cross-connection FS mutations serialize by resource key | `resource_gate::*`; transport `concurrent_saves_*` / `concurrent_settings_writes_serialize` | **Covered** |
| Mapping CAS retry only when idempotent | Application `commitMappingProjectEdit` tests in `mappingHost.test.ts` | **Covered** |
| Zero `UNTYPED_HOST_COMMAND_TYPES` | export + contracts | **Covered** (intentional `JsonValue` rows remain only where payload is dynamic SQL) |

---

## Priority gaps remaining

None marked **Partial** for the prioritized SoT rows. Optional product follow-ups only:

1. Compact `query_edit` wire DTO — measured; deferred (see [query-edit-ipc-perf.md](./query-edit-ipc-perf.md)); ADR required before contract change.
2. Residual private `Result<_, String>` helpers inside engine/emit — public Host boundaries use `DomainError` / typed responses.

---

## Follow-ups before calling migration done

1. Electron E2E + packaged Desktop fingerprint against the final stabilization commit (this tree).
