//! Serde wire fixtures for ADR-0056 Phase 0 strong contracts (ts-rs → `packages/contracts`).
//!
//! Fixture identity: `wire-contract-phase0-v1`. These JSON shapes must stay aligned with the
//! generated TypeScript (`ObjectTarget.ts`, `Project.ts`, `KeyMapDirtyDelta.ts`). If a fixture
//! changes, regenerate contracts (`npm run types:generate`) and review Application call sites.

use dwh_engine::KeyMapDirtyDelta;
use dwh_pipeline::{ObjectKind, ObjectTarget, Project, TransformationStep};
use serde_json::json;

#[test]
fn object_target_local_string_round_trips() {
    let wire = json!("main");
    let t: ObjectTarget = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(t, ObjectTarget::Local("main".into()));
    assert_eq!(serde_json::to_value(&t).unwrap(), wire);
}

#[test]
fn object_target_external_object_round_trips() {
    let wire = json!({
        "scope": "reference",
        "reference_id": "ref_1",
        "kind": "query",
        "id": "q_orders"
    });
    let t: ObjectTarget = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(
        t,
        ObjectTarget::External {
            reference_id: "ref_1".into(),
            kind: ObjectKind::Query,
            id: "q_orders".into(),
        }
    );
    assert_eq!(serde_json::to_value(&t).unwrap(), wire);
}

#[test]
fn transformation_step_uses_adjacent_type_payload_tag() {
    let wire = json!({
        "type": "Join",
        "payload": {
            "right_query_id": { "scope": "reference", "reference_id": "r", "kind": "query", "id": "q" },
            "join_type": "left",
            "left_on": ["a"],
            "right_on": ["b"]
        }
    });
    let step: TransformationStep = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(serde_json::to_value(&step).unwrap(), wire);

    let limit = json!({ "type": "Limit", "payload": { "n": 10 } });
    let step: TransformationStep = serde_json::from_value(limit.clone()).unwrap();
    assert_eq!(serde_json::to_value(&step).unwrap(), limit);
}

#[test]
fn project_serialization_skips_root_path() {
    let wire = json!({
        "format_version": 5,
        "id": "p1",
        "name": "Fixture",
        // Legacy / runtime-only field: accepted on input, never written on output.
        "root_path": "/tmp/fixture/project.json",
        "workspace": { "queries": [], "focus_query_id": "main" }
    });
    let project: Project = serde_json::from_value(wire).unwrap();
    assert_eq!(project.root_path.as_deref(), Some("/tmp/fixture/project.json"));

    let out = serde_json::to_value(&project).unwrap();
    assert!(
        out.get("root_path").is_none(),
        "root_path must not be serialized: {out}"
    );
}

#[test]
fn key_map_dirty_delta_camel_case_round_trips() {
    let wire = json!({
        "upserts": [{ "from": "a", "from_parts": ["a"], "output_values": ["b"] }],
        "deletedFroms": ["x"],
        "deletedFromParts": [["y", "z"]],
        "baselines": [{
            "fromParts": ["a"],
            "existed": true,
            "to": "",
            "outputs": { "to": "b" },
            "attrs": { "note": null, "label": "L" }
        }]
    });
    let delta: KeyMapDirtyDelta = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(delta.deleted_froms, vec!["x".to_string()]);
    assert_eq!(delta.deleted_from_parts, vec![vec!["y".to_string(), "z".to_string()]]);
    assert_eq!(delta.baselines.len(), 1);
    assert_eq!(delta.baselines[0].from_parts, vec!["a".to_string()]);
    assert_eq!(delta.baselines[0].attrs.get("note"), Some(&None));

    let out = serde_json::to_value(&delta).unwrap();
    assert!(out.get("deletedFroms").is_some());
    assert!(out.get("deleted_froms").is_none());
    assert!(out["baselines"][0].get("fromParts").is_some());
    let back: KeyMapDirtyDelta = serde_json::from_value(out).unwrap();
    assert_eq!(back.deleted_from_parts, delta.deleted_from_parts);
    assert_eq!(back.baselines[0].outputs, delta.baselines[0].outputs);
}
