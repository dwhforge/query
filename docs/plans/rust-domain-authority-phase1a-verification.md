# Phase 1a verification — KeyMap authority + ProjectContext

**Tested HEAD:** `c031b4b020d56c2d67532e3ead0fb86f374756e0` (completion: [phase1a-completion](rust-domain-authority-phase1a-completion.md))  
**Prior reviewed HEAD:** `d0046839a139673d6aed3480120e408b46d6f21b`  
**Policy:** [ADR-0057](../adr/0057-canonical-domain-no-dual-representation.md), [ADR-0030](../adr/0030-project-format-version.md) — CURRENT format only; no automatic migration.

## Commits

| Slice | SHA | Notes |
|-------|-----|-------|
| ProjectContext | `1453281` | Accepted |
| Canonical runtime contracts | `755b873` / `b99d560` | Accepted models |
| No-legacy + Source bind + SCD | `f5969a9` / `e07ce83` | Refuse ≠6; import≠universal auth; SCD production gate |
| Row identity + live PG + P2 | `120905e` | `KeyMapRowId`; Host→warehouse integ; seed-name parity |

## format_version

- `PROJECT_FORMAT_VERSION = 6` only.
- Missing / older / newer / wrong-type → refuse. No `migrate_v*`, no `keymap_migrate`.
- Retained: `strip_source_keymap_entries`, MappingCheck `normalize_attrs`, secrets, current-format validation.

## Write-boundary gates (Host)

1. `KeyMapDef::validate()` on every `write_key_map_with_delta`.
2. Range-SCD: `refuse_scd_resulting_state` (production) after deletes under `pg_advisory_xact_lock`. Full-set Source SCD rebuilds touched From keys then runs the same gate.
3. Source writes: `source_write_refusal(registry, &map)`:
   - No registry row for `map.id` → **not import-governed** (KeyMapBindWizard / manual bind) → allow.
   - Import row present → require connection + schema + table identity match, non-broken status, `write_back: true`.

## Row identity (P1 — `KeyMapRowId`)

One Rust-owned identity (`dwh-pipeline` `model.rs`, ts-rs → `packages/contracts/KeyMapRowId.ts`):

```text
KeyMapRowId { fromParts: string[]; validFrom?: string }   // camelCase wire
```

- **Business key** = `fromParts`. **Row identity** = business key for static maps; business key + `valid_from` value for `range_scd` (several versions of one business key are distinct rows).
- `token()` = `fromParts.join("\0")` (+ `"\0\0" + validFrom`); `KeyMapRowId::from_entry(entry, &KeyMapDef)` requires `attrs[valid_from_col]` for SCD.
- Wire: `KeyMapDirtyDelta.deleted: KeyMapRowId[]` (no soft read) and `KeyMapDirtyBaseline.validFrom?`.
- `validate_mapping_delta(..., range_scd)` decides duplicates, upsert+delete conflicts, and static-vs-SCD shape on the row identity token. Multi-version SCD upserts are allowed.
- Warehouse SQL: DELETE / UPDATE / INSERT / baselines use the same identity. Full-set SCD deletes only absent version identities.
- TS editor (`keyMapEditStore`) drafts identity only; Rust remains authoritative. No parallel handwritten identity models.

## Live PostgreSQL integration

Isolated cluster (local data dir `.pg-test-data/`, port `55432`, DB `dwh_phase1a_test`). Set `DWH_PG_DSN=postgresql://dwh@127.0.0.1:55432/dwh_phase1a_test`.

| Test | Result |
|------|--------|
| `key_map_pg_integ::live_manual_source_bind_upsert_read_and_hash_concurrency` | ok — manual Source write + content-hash refuse after concurrent writer |
| `key_map_pg_integ::live_scd_multi_version_delete_one_and_boundary_update` | ok — multi-version full-set; delete one version; update output/`valid_to`; rename `valid_from` |
| `key_map_pg_integ::live_scd_overlap_refuses_and_rolls_back_prior_deletes` | ok — overlap after DELETE rolls back under TX |
| `key_map_pg_integ::live_concurrent_independent_table_writers` | ok — two DuckDB sessions, two tables |
| `key_map_pg_integ::live_full_set_scd_duplicate_business_keys_ok_self_overlap_refused` | ok — multi-version OK; self-overlap refused before mutation |
| `dwh-host` `live_host_manual_bind_writes_and_import_write_back_succeeds` | ok — Host path manual bind + import `write_back` |
| `dwh-host` `readonly_import_does_not_change_a_writable_table` | ok — `write_back: false` leaves rows unchanged |

## P2 residuals

| Item | Status |
|------|--------|
| `keyMapSeedName` vs Rust `key_map_seed_name` | **Aligned** (sanitize_id parity + tests on both sides) |
| TS `*Eff` | Defaulting wrappers over canonical fields only; remove when call sites use fields directly ([X-023](zero-manual-domain-mapping-exceptions.md)) |
| Rust `valid_*_col_eff` | SCD column defaulting (not dual IR); optional rename later |
| Draft `validateKeyMapEntries` | Documented removal conditions on the function; not a Save gate |

## Trust model

Local Desktop / single-user project document is SoT. Host is request-scoped. `PgImportRegistry` is **not** a universal authorization registry. Residual: client may omit or forge import rows — multi-user / Host-held session out of Phase 1a.

## Advisory lock / TX

`BEGIN` → `pg_advisory_xact_lock` → … → `COMMIT` / `ROLLBACK`. Lock only coordinates protocol participants.

## Unit suites (also run)

| Suite | Result |
|-------|--------|
| `dwh-engine` `key_map_pg_integ` (with DSN) | 5 ok |
| `dwh-host` `commands::keymap` (with DSN) | 5 ok |
| `dwh-engine` `key_map_delta` / `key_map_write` (row identity + SCD) | previously 54 ok @ row-id slice |
| `dwh-pipeline` `key_map_seed_name_sanitize_parity` | ok |

## Remaining limitations

- Live PG tests skip when `DWH_PG_DSN` unset (CI must export DSN against an isolated instance).
- Write-result `content_hash` is computed from the submitted upsert set (cheap UI token); concurrency prefers row baselines; full-table hash check is the fallback path.
- Desktop/CLI wall timings: open.
- Full workspace `cargo test` Electron hang historically; not acceptance here.
- Phase 1b Matching domain authority: **not started**.

## Non-goals

- Phase 1b Matching domain authority
- Reintroducing automatic project migration / dual KeyMap scalars
