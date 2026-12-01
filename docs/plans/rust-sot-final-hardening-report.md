# Rust SoT — Final Hardening Report

**Branch:** `feature/moving_to_rust`  
**Baseline HEAD at start:** `0953402734520bfa241e782bfb34982ff575f5c2`  
**Fingerprint after hardening:** `hcf_e711c57470882bb0` (compile-time embedded)

## Completed

### P0 — API fingerprint as binary contract
- Runtime filesystem lookup removed; Host reports `include_str!` of `api_fingerprint.txt`.
- Fingerprint hashes protocol + command meta (incl. `DbAffinity` / `reader_inline`) + **transitive** DTO import closure with canonicalized bodies.
- `export-ts-host` writes fingerprint + `commands.ts` atomically; `check-generated-types.sh` diffs contracts **and** fingerprint, restores the tree, fails on drift/mismatch.
- Negative tests: nested `TransformationStep` / `KeyMapEntry` / optional fields; comment-only churn ignored; identical regenerate stable; embedded fingerprint survives removing the source file after compile; Application `hostApiCompat` rejects mismatched fingerprints.

### P1 — Single RPC registry + execution metadata
- Deleted handwritten `COMMANDS` table. `register_cmd!` in `REGISTRY` is the sole declaration (name, Req, Res, handler, exec, lane, mutates, `DbAffinity`, `reader_inline`).
- `is_db_free` / `is_reader_inline` / `is_external_io` derive from registration metadata.

### P1 — Typed domain errors
- Added `dwh_pipeline::DomainError` / `DomainErrorKind`.
- KeyMap write/read public APIs return `DomainError`; conflicts use `DomainError::conflict` (message text does not select kind).
- Host maps `DomainError` → `HostError` explicitly. Residual `From<String>` is **Internal-only** (no substring Conflict classification). Preview cancel uses sentinel identity via `RpcError::from_preview_engine`. Project unsupported format uses `DomainError::unsupported`.

### P1 — Revision-safe mutations
- Mapping Check create now goes through `commitMappingEdit` (CAS on Project snapshot) instead of appending into whichever Project is current when RPC returns.

### P1 — Cross-connection resources
- Documented in `docs/plans/host-concurrency-model-tokio.md` §11 (DuckDB, HeavyScheduler, settings, Project CAS, ExternalIo).

### P1 — Invariant coverage
- Closed Missing rows for empty Append non-consequence, empty-project navigation, multi-input Append, Join-context refusals, tuple batch n=1..6, trim collision, incompatible attached map. Matrix updated with exact test names.

### P2 — Query edit payloads
- Full-Project request/response retained (correctness / dependency evidence). Compact patch DTO deferred pending ADR after IPC measurement (`perf_sot` remains the characterization harness).

## Verification notes
- `bash frontend/scripts/check-generated-types.sh` / `npm run types:check` → OK at fingerprint `hcf_e711c57470882bb0`.
- `cargo test -p dwh-pipeline --lib` → **244 passed**.
- `cargo test -p dwh-engine --lib` → **216 passed** (1 ignored).
- `cargo test -p dwh-host --lib` (serial) → **88 passed**.
- Targeted fingerprint / matching Join-context / tuple batch / query_edit invariant tests → green.
- `perf_sot` smoke (100 queries) → green; full release matrix remains `--ignored`.
- Also repaired pre-existing empty `ApplyKeyMap.columns` test fixtures that blocked pipeline/engine green.
- Full Electron E2E must still be re-run against a freshly built Host + UI for this hardening tree (prior green on pre-hardening: 110 passed / 0 failed / 2 skipped with AppErrorGuard).

## Residual
- Some matrix rows remain **Partial** (graph reverse-closure depth, Find-Apply rename tracing).
- Residual engine `Result<_, String>` paths still convert at Host as Internal until migrated to `DomainError` constructors at raise sites.
- `query_edit` wire size optimization needs a measured ADR before contract change.
