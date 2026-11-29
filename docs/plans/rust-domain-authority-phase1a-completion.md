# Phase 1a completion report — Rust KeyMap domain authority

**Tested tip (implementation):** `c031b4b020d56c2d67532e3ead0fb86f374756e0`  
**Docs pin:** _(this commit)_  
**Prior accepted HEAD:** `d0046839a139673d6aed3480120e408b46d6f21b`

## Verdict

Phase 1a KeyMap authority is **complete for review**. Canonical models, Rust-owned row identity, current-format-only load, import≠manual write policy, SCD resulting-state validation, and live PostgreSQL mutation workflows (including same-table concurrent SCD and full-set anti-join under a real PG transaction) are in place. **Do not begin Phase 1b until this report is reviewed.**

## Final acceptance slice (this tip)

| Item | Resolution |
|------|------------|
| Same-table concurrent overlapping SCD | `live_same_table_concurrent_overlapping_scd_inserts` — two DuckDB sessions, one table, one business key; exactly one writer succeeds; warehouse non-overlap holds |
| Full-set stale deletion plan | Full-set delete is a SQL anti-join against the submitted set inside a direct PG `BEGIN`…`COMMIT` with `pg_advisory_xact_lock`. Regression: `live_advisory_lock_blocks_then_full_set_replans_under_lock` |
| DuckDB TX limitation | DuckDB `postgres_execute` wraps each call in **REPEATABLE READ** and cannot hold a multi-statement write TX. KeyMap Source **writes** now use the `postgres` crate (READ COMMITTED). DuckDB ATTACH remains for catalog/read helpers |

## Architecture accepted earlier (unchanged)

- Canonical KeyMap tuple models (ADR-0057); no dual scalars; no automatic project migration (format 6 only).
- `KeyMapRowId` / generated `KeyMapRowId.ts` — business key vs From+`valid_from`.
- Manual Source bind vs PgImport `write_back` separation.
- Production SCD resulting-state validation (unit + warehouse guard).

## Regression results

| Check | Result | Wall time |
|-------|--------|-----------|
| `npm run types:check` | OK (contracts fresh) | 32.1s |
| `npm run typecheck` (application/ui/desktop/node-adapter/cli) | OK | 21.0s |
| `npm run test:unit` | OK (incl. `projectLifecycle`) | 4.3s |
| `npm run test:architecture` | OK | 0.2s |
| `dwh-engine` `key_map_pg_integ` (7, `DWH_PG_DSN` set) | OK | 1.4s |
| `dwh-engine` `key_map_delta` (15) | OK | &lt;0.1s |
| `dwh-engine` `key_map_write` (37) | OK | 0.05s |
| `dwh-host` `commands::keymap` (5) | OK | 0.7s |
| `dwh-host` wire_contract_fixtures (5) | OK | 8.2s |
| `keyMap.eff.test.ts` (seed-name parity) | OK | — |
| `npm run cli:test` | **FAIL** — `project_uid` undefined in agent create path | 0.5s |
| Desktop Electron Mapping E2E / portable | **Not run** this slice | — |

### Performance notes

- Application matching relationships sparse-index sample: **19.9ms** (10k sources) from unit suite.
- No dedicated Desktop open/save wall-clock capture this slice (`projectLifecycle` unit coverage only).
- PG integ suite ~1.4s for 7 live tests against local `dwh_phase1a_test`.

## Unverified / residual scenarios

- **CLI agent create/preview** (`dwhq-cli.spec.mjs`) fails on `project_uid` — appears unrelated to KeyMap write path; not fixed in this slice.
- **Full portable Electron acceptance** and Mapping UI E2E against live PG — not executed here.
- Baseline/content-hash checks remain **optimistic** (DuckDB read before PG TX); authoritative fence for mutations is advisory lock + READ COMMITTED TX + SCD SQL guard / full-set anti-join.
- Host keymap tests should use `--test-threads=1` under load (historical DuckDB SIGSEGV when parallelized with heavy PG work).

## Non-blocking debt (explicitly out of Phase 1a expansion)

- Structural row-identity keys vs concatenated `token()` strings.
- Canonical temporal identity representation beyond attr-carried `valid_from`.
- Remaining TypeScript seed-name / draft-validation duplication (parity documented; draft removal conditions on `validateKeyMapEntries`).
- X-021 ObjectTarget.
- Typed RPC registry.
- Full portable Electron acceptance.

## Non-goals

- Phase 1b Matching domain authority
- Reintroducing legacy project migration or dual KeyMap scalars
