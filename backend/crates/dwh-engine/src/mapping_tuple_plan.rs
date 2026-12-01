//! Full-tuple Mapping plan / resolve (ADR-0056 Phase D; ADR-0049 Suggest Right, ADR-0050
//! Find Matches, ADR-0051 unified Matching workspace).
//!
//! Pure, all-or-nothing preparation of one private Mapping result from selected complete
//! tuples. Consumes Rust's exact merge decisions ([`MatchingMergeItem`]) — there is no second
//! replacement policy. Nothing here persists; the caller folds the planned map through
//! `mapping_apply_plan` (atomic Mapping + Apply).

use crate::matching::{MatchingMergeItem, MatchingMergeOutcome};
use dwh_pipeline::{
    DomainError, find_apply_key_map_id_for_join, resolve_join_step, ApplyKeyMapOutputBinding, JoinBindingProbe,
    KeyMapDef, KeyMapEntry, KeyMapJoinCtx, KeyMapStorage, ProbeSide, Workspace,
};
use dwh_pipeline::query_edit::new_id;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use ts_rs::TS;

/// One selected complete target (never the scalar Auto proposal DTO).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
#[serde(rename_all = "camelCase")]
pub struct TupleMappingSelection {
    pub left_on: Vec<String>,
    pub right_on: Vec<String>,
    pub from_parts: Vec<String>,
    pub output_values: Vec<String>,
}

/// Compatible Mapping (if any) for a Join plus the relation shape a new one would have.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct TupleMappingResolution {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub map: Option<KeyMapDef>,
    pub name: String,
    pub from_columns: Vec<String>,
    pub output_columns: Vec<String>,
}

/// Private prepared map + the Apply context that binds it atomically to the Join.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct TupleMappingPlan {
    pub map: KeyMapDef,
    pub join_ctx: KeyMapJoinCtx,
}

/// JSON identity, never a presentation label or a trimmed scalar.
pub fn tuple_identity(parts: &[String]) -> String {
    serde_json::to_string(parts).unwrap_or_default()
}

/// Why a complete tuple cannot be represented by a ready Mapping (NULL cannot reach this typed wire).
pub fn tuple_mapping_block(parts: &[String]) -> Option<&'static str> {
    if parts.is_empty() {
        return Some("No Join key fields are available.");
    }
    if parts.iter().any(|p| p.trim().is_empty()) {
        return Some("Empty or whitespace-only values cannot be represented by a ready Mapping. They are not NULL or the literal ∅.");
    }
    None
}

/// Aligned, named, non-null, non-blank tuple Mapping gate.
pub fn confirm_tuple_mapping(left_on: &[String], right_on: &[String], from: &[String], to: &[String]) -> Result<(), DomainError> {
    let n = left_on.len();
    if n == 0 || n != right_on.len() || from.len() != n || to.len() != n {
        return Err(DomainError::validation("Mapping requires all aligned source and candidate Join fields."));
    }
    let unique: HashSet<String> = left_on.iter().map(|c| c.to_lowercase()).collect();
    if left_on.iter().any(|c| c.trim().is_empty()) || right_on.iter().any(|c| c.trim().is_empty()) || unique.len() != n {
        return Err(DomainError::validation("Full tuple Mapping requires named Join fields and unique left destination columns."));
    }
    match tuple_mapping_block(from).or_else(|| tuple_mapping_block(to)) {
        Some(block) => Err(DomainError::validation(block)),
        None => Ok(()),
    }
}

fn compatible(map: &KeyMapDef, from_columns: &[String], output_columns: &[String]) -> bool {
    matches!(map.storage, KeyMapStorage::Seed)
        && !map.is_range_scd()
        && tuple_identity(&map.from_columns_eff()) == tuple_identity(from_columns)
        && tuple_identity(&map.output_columns_eff()) == tuple_identity(output_columns)
}

