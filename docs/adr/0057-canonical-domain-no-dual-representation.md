# ADR-0057 — Canonical domain models; no dual representations

**Status:** Accepted (2026-11-29)  
**Related:** ADR-0056 (Rust domain authority), ADR-0030 (format_version), ADR-0024 / ADR-0037 (KeyMap tuples)  
**OpenSpec:** [`openspec/changes/rust-domain-authority/`](../../openspec/changes/rust-domain-authority/)

## Context

DWHQuery is in pre-production architectural development. Dual KeyMap fields (`from_column`/`from_columns`, entry `from`/`from_parts`, Apply `column`/`columns`, etc.) and TypeScript `*Eff` helpers preserved historical shapes at the cost of a permanent parallel representation on the runtime model and generated contracts.

## Decision

1. **Runtime / wire / generated contracts** expose only the cleanest canonical domain model. Prefer removal over deprecation, aliases, or soft-migrate helpers on those types.
2. **Historical JSON interpretation** may live only in versioned Rust document migration (`migrate_project_document`) or **private migration-only types** (not `ts_rs`, not crate-root exports). Do not put migration-only fields on domain structs that Application/UI/CLI consume.
3. Keep **`format_version`** for identification and unsupported-version detection. Prefer updating fixtures/demos/docs to the current format. Automatic migration of older on-disk projects remains available where ADR-0030 already defined ordered steps; do not invent new dual runtime fields to soft-read legacy wire after migration.
4. Internal RPC contracts may change when all consumers update together.
5. Product principle: if we designed DWHQuery today with current experience, would this model look like this? If not, fix it — preserve workflows and integrity, not historical representations.

## Phase 1a consequences (KeyMap)

- `KeyMapDef` / `KeyMapEntry` / `ApplyKeyMap` / dirty-delta wire types are tuple-canonical only.
- `from_columns_eff` / `from_parts_eff` / Apply soft-reads of `column` are removed from the runtime API.
- v5→v6 JSON fold uses `keymap_migrate` private types.
- Write-policy: absent `import_registry` refuses Source writes; never treat a client-synthesized empty registry as affirmative authorization.

## References

- [ADR-0056](0056-rust-domain-authority.md), [ADR-0030](0030-project-format-version.md)
