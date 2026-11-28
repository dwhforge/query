# Spec: project-format-version

Merged capability contract. Policy: [ADR-0030](../../../docs/adr/0030-project-format-version.md) as corrected by [ADR-0057](../../../docs/adr/0057-canonical-domain-no-dual-representation.md) — **no automatic migration; only CURRENT is supported.**

## Requirements

### Requirement: format_version on project documents

Saved projects SHALL include integer `format_version`. The application CURRENT version is `PROJECT_FORMAT_VERSION` (currently 6). The loader SHALL accept a document only when `format_version` is present, an integer in `u32` range, and equal to CURRENT. The loader SHALL NOT migrate, stamp, or rewrite documents of any other version.

#### Scenario: Missing format_version refused
- **GIVEN** a project JSON without `format_version`
- **WHEN** loaded
- **THEN** load fails with an unsupported-document error (not treated as version 0, not migrated)

#### Scenario: Older file refused
- **GIVEN** a project with `format_version` less than CURRENT
- **WHEN** loaded
- **THEN** load fails with an unsupported-version error stating older documents are not migrated automatically
- **AND** the document value is not mutated

#### Scenario: Newer file refused
- **GIVEN** a project with `format_version` greater than CURRENT
- **WHEN** loaded
- **THEN** load fails with an unsupported-version error stating the file was written by a newer app

#### Scenario: Wrong-type format_version refused
- **GIVEN** `format_version` that is a string, float, negative, or outside `u32`
- **WHEN** loaded
- **THEN** load fails with a clear type/range error

#### Scenario: Current canonical document accepted
- **GIVEN** a project with `format_version == CURRENT` and canonical KeyMap fields (`from_columns`/`output_columns`, `from_parts`/`output_values`, Apply `columns`/`output_bindings`)
- **WHEN** loaded and saved
- **THEN** it round-trips with `format_version == CURRENT` and no legacy fields

### Requirement: Retained load-time transforms

Load SHALL still apply only current-format transforms: ADR-0033 stripping of warehouse (`source` / `query`) KeyMap row bodies, MappingCheck projection `normalize_attrs`, and secret handling. These are not version migrations.

### Requirement: Backup when replacing an older on-disk file

When saving over an existing file whose on-disk `format_version` is missing or older than CURRENT, the host SHALL write `<path>.bak` before replacing the file (first backup is not clobbered on retry). Saving SHALL refuse to overwrite a file whose version is newer than CURRENT.

#### Scenario: Save replaces legacy bytes
- **GIVEN** an on-disk project with missing or older `format_version`
- **WHEN** the app saves a current-format project to the same path
- **THEN** the previous bytes are available at `<path>.bak`