/// Read-only selection shared by batch preparation and the workbench baseline.
/// `strict_attached`: a Mapping already attached to the Join that is not tuple-compatible refuses.
pub fn resolve_tuple_mapping(
    ws: &Workspace,
    probe: &JoinBindingProbe,
    strict_attached: bool,
) -> Result<TupleMappingResolution, DomainError> {
    let from_columns: Vec<String> = probe.left_on.iter().enumerate().map(|(i, c)| format!("from_{}_{c}", i + 1)).collect();
    let output_columns: Vec<String> = probe.right_on.iter().enumerate().map(|(i, c)| format!("to_{}_{c}", i + 1)).collect();
    let name = format!(
        "Join aliases {} ({}) → {} ({})",
        probe.host_query_id,
        probe.left_on.join(", "),
        probe.right_query_id,
        probe.right_on.join(", ")
    );
    let preferred_id = find_apply_key_map_id_for_join(ws, probe);
    let preferred = preferred_id.as_ref().and_then(|id| ws.key_maps.iter().find(|m| &m.id == id));
    if strict_attached && preferred_id.is_some() && !preferred.is_some_and(|m| compatible(m, &from_columns, &output_columns)) {
        return Err(DomainError::conflict("The Join already uses an incompatible Mapping. Review it before applying full tuples; no Mapping was changed."));
    }
    let map = match preferred.filter(|m| compatible(m, &from_columns, &output_columns)) {
        Some(m) => Some(m.clone()),
        None => ws.key_maps.iter().find(|m| m.name == name && compatible(m, &from_columns, &output_columns)).cloned(),
    };
    Ok(TupleMappingResolution { map, name, from_columns, output_columns })
}

/// Pure, all-or-nothing batch preparation (explicit full-tuple decisions; ADR-0050).
/// Resolves the map and indexes its rows once, then prepares one private result.
pub fn plan_batch_tuple_mapping(
    ws: &Workspace,
    ctx: &KeyMapJoinCtx,
    selections: &[TupleMappingSelection],
    authorized: Option<&[MatchingMergeItem]>,
) -> Result<TupleMappingPlan, DomainError> {
    prepare_tuples(ws, ctx, selections, true, authorized)
}

/// Suggest Right retains its single-row behavior and never authorizes replacement.
pub fn plan_tuple_mapping(ws: &Workspace, ctx: &KeyMapJoinCtx, selection: &TupleMappingSelection) -> Result<TupleMappingPlan, DomainError> {
    prepare_tuples(ws, ctx, std::slice::from_ref(selection), false, None)
}

