# Phase 1a verification — KeyMap authority + ProjectContext

**Baseline:** `0081d3f982dfd4ca0c7b3b798ae641a20e4466f7`  
**Prior reviewed HEAD:** `b99d56052608bad02e4e43ea8445d3e5a9ffced6`  
**Correction slice:** `f5969a9a90cdf13afc609b72d51a56453b87343f`  
**Policy:** [ADR-0057](../adr/0057-canonical-domain-no-dual-representation.md), [ADR-0030](../adr/0030-project-format-version.md) — CURRENT format only; no automatic migration.

## Commits

| Slice | SHA | Notes |
|-------|-----|-------|
| ProjectContext | `1453281` | Accepted |
| KeyMap canonicalize (format v6) | `49b74e2` | Superseded: migration removed |
| Write authority (partial) | `d1362fc` | Partial |
| Canonical runtime contracts | `755b873` / `b99d560` | Accepted models; migration retained (corrected below) |
| No-legacy + Source bind + SCD | `f5969a9` | Refuse ≠6; import≠universal auth; SCD production gate + full-set |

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

## Trust model

Local Desktop / single-user project document is SoT. Host is request-scoped. `PgImportRegistry` is **not** a universal authorization registry. Residual: client may omit or forge import rows — multi-user / Host-held session out of Phase 1a.

## Advisory lock / TX

Unchanged: `BEGIN` → `pg_advisory_xact_lock` → … → `COMMIT`. Lock only coordinates protocol participants.

## Tests run

| Suite | Result |
|-------|--------|
| `dwh-pipeline` `project::` | 18 ok (refuse older; accept v6) |
| `dwh-pipeline` `source_write_*` | 2 ok (manual allow; import identity) |
| `dwh-engine` `scd_*` | 10 ok (production `refuse_scd_resulting_state`) |
| `dwh-host` `commands::keymap` | 4 ok |

## Environmental blockers

- `DWH_PG_DSN` unset → live PG mutation / concurrent writers not run here.
- Desktop/CLI wall timings: open.
- Full workspace `cargo test` Electron hang historically; not acceptance here.

## Non-goals

- Phase 1b Matching domain authority
