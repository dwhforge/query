//! Serde wire fixtures for ADR-0056 Phase 0 strong contracts (ts-rs → `packages/contracts`).
//!
//! Fixture identity: `wire-contract-phase0-v1`. These JSON shapes must stay aligned with the
//! generated TypeScript (`ObjectTarget.ts`, `Project.ts`, `KeyMapDirtyDelta.ts`). If a fixture
//! changes, regenerate contracts (`npm run types:generate`) and review Application call sites.

use dwh_engine::KeyMapDirtyDelta;
use dwh_pipeline::{KeyMapRowId, ObjectKind, ObjectTarget, Project, TransformationStep};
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
fn project_ignores_legacy_root_path_and_never_serializes_it() {
    let wire = json!({
        "format_version": 6,
        "id": "p1",
        "name": "Fixture",
        // Legacy: ignored (session path is Host ProjectContext).
        "root_path": "/tmp/fixture/project.json",
        "workspace": { "queries": [], "focus_query_id": "main" }
    });
    let project: Project = serde_json::from_value(wire).unwrap();
    assert_eq!(project.id, "p1");

    let out = serde_json::to_value(&project).unwrap();
    assert!(
        out.get("root_path").is_none(),
        "root_path must not be on Project: {out}"
    );
}

#[test]
fn key_map_dirty_delta_camel_case_round_trips() {
    let wire = json!({
        "upserts": [{ "from_parts": ["a"], "output_values": ["b"] }],
        "deleted": [{ "fromParts": ["y", "z"] }, { "fromParts": ["s"], "validFrom": "2020-01-01" }],
        "baselines": [{
            "fromParts": ["a"],
            "validFrom": "2020-01-01",
            "existed": true,
            "outputs": { "to": "b" },
            "attrs": { "note": null, "label": "L" }
        }]
    });
    let delta: KeyMapDirtyDelta = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(
        delta.deleted,
        vec![
            KeyMapRowId::static_key(vec!["y".to_string(), "z".to_string()]),
            KeyMapRowId::versioned(vec!["s".to_string()], "2020-01-01"),
        ]
    );
    assert_eq!(delta.baselines.len(), 1);
    assert_eq!(delta.baselines[0].from_parts, vec!["a".to_string()]);
    assert_eq!(delta.baselines[0].valid_from.as_deref(), Some("2020-01-01"));
    assert_eq!(delta.baselines[0].attrs.get("note"), Some(&None));

    let out = serde_json::to_value(&delta).unwrap();
    assert!(out.get("deleted").is_some());
    assert!(out.get("deletedFromParts").is_none());
    assert!(out.get("deleted_from_parts").is_none());
    assert_eq!(out["deleted"][1]["validFrom"], "2020-01-01");
    assert!(out["deleted"][0].get("validFrom").is_none());
    assert!(out["baselines"][0].get("fromParts").is_some());
    assert_eq!(out["baselines"][0]["validFrom"], "2020-01-01");
    let back: KeyMapDirtyDelta = serde_json::from_value(out).unwrap();
    assert_eq!(back.deleted, delta.deleted);
    assert_eq!(back.baselines[0].outputs, delta.baselines[0].outputs);
}
