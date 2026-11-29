# Phase 1a completion report — Rust KeyMap domain authority

**Tested tip (implementation):** _(pending commit — working tree on)_ `4b29177a07b04375ef7def900f28664d3d9e06a4` **+ Final Review fixes** (in-TX optimistic concurrency, TLS-aware connect, CLI ProjectContext fake Host, pg_locks ungranted waiter, latency probe).  
**Docs pin:** _(this commit after land)_  
**Prior docs pin / reviewed HEAD:** `4b29177a07b04375ef7def900f28664d3d9e06a4`  
**Prior implementation tip:** `c031b4b020d56c2d67532e3ead0fb86f374756e0`

## Verdict

Phase 1a KeyMap authority is **complete for Final Review**. Authoritative optimistic concurrency now runs **inside** the native PostgreSQL transaction after advisory lock acquisition; TLS-aware DSN connect preserves DuckDB/native credential semantics; CLI agent-create `project_uid` regression is fixed (fake Host returned raw `Project` instead of `ProjectContext`); concurrent lock-wait asserts an ungranted waiter in `pg_locks`. **Do not begin Phase 1b until this report is reviewed.**

## Final Review corrections (this tip)

| Item | Resolution |
|------|------------|
| Authoritative optimistic concurrency | Baseline / content-hash verify after `pg_advisory_xact_lock`, before mutation, in the same TX. Isolation: `BEGIN TRANSACTION ISOLATION LEVEL READ COMMITTED`. Reuses `verify_baselines_on_pg` / `key_map_content_hash` (no parallel validators). |
| Stale-writer refuse tests | `live_two_writers_same_static_baseline_stale_refuses`, `live_two_writers_same_scd_version_baseline_stale_refuses`, `live_full_set_expected_hash_refuses_after_concurrent_change` |
| PostgreSQL connection / TLS | Native writer parses the same DSN as DuckDB ATTACH. `sslmode=disable` → `NoTls`; `require` → `postgres-native-tls`/`native-tls`; Prefer/Allow try TLS then cleartext fallback. |
| Unsupported auth/transport | Explicitly unsupported: `verify-ca`/`verify-full` custom CA, client certificates, GSSAPI/SSPI, `peer` auth. |
| CLI `project_uid` | Cause: fake Host returned bare `Project`; CLI reads `ctx.project.project_uid`. Fake Host now returns `{ project, rootPath }` and mints `project_uid`/`format_version`. |
| P2 lock waiter | `live_advisory_lock_blocks_then_full_set_replans_under_lock` waits until waiter appears as `NOT granted` in `pg_locks` before releasing the holder. |

## Architecture accepted earlier (unchanged)

- Native PostgreSQL client for transactional Source Mapping writes; DuckDB ATTACH for catalog/reads.
- Same-table concurrent SCD + transactional full-set anti-join.
- Canonical KeyMap models / `KeyMapRowId`; format 6 only; manual Source bind ≠ PgImport `write_back`.

## Regression results

| Check | Result | Wall time |
|-------|--------|-----------|
| `key_map_pg_integ` (11, `DWH_PG_DSN` set) | OK | 6.3s |
| `dwh-engine` `key_map_delta` (15) | OK | &lt;0.1s |
| `dwh-engine` `key_map_write` (37) | OK | 0.16s |
| `dwh-host` `commands::keymap` (5) | OK | 0.68s |
| `dwh-host` `wire_contract_fixtures` (5) | OK | &lt;0.1s |
| `npm run host:build` + `npm run cli:test` | OK (agent-create fixed) | build ~3m46s; CLI 1.1s |
| `npm run types:check` | OK (contracts fresh) | 15.4s |
| `npm run typecheck` | OK | 18.6s |
| `npm run test:unit` (incl. keyMap.eff / keyMapEditStore / projectLifecycle) | OK | 4.3s |
| `npm run test:architecture` | OK | 0.2s |
| Desktop Electron e2e (`execution-states` + `mapping-create`) | OK (16/16 after harness + wizard fixes) | ~1.2m |

### Native writer latency (full-set replace, local lab PG)

| Delta size | Wall ms |
|------------|---------|
| 10 rows | 83.5 |
| 100 rows | 99.1 |
| 1 000 rows | 139.5 |

(`live_native_writer_latency_by_delta_size`, debug test profile, isolated `dwh_phase1a_test`.)

## Desktop regressions fixed in this tip (ADR-0043 / ADR-0056 / ADR-0057)

| Symptom | Cause | Fix |
|---------|-------|-----|
| Doubled Load path `/tmp/proj/tmp/proj/data/…` | E2E materializer rewrote paths to absolute while leaving `path_kind: relative` | Keep fixture relative paths; Host resolves vs project file |
| `Save the project first — relative Load paths…` in Mapping Create | Wizard called `projectRefContext(project)` without session path (path no longer on `Project`) | Pass `projectFile={projectPath}` into `MappingCreateWizard` |
| Heavy-sample e2e blank UI (`columns.join`) | Fixture used legacy ApplyKeyMap `column` + KeyMap `from`/`to` | Canonical `columns` / `from_parts` / `output_values` |

## Unverified / residual scenarios

- **SHA not yet committed** — working tree on `4b29177` + Final Review fixes; pin HEAD after commit.
- **`demo_keymap_labs::offer_lab_preview_events_with_sk`** fails on clean `4b29177` with `Column "offer_sk" does not exist on left side of join` — **pre-existing**, unrelated to native writer / concurrency. Out of Phase 1a KeyMap write scope.
- Full portable Electron pack / Mapping UI against live PG — not run.
- TLS `require` against a real TLS-only server was not exercised in this lab (local cluster is cleartext; Prefer falls back to `NoTls`).

## Non-blocking debt (explicitly out of Phase 1a expansion)

- Structural row-identity keys vs concatenated `token()` strings.
- Canonical temporal identity beyond attr-carried `valid_from`.
- Remaining TypeScript seed-name / draft-validation duplication.
- X-021 ObjectTarget; typed RPC registry.
- Fix pre-existing demo offer_sk Join preview lab.

## Non-goals

- Phase 1b Matching domain authority
- Reintroducing legacy project migration or dual KeyMap scalars
