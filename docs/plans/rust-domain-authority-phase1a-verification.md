# Phase 1a verification — KeyMap authority + ProjectContext

**Baseline:** `0081d3f982dfd4ca0c7b3b798ae641a20e4466f7`  
**Reviewed HEAD (incomplete):** `d1362fc65250557fb4c98a990572e929af96b64f`  
**Canonical + SCD + trust slice:** *(this commit — pin SHA after land)*  
**Policy:** [ADR-0057](../adr/0057-canonical-domain-no-dual-representation.md) — canonical runtime/contracts; migration-private legacy only.

## Commits

| Slice | SHA | Notes |
|-------|-----|-------|
| ProjectContext | `1453281` | Accepted |
| KeyMap canonicalize (format v6 dual→tuple on disk) | `49b74e2` | Migration fold |
| Write authority (partial) | `d1362fc` | Validate-on-write, SCD check, import gate |
| Canonical runtime + SCD resulting-state + trust | *(this commit)* | Dual fields removed from models/contracts; SCD replace identity; empty/unmatched registry refuses |

## Write-boundary gates (Host)

1. `KeyMapDef::validate()` on every `write_key_map_with_delta`.
2. Range-SCD resulting-state: after deletes under `pg_advisory_xact_lock`, exclude live intervals whose **From + valid_from** match an upsert (replace), then refuse half-open overlap among remaining + proposed. UPDATE/INSERT join includes `valid_from` when range SCD.
3. Source writes: `source_write_import_refusal` — **absent**, **empty**, or **unmatched** registry refuses. Affirmative authorization requires a matching relation with `write_back: true`. Application must pass `project.pg_import` as-is (never synthesize empty).

## Trust model

Host is request-scoped. The open project document (client-supplied) is the SoT for `pg_import`. Missing policy information is not authorization. Residual: a forged client document with `write_back: true` is not cryptographically bound — Host-held session or signed project is out of Phase 1a scope.

## Advisory lock / TX

`apply_validated_delta_to_postgres` runs `BEGIN` → `pg_advisory_xact_lock` → baseline verify → deletes → SCD check → upserts → `COMMIT` on the DuckDB connection with Postgres attached RW. Lock is **transaction-scoped** and only coordinates writers that take the same key (`advisory_lock_key(schema,table)`). External SQL clients that do not participate are **not** blocked by this protocol.

## Canonical model inventory

| Surface | Status |
|---------|--------|
| `KeyMapDef` / `KeyMapEntry` / `ApplyKeyMap` / DirtyDelta | Tuple-canonical; no `from_column`/`to`/`column` on runtime or contracts |
| `keymap_migrate` | Private fold for v5→v6 (not exported / not ts-rs) |
| TS `*Eff` | Thin accessors to canonical fields only |
| `validateKeyMapEntries` / `scdBound.ts` | Draft UX residual — removal when editor soft-validate delegates to Host preview/validate RPC (P2) |
| `keyMapSeedName` (F5) | Residual |

## Tests run (this slice)

| Suite | Result |
|-------|--------|
| `dwh-pipeline` `project::keymap_v6_tests` | 16 ok (migration fixtures preserved) |
| `dwh-pipeline` `source_write_*` | 2 ok (omit / empty / unmatched refuse; write_back allow) |
| `dwh-engine` `scd_*` | 9 ok (touching, replace identity, outputs-only, boundaries, insert, overlap refuse, delete+replace, multi-version) |
| `dwh-host` wire_contract fixtures + shared | ok (canonical KeyMapDef / DirtyDelta) |
| `dwh-host` `omitted_import_registry_refuses_source_write` | ok |
| `npm run typecheck -w @dwhforge/application` / `@dwhforge/ui` | ok |
| `node frontend/scripts/run-unit-tests.mjs` | ok |

## Environmental blockers (separate)

- Full workspace `cargo test` previously hung on `join_tuple_lifecycle` Electron HostProcess save/reopen — killed; not re-run as acceptance here.
- Desktop/CLI paired wall timings and portable Electron: open (environment).
- Live PostgreSQL mutation + concurrent-writer suite: requires `DWH_PG_DSN` (unset in this environment); SCD resulting-state covered by unit tests above; PG integration deferred.

## Non-goals

- Phase 1b Matching domain authority
- X-021, typed HostCommand registry
