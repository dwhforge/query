# Phase 1a verification — KeyMap authority + ProjectContext

**Baseline:** `0081d3f982dfd4ca0c7b3b798ae641a20e4466f7`  
**Scope:** Phase 1a only (no 1b). X-021, typed RPC registry, full Electron/perf acceptance remain open.

## Commits

| Slice | SHA | Notes |
|-------|-----|-------|
| ProjectContext | `1453281` | Host-owned session composition; `Project.root_path` removed |
| KeyMap canonicalize (format v6) | `49b74e2` | Tuple SoT; migration + contracts |
| Write authority + TS demotion | *(pending commit)* | Validate-on-write, SCD live overlap, import registry required for Source |

## Write-boundary gates (Host)

1. `KeyMapDef::validate()` on every `write_key_map_with_delta` (definition + entry body / upsert probe).
2. Range-SCD: after deletes under `pg_advisory_xact_lock`, `refuse_scd_overlap_with_live_rows` reads **all** live versions for affected From keys and refuses half-open overlap.
3. Source writes: `source_write_import_refusal` — omitted `import_registry` refuses; empty registry = not import-governed; broken / non-write-back refuse. Application/bridge always send at least `{ prefixes: [], relations: [] }`.

## TS demotion inventory

| Surface | Status |
|---------|--------|
| `fromColumnsEff` / `outputColumnsEff` / `fromPartsEff` / `outputValuesEff` | Thin draft helpers; F6 parity on outputs; not write authority |
| `validateKeyMapEntries` + `scdBound.ts` | Draft UX only; Host validate + SCD lock own Save |
| `importWriteRefusal` (UI) | Messaging only |
| `keyMapSeedName` (F5) | **Residual** — still drifts from Rust `key_map_seed_name` |
| SCD epoch units (F7) | **Residual** — TS ms vs Rust seconds; accept/reject set must match; no shared fixture yet |
| Client-supplied registry | **Residual** — Host is request-scoped; full trust needs Host session or project-document resolution |

## Tests run (local)

- `dwh-engine`: `scd_adjacent_half_open_touching_ok_overlap_refused`
- `dwh-host`: `omitted_import_registry_refuses_source_write`, `readonly_and_broken_imports_refuse_before_the_warehouse`
- `dwh-pipeline`: `source_write_refuses_omitted_registry`

## Non-goals / open

- Phase 1b Matching domain authority
- X-021, typed HostCommand registry
- Electron portable / paired HostProcess wall timings
