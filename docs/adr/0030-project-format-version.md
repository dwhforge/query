# ADR-0030 — Project `format_version` and migrations

## Status

**Accepted** (2026-11-03). **Superseded in part by [ADR-0057](0057-canonical-domain-no-dual-representation.md) (2026-11-29): the migration chain is removed; CURRENT = 6; only CURRENT is loadable.** Decisions 2, 3, 5, 6 and the migration Consequences below are historical; read the correction first.

### Correction (ADR-0057) — no automatic migration

- `PROJECT_FORMAT_VERSION = 6` and the `format_version` field remain.
- **Load:** the document is accepted only if `format_version` is present, an integer, and **exactly CURRENT**. Missing, older (`< 6`), newer (`> 6`), and wrong-type values are refused with a clear error. Older documents are **unsupported**; they are not migrated, stamped, or rewritten.
- All `migrate_v*` functions, `migrate_v5_to_v6`, `keymap_migrate`, and `LegacyKeyMap*` types are deleted. The only load-time transforms left are ADR-0033 `strip_source_keymap_entries`, MappingCheck `normalize_attrs`, and secret handling.
- `migrate_project_document` is replaced by `prepare_project_document` (version check + strip); `peek_format_version` remains for `.bak` / refuse-future-overwrite logic on save (no new backup policy).
- Fixtures under `backend/crates/dwh-pipeline/tests/fixtures/projects/` are current-format (`v6_*`) or explicit refuse cases (`refused_*`).
 OpenSpec: [`openspec/changes/project-format-version/`](../../openspec/changes/project-format-version/).

## Context

Pre-versioned projects and soft field folds are historical context only. The durable contract is an explicit `format_version` plus refuse-unsupported load ([ADR-0057](0057-canonical-domain-no-dual-representation.md)).

This is **independent** of IPC / host protocol version ([ADR-0029](0029-typed-wire-contract.md)). It does **not** introduce immutable workspace revisions or a Parquet mapping store.

## Decision (current — ADR-0057)

1. Every saved project document includes `format_version: u32`.
2. **CURRENT** is `6` ([ADR-0057](0057-canonical-domain-no-dual-representation.md)). New projects always write `6`.
3. Load path: accept **only** `format_version == CURRENT`. Missing, older, newer, or wrong-type → refuse (unsupported). **No** in-memory `migrate_v*` chain.
4. Save path: refuse overwriting a newer-than-CURRENT on-disk document; `.bak` behavior for older/missing remains an implementation detail of `prepare_project_document` / save handlers — not a migration to CURRENT.
5. Rust remains the validator (`prepare_project_document`).
6. Fixtures are current-format (`v6_*`) or explicit refuse cases (`refused_*`).

### Historical (pre-0057; not current behavior)

Earlier revisions of this ADR described CURRENT=5 and ordered `migrate_v1…v5` stamps/folds. That chain is deleted. Capability ADRs that introduced IR changes (0036/0037/0040/0043) remain authoritative for **what** those features are, not for load-time migration.

## References

- [ADR-0013](0013-project-persistence.md), [ADR-0029](0029-typed-wire-contract.md)
