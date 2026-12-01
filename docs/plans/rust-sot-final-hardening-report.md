# Rust SoT — Final Hardening / Stabilization Report

**Branch:** `feature/moving_to_rust`  
**Baseline HEAD:** `6a9aa9ff6c2e2845ddb2bb69431432aef2483f2d`  
**API fingerprint:** compile-time `include_str!` of `backend/crates/dwh-host/src/generated/api_fingerprint.txt` (`hcf_*`)

## Completed (this increment)

### P1 — Fingerprint fail-closed
- `transitive_contract_types` / `compute_wire_fingerprint` return `Result<_, FingerprintError>`.
- Missing root/nested DTO, unreadable DTO, malformed `import type` → hard error.
- Cycles terminate via `seen`; never hash empty stand-ins.
- `export-ts-host` exits non-zero on incomplete graph.
- Tests: `fingerprint_fails_*`, `fingerprint_handles_cyclic_dto_refs`, `fingerprint_valid_transitive_graph_and_deterministic`, nested TransformationStep/KeyMapEntry preserved.

### P1 — Embed test without mutating the tree
- Replaced `embedded_fingerprint_survives_removing_source_file` (renamed `api_fingerprint.txt`) with `embedded_fingerprint_matches_compile_time_fixture` (dual `include_str!`, parallel-safe).

### P1 — Cross-client resource synchronization
- `resource_gate::ResourceGate` on `HostState`: keyed process-local mutexes + Unix `flock`.
- Wired: `save_project*`, `set_app_settings`, `set_global_connections`, `export_dbt`, `parse/build_export`, seed push/sync/remove, `matching_progress_save`.
- Settings writes use `atomic_fs`.
- Docs: `host-concurrency-model-tokio.md` §11.
- Tests: `resource_gate::*`; transport concurrent save/settings; empty Postgres → `validation`.

### P1 — Mapping CAS retry safety
- `commitMappingProjectEdit(policy: "retry" | "once")` in Application.
- UI: `createCheck` / `applyMap` use `"once"`; pure upsert/remove keep `"retry"`.
- Tests in `mappingHost.test.ts`.

### P1 — Typed public domain errors
- `mapping_tuple_plan` returns `DomainError` (validation vs conflict).
- Reference / Postgres Host boundaries map user refusals to `DomainError::validation` (not Internal via `From<String>`).
- Residual `From<String>` remains Internal-only (no wording classification).

### P2 — Invariant coverage
- Closed prioritized Partials (reverse closure fan-in, rename-chain Find Apply, derive+key_maps, SqlModel/Load root guards, Mapping create stale). Matrix updated with exact test names.

### P2 — Query edit IPC measurement
- Release `perf_sot` for N=100/1000/10000. Decision: **retain full-Project protocol**; see [query-edit-ipc-perf.md](./query-edit-ipc-perf.md).

## Architecture invariants preserved
- Rust owns domain + RPC contracts; `REGISTRY` sole catalog; generated TS contracts; Tokio transport; Application orchestration; Desktop/CLI same domain commands.

## Verification (run on this tree)
See [rust-sot-stabilization-status.md](./rust-sot-stabilization-status.md) for command list and counts after the final acceptance pass.
