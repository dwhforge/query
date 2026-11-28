//! Shared JSON fixtures under `packages/contracts/fixtures/wire-contract-phase0.1`
//! (ADR-0056 Phase 0.1). Same files are loaded by TypeScript `sharedFixtures.test.ts`.

use std::fs;
use std::path::PathBuf;

use dwh_engine::KeyMapDirtyDelta;
use dwh_pipeline::{KeyMapDef, ObjectTarget, PgImportRegistry, Project};

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../packages/contracts/fixtures/wire-contract-phase0.1")
}

fn load(name: &str) -> String {
    let path = fixture_dir().join(name);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

#[test]
fn shared_object_target_local() {
    let t: ObjectTarget = serde_json::from_str(&load("object_target_local.json")).unwrap();
    assert!(matches!(t, ObjectTarget::Local(id) if id == "main"));
}

#[test]
fn shared_object_target_external() {
    let t: ObjectTarget = serde_json::from_str(&load("object_target_external.json")).unwrap();
    match t {
        ObjectTarget::External {
            reference_id,
            kind,
            id,
        } => {
            assert_eq!(reference_id, "ref_1");
            assert_eq!(kind.as_str(), "query");
            assert_eq!(id, "q_orders");
        }
        other => panic!("expected external: {other:?}"),
    }
}

#[test]
fn shared_project_minimal_deserializes_and_skips_root_path_on_write() {
    let project: Project = serde_json::from_str(&load("project_minimal.json")).unwrap();
    assert_eq!(project.id, "p1");
    assert_eq!(project.root_path.as_deref(), Some("/tmp/fixture/project.json"));
    let out = serde_json::to_value(&project).unwrap();
    assert!(out.get("root_path").is_none(), "root_path skipped: {out}");
}

#[test]
fn shared_keymap_def_and_dirty_delta() {
    let map: KeyMapDef = serde_json::from_str(&load("keymap_def.json")).unwrap();
    assert_eq!(map.id, "map_1");
    assert_eq!(map.from_column, "from");

    let delta: KeyMapDirtyDelta = serde_json::from_str(&load("keymap_dirty_delta.json")).unwrap();
    assert_eq!(delta.upserts.len(), 1);
    assert_eq!(delta.deleted_from_parts.len(), 1);
    assert_eq!(delta.baselines.len(), 1);
}

#[test]
fn shared_pg_import_registry() {
    let reg: PgImportRegistry = serde_json::from_str(&load("pg_import_registry.json")).unwrap();
    assert_eq!(reg.prefixes, vec!["lab_".to_string()]);
    assert_eq!(reg.rule_schemas, vec!["public".to_string()]);
    assert_eq!(reg.relations.len(), 1);
    assert!(reg.relations[0].write_back);
}
