# ADR-0057 — Canonical domain models; no dual representations

**Status:** Accepted (2026-11-29)  
**Related:** ADR-0056 (Rust domain authority), ADR-0030 (format_version), ADR-0024 / ADR-0037 (KeyMap tuples)  
**OpenSpec:** [`openspec/changes/rust-domain-authority/`](../../openspec/changes/rust-domain-authority/)

## Context

DWHQuery is in pre-production architectural development. Dual KeyMap fields (`from_column`/`from_columns`, entry `from`/`from_parts`, Apply `column`/`columns`, etc.) and TypeScript `*Eff` helpers preserved historical shapes at the cost of a permanent parallel representation on the runtime model and generated contracts.

## Decision

1. **Runtime / wire / generated contracts** expose only the cleanest canonical domain model. Prefer removal over deprecation, aliases, or soft-migrate helpers on those types.
2. **No automatic project document migration.** Historical JSON is not interpreted: there are no `migrate_v*` steps, no private migration-only types, and no version stamping on load. Do not put legacy fields on domain structs that Application/UI/CLI consume. (Rust document validation is `prepare_project_document`.)
3. Keep **`format_version`** for identification and unsupported-version detection only. **Only the CURRENT format is supported** (`PROJECT_FORMAT_VERSION`, currently `6`). A missing, older, newer, or wrongly typed `format_version` is refused with a clear error; older files are *unsupported*, not upgraded. Update fixtures/demos/docs to the current format instead of adding compatibility code. Product owner: no backward compatibility for pre-production projects.
4. Internal RPC contracts may change when all consumers update together.
5. Product principle: if we designed DWHQuery today with current experience, would this model look like this? If not, fix it — preserve workflows and integrity, not historical representations.

## Phase 1a consequences (KeyMap)

- `KeyMapDef` / `KeyMapEntry` / `ApplyKeyMap` / dirty-delta wire types are tuple-canonical only.
- `from_columns_eff` / `from_parts_eff` / Apply soft-reads of `column` are removed from the runtime API.
- The v5→v6 JSON fold (`keymap_migrate`, `migrate_v5_to_v6`) and the whole ADR-0030 migration chain (`migrate_v0_to_v1` … `migrate_v5_to_v6`) are **removed**. `Project::from_json` accepts only `format_version == 6` canonical documents.
- Retained on load: ADR-0033 `strip_source_keymap_entries`, MappingCheck `normalize_attrs`, secret handling, and current-format serde validation.
- Write-policy: `PgImportRegistry` governs **imported** Source maps only (full binding identity + write_back). Manually bound Source maps (KeyMapBindWizard) are eligible without a registry row. Do not treat a synthesized empty registry as universal authorization.

## References

- [ADR-0056](0056-rust-domain-authority.md), [ADR-0030](0030-project-format-version.md)
