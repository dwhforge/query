//! Project document format policy: only CURRENT is accepted (ADR-0057 / ADR-0030).

use dwh_pipeline::{Project, PROJECT_FORMAT_VERSION};

const REFUSED_V0: &str = include_str!("fixtures/projects/refused_v0_missing_format_version.json");
const V6_MINIMAL: &str = include_str!("fixtures/projects/v6_minimal_duckdb.json");
const V6_SOURCE_ROWS: &str = include_str!("fixtures/projects/v6_source_keymap_with_entries.json");
const V6_APPLY: &str = include_str!("fixtures/projects/v6_apply_keymap_canonical.json");

#[test]
fn legacy_fixture_without_format_version_is_refused() {
    let err = Project::from_json(REFUSED_V0).unwrap_err();
    assert!(err.contains("format_version is missing"), "{err}");
}

#[test]
fn v6_minimal_fixture_loads() {
    let p = Project::from_json(V6_MINIMAL).unwrap();
    assert_eq!(p.format_version, PROJECT_FORMAT_VERSION);
}

#[test]
fn v6_source_keymap_rows_are_stripped_on_load() {
    let p = Project::from_json(V6_SOURCE_ROWS).unwrap();
    assert!(p.workspace.key_maps[0].entries.is_empty());
}

#[test]
fn v6_apply_keymap_fixture_loads_canonical_fields() {
    let p = Project::from_json(V6_APPLY).unwrap();
    assert_eq!(p.workspace.key_maps[0].from_columns, vec!["from".to_string()]);
    assert_eq!(p.workspace.key_maps[0].output_columns, vec!["to".to_string()]);
}