fn prepare_tuples(
    ws: &Workspace,
    ctx: &KeyMapJoinCtx,
    selections: &[TupleMappingSelection],
    batch: bool,
    authorized: Option<&[MatchingMergeItem]>,
) -> Result<TupleMappingPlan, DomainError> {
    if selections.is_empty() {
        return Err(DomainError::validation("Select at least one complete tuple before applying a batch."));
    }
    if resolve_join_step(ws, ctx) != Some(ctx.join_step_index) {
        return Err(DomainError::conflict("Join changed. Reopen Suggest Right before adding a Mapping."));
    }
    let resolved = resolve_tuple_mapping(ws, &ctx.probe(), batch)?;
    let TupleMappingResolution { map: existing, name, from_columns, output_columns } = resolved;
    let base = existing.unwrap_or_else(|| {
        let mut m = KeyMapDef::new(new_id("map", &name, ws.key_maps.iter().map(|m| m.id.as_str())), name.clone());
        m.from_columns = from_columns.clone();
        m.output_columns = output_columns.clone();
        m
    });
    let mut entries = base.entries.clone();
    let mut positions: HashMap<String, usize> = HashMap::new();
    let mut duplicates: HashSet<String> = HashSet::new();
    for (i, entry) in entries.iter().enumerate() {
        let key = tuple_identity(&entry.from_parts);
        if positions.insert(key.clone(), i).is_some() {
            duplicates.insert(key);
        }
    }
    let merge: Option<HashMap<String, &MatchingMergeItem>> =
        authorized.map(|items| items.iter().map(|item| (tuple_identity(&item.map_key), item)).collect());
    let mut seen: HashSet<String> = HashSet::new();
    let fail = |key: &str, message: &str| -> DomainError {
        let msg = if batch {
            format!("Source tuple {key}: {message}")
        } else {
            message.to_owned()
        };
        DomainError::validation(msg)
    };
    for selection in selections {
        let key = tuple_identity(&selection.from_parts);
        if ctx.left_on != selection.left_on || ctx.right_on != selection.right_on {
            return Err(fail(
                &key,
                "Join fields changed. Reopen Find Matches before applying a batch.",
            ));
        }
        confirm_tuple_mapping(
            &selection.left_on,
            &selection.right_on,
            &selection.from_parts,
            &selection.output_values,
        )
        .map_err(|e| fail(&key, e.message()))?;
        if seen.contains(&key) || duplicates.contains(&key) {
            return Err(fail(
                &key,
                "Mapping contains duplicate From tuples. Resolve duplicates in Mapping first.",
            ));
        }
        seen.insert(key.clone());
        let index = positions.get(&key).copied();
        let old = index.map(|i| entries[i].clone());
        let old_outputs = old.as_ref().map(|e| e.output_values.clone());
        let proposed = tuple_identity(&selection.output_values);
        if let Some(merge) = &merge {
            // Consume Rust's exact decision, not another client-side replacement policy.
            // Refuse if the actual local document differs from the authorized merge basis.
            let item = merge.get(&key).filter(|item| {
                matches!(item.outcome, MatchingMergeOutcome::Add | MatchingMergeOutcome::Replace | MatchingMergeOutcome::AlreadyMatches)
            });
            let authorized_ok = item.is_some_and(|item| {
                tuple_identity(item.proposed_outputs.as_deref().unwrap_or(&[])) == proposed
                    && if item.outcome == MatchingMergeOutcome::Add {
                        old.is_none()
                    } else {
                        old_outputs.as_ref().is_some_and(|o| tuple_identity(item.live_outputs.as_deref().unwrap_or(&[])) == tuple_identity(o))
                    }
            });
            if !authorized_ok {
                return Err(fail(
                    &key,
                    "Mapping changed or tuple is not authorized. Review changes again.",
                ));
            }
            if item.is_some_and(|i| i.outcome == MatchingMergeOutcome::AlreadyMatches)
                && tuple_identity(old_outputs.as_deref().unwrap_or(&[])) != proposed
            {
                return Err(fail(&key, "Mapping no longer matches the authorized tuple."));
            }
        } else if old_outputs.as_ref().is_some_and(|outs| {
            outs.iter().enumerate().any(|(i, v)| !v.is_empty() && selection.output_values.get(i) != Some(v))
        }) {
            return Err(fail(
                &key,
                "This From tuple already has different output values. Review the existing Mapping; no values were overwritten.",
            ));
        }
        let row = KeyMapEntry {
            from_parts: selection.from_parts.clone(),
            output_values: selection.output_values.clone(),
            attrs: old.map(|e| e.attrs).unwrap_or_default(),
        };
        match index {
            Some(i) => entries[i] = row,
            None => entries.push(row),
        }
    }
    if batch {
        if !duplicates.is_empty() {
            return Err(DomainError::validation("Mapping contains duplicate From tuples. Resolve duplicates in Mapping first."));
        }
        // Validate the entire ready map without publishing any trim/clean result.
        for entry in &entries {
            confirm_tuple_mapping(
                &ctx.left_on,
                &ctx.right_on,
                &entry.from_parts,
                &entry.output_values,
            )
            .map_err(|e| {
                DomainError::validation(format!(
                    "Mapping source tuple {} is not ready to Apply: {}",
                    tuple_identity(&entry.from_parts),
                    e.message()
                ))
            })?;
        }
        let candidate = KeyMapDef {
            entries: entries.clone(),
            ..base.clone()
        };
        candidate.validate().map_err(|e| {
            DomainError::validation(format!(
                "Mapping cannot represent this batch under the existing KeyMap validation rules: {e}. No tuple values were normalized or written."
            ))
        })?;
    }
    let bindings = |on: &[String]| -> Vec<ApplyKeyMapOutputBinding> {
        output_columns
            .iter()
            .zip(on)
            .map(|(map_column, dest)| ApplyKeyMapOutputBinding { map_column: map_column.clone(), destination_column: dest.clone() })
            .collect()
    };
    let join_ctx = KeyMapJoinCtx {
        probe_side: Some(ProbeSide::Left),
        apply_left_on: Some(ctx.left_on.clone()),
        apply_right_on: Some(ctx.right_on.clone()),
        output_column_left: ctx.left_on.first().cloned(),
        output_column_right: ctx.right_on.first().cloned(),
        output_bindings_left: Some(bindings(&ctx.left_on)),
        output_bindings_right: Some(bindings(&ctx.right_on)),
        ..ctx.clone()
    };
    Ok(TupleMappingPlan { map: KeyMapDef { entries, ..base }, join_ctx })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dwh_pipeline::{JoinType, TransformationStep};

    fn ws(maps: Vec<KeyMapDef>) -> Workspace {
        serde_json::from_value(serde_json::json!({
            "focus_query_id": "fact",
            "key_maps": maps,
            "queries": [
                { "id": "fact", "name": "fact", "steps": [
                    { "type": "Join", "payload": { "right_query_id": "dim", "join_type": "left",
                        "left_on": ["a", "b"], "right_on": ["x", "y"] } } ] },
                { "id": "dim", "name": "dim", "steps": [] },
            ],
        }))
        .unwrap()
    }

    fn ctx() -> KeyMapJoinCtx {
        KeyMapJoinCtx {
            host_query_id: "fact".into(), join_step_index: 0, right_query_id: "dim".into(),
            left_on: vec!["a".into(), "b".into()], right_on: vec!["x".into(), "y".into()],
            join_type: JoinType::Left, probe_side: None, apply_left_on: None, apply_right_on: None,
            output_column_left: None, output_column_right: None, output_bindings_left: None,
            output_bindings_right: None, join_rewrite: None,
        }
    }

    fn sel(from: [&str; 2], to: [&str; 2]) -> TupleMappingSelection {
        TupleMappingSelection {
            left_on: vec!["a".into(), "b".into()], right_on: vec!["x".into(), "y".into()],
            from_parts: from.iter().map(|s| s.to_string()).collect(),
            output_values: to.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn seeded(rows: &[([&str; 2], [&str; 2])]) -> KeyMapDef {
        let p = resolve_tuple_mapping(&ws(vec![]), &ctx().probe(), true).unwrap();
        let mut m = KeyMapDef::new("m_existing", p.name);
        m.from_columns = p.from_columns;
        m.output_columns = p.output_columns;
        m.entries = rows
            .iter()
            .map(|(f, t)| KeyMapEntry::parts_multi(f.iter().map(|s| s.to_string()).collect(), t.iter().map(|s| s.to_string()).collect()))
            .collect();
        m
    }

    fn item(from: [&str; 2], outcome: MatchingMergeOutcome, proposed: [&str; 2], live: Option<[&str; 2]>) -> MatchingMergeItem {
        MatchingMergeItem {
            map_key: from.iter().map(|s| s.to_string()).collect(),
            outcome,
            affected_source_rows: 1,
            proposed_outputs: Some(proposed.iter().map(|s| s.to_string()).collect()),
            live_outputs: live.map(|l| l.iter().map(|s| s.to_string()).collect()),
        }
    }

    #[test]
    fn new_map_has_atomic_apply_ctx_and_tuple_columns() {
        let plan = plan_batch_tuple_mapping(&ws(vec![]), &ctx(), &[sel(["1", "2"], ["p", "q"])], None).unwrap();
        assert_eq!(plan.map.from_columns, vec!["from_1_a", "from_2_b"]);
        assert_eq!(plan.map.output_columns, vec!["to_1_x", "to_2_y"]);
        assert_eq!(plan.join_ctx.probe_side, Some(ProbeSide::Left));
        assert_eq!(plan.join_ctx.output_bindings_left.as_ref().unwrap()[1].destination_column, "b");
        assert_eq!(plan.join_ctx.output_bindings_right.as_ref().unwrap()[1].destination_column, "y");
        assert_eq!(plan.map.entries.len(), 1);
    }

    #[test]
    fn overwrite_is_refused_without_authorization_and_idempotent_when_equal() {
        let m = seeded(&[(["1", "2"], ["p", "q"])]);
        let w = ws(vec![m]);
        let same = plan_batch_tuple_mapping(&w, &ctx(), &[sel(["1", "2"], ["p", "q"])], None).unwrap();
        assert_eq!(same.map.entries.len(), 1);
        let err = plan_batch_tuple_mapping(&w, &ctx(), &[sel(["1", "2"], ["p", "DIFF"])], None).unwrap_err();
        assert!(
            err.message().contains("no values were overwritten") && err.message().starts_with("Source tuple"),
            "{err}"
        );
        // Single-row (Suggest Right) never authorizes replacement and does not prefix the key.
        let single = plan_tuple_mapping(&w, &ctx(), &sel(["1", "2"], ["p", "DIFF"])).unwrap_err();
        assert!(single.message().starts_with("This From tuple"));
    }

    #[test]
    fn authorized_replace_requires_exact_live_basis() {
        let m = seeded(&[(["1", "2"], ["p", "q"])]);
        let w = ws(vec![m]);
        let replacement = sel(["1", "2"], ["p2", "q2"]);
        let ok = item(["1", "2"], MatchingMergeOutcome::Replace, ["p2", "q2"], Some(["p", "q"]));
        let plan = plan_batch_tuple_mapping(&w, &ctx(), std::slice::from_ref(&replacement), Some(&[ok.clone()])).unwrap();
        assert_eq!(plan.map.entries[0].output_values, vec!["p2", "q2"]);
        // Live basis moved → refuse. Wrong outcome → refuse. Empty authorization → refuse.
        let moved = item(["1", "2"], MatchingMergeOutcome::Replace, ["p2", "q2"], Some(["zz", "zz"]));
        assert!(plan_batch_tuple_mapping(&w, &ctx(), std::slice::from_ref(&replacement), Some(&[moved])).is_err());
        let wrong = item(["1", "2"], MatchingMergeOutcome::NeedsExplicitReplace, ["p2", "q2"], Some(["p", "q"]));
        assert!(plan_batch_tuple_mapping(&w, &ctx(), std::slice::from_ref(&replacement), Some(&[wrong])).is_err());
        assert!(plan_batch_tuple_mapping(&w, &ctx(), std::slice::from_ref(&replacement), Some(&[])).is_err());
        // `add` claims absence but the row exists → refuse.
        let add = item(["1", "2"], MatchingMergeOutcome::Add, ["p2", "q2"], None);
        assert!(plan_batch_tuple_mapping(&w, &ctx(), std::slice::from_ref(&replacement), Some(&[add])).is_err());
        // already_matches while the live row differs from the selection → refuse.
        let am = item(["1", "2"], MatchingMergeOutcome::AlreadyMatches, ["p2", "q2"], Some(["p", "q"]));
        assert!(plan_batch_tuple_mapping(&w, &ctx(), std::slice::from_ref(&replacement), Some(&[am])).is_err());
    }

    #[test]
    fn duplicate_from_tuples_refuse_in_selection_and_in_map() {
        let w = ws(vec![]);
        let dup = [sel(["1", "2"], ["p", "q"]), sel(["1", "2"], ["p", "q"])];
        assert!(plan_batch_tuple_mapping(&w, &ctx(), &dup, None).unwrap_err().to_string().contains("duplicate From tuples"));
        let m = seeded(&[(["1", "2"], ["p", "q"]), (["1", "2"], ["r", "s"])]);
        let err = plan_batch_tuple_mapping(&ws(vec![m]), &ctx(), &[sel(["9", "9"], ["p", "q"])], None).unwrap_err();
        assert!(err.to_string().contains("duplicate From tuples"), "{err}");
    }

    #[test]
    fn incomplete_misaligned_and_blank_tuples_are_refused() {
        let w = ws(vec![]);
        let mut wrong_join = sel(["1", "2"], ["p", "q"]);
        wrong_join.left_on = vec!["wrong".into(), "b".into()];
        assert!(plan_batch_tuple_mapping(&w, &ctx(), &[wrong_join], None).unwrap_err().to_string().contains("Join fields changed"));
        assert!(plan_batch_tuple_mapping(&w, &ctx(), &[sel(["1", " "], ["p", "q"])], None).unwrap_err().to_string().contains("whitespace-only"));
        assert!(plan_batch_tuple_mapping(&w, &ctx(), &[], None).unwrap_err().to_string().contains("at least one"));
        let mut short = sel(["1", "2"], ["p", "q"]);
        short.output_values.pop();
        assert!(plan_batch_tuple_mapping(&w, &ctx(), &[short], None).unwrap_err().to_string().contains("aligned"));
        let mut moved = ctx();
        moved.join_step_index = 3;
        assert!(plan_batch_tuple_mapping(&w, &moved, &[sel(["1", "2"], ["p", "q"])], None).unwrap_err().to_string().contains("Join changed"));
    }

    #[test]
    fn incompatible_attached_map_blocks_batch_but_not_single_resolution() {
        // A map applied to the Join key whose shape is not tuple-compatible.
        let mut bad = KeyMapDef::new("m_bad", "bad");
        bad.entries = vec![KeyMapEntry::pair("a", "b")];
        let mut w = ws(vec![bad]);
        if let TransformationStep::Join { .. } = &w.queries[0].steps[0] {
            w.queries[0].steps.insert(0, serde_json::from_value(serde_json::json!({
                "type": "ApplyKeyMap", "payload": { "columns": ["a"], "map_id": "m_bad" } })).unwrap());
        }
        let mut c = ctx();
        c.join_step_index = 1;
        assert!(plan_batch_tuple_mapping(&w, &c, &[sel(["1", "2"], ["p", "q"])], None).unwrap_err().to_string().contains("incompatible Mapping"));
        let probe = c.probe();
        assert!(resolve_tuple_mapping(&w, &probe, true).is_err());
        let lenient = resolve_tuple_mapping(&w, &probe, false).unwrap();
        assert!(lenient.map.is_none());
    }

    #[test]
    fn batch_readiness_rejects_unrepresentable_existing_rows() {
        // Existing row with a blank output cannot be represented by a ready Mapping.
        let m = seeded(&[(["7", "8"], ["p", ""])]);
        let err = plan_batch_tuple_mapping(&ws(vec![m]), &ctx(), &[sel(["1", "2"], ["p", "q"])], None).unwrap_err();
        assert!(err.to_string().contains("not ready to Apply"), "{err}");
    }

    #[test]
    fn batch_tuple_lifecycle_for_n_1_through_6() {
        for n in 1usize..=6 {
            let selections: Vec<_> = (0..n)
                .map(|i| {
                    let a = format!("{i}");
                    let b = format!("{}", i + 10);
                    sel([&a, &b], ["p", "q"])
                })
                .collect();
            let plan = plan_batch_tuple_mapping(&ws(vec![]), &ctx(), &selections, None).unwrap();
            assert_eq!(plan.map.entries.len(), n, "n={n}");
            // Re-applying the same full batch is idempotent (no overwrite).
            let again =
                plan_batch_tuple_mapping(&ws(vec![plan.map.clone()]), &ctx(), &selections, None)
                    .unwrap();
            assert_eq!(again.map.entries.len(), n, "idempotent n={n}");
        }
    }

    #[test]
    fn trim_collision_on_from_tuple_is_refused() {
        // Two selections that share identity after JSON tuple keying collide as duplicates.
        let dup = [
            sel(["1", "2"], ["p", "q"]),
            sel(["1", "2"], ["r", "s"]),
        ];
        let err = plan_batch_tuple_mapping(&ws(vec![]), &ctx(), &dup, None).unwrap_err();
        assert!(err.to_string().contains("duplicate From tuples"), "{err}");
    }
}
