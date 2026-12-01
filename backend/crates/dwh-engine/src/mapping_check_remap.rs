//! Confirm-remap authority for Mapping checks (ADR-0056 Phase D; ADR-0027).
//!
//! Lives in the engine because the Confirm result carries a [`KeyMapDirtyDelta`] (the exact
//! wire the warehouse Save consumes). Revision / legality gates are the pipeline's
//! `mapping_check` functions — this module only composes them with the draft-isolation and
//! baseline rules. Pure; the caller (Application) performs warehouse reads and Save.

use crate::key_map_delta::{KeyMapDirtyBaseline, KeyMapDirtyDelta};
use dwh_pipeline::{
    apply_frozen_remap_to_map, assert_remap_confirmable, FrozenRemapChange, FrozenRemapPreview, KeyMapDef,
    KeyMapEntry, KeyMapStorage, MappingCheck, Workspace,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use ts_rs::TS;

/// State of the Mapping editor tab for the map being confirmed (orchestration input).
#[derive(Serialize, Deserialize, Debug, Clone, Default, TS)]
#[serde(rename_all = "camelCase")]
pub struct OpenTabDraft {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub dirty_delta: Option<KeyMapDirtyDelta>,
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub local_draft: bool,
}

/// Confirm result: next map revision + the full-row delta for source Save.
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmRemapPlan {
    pub next_map: KeyMapDef,
    pub dirty_delta: KeyMapDirtyDelta,
    pub message: String,
}

fn entry_from_key(entry: &KeyMapEntry) -> String {
    entry.from_parts.first().map(|p| p.trim().to_owned()).unwrap_or_default()
}

/// Confirm applies only frozen changes — refuse when the open editor has unrelated unsaved
/// drafts (never silently merge / publish them).
pub fn unrelated_draft_blocks_confirm(frozen_froms: &[String], open_tab: Option<&OpenTabDraft>) -> Option<String> {
    let tab = open_tab?;
    let frozen: HashSet<String> = frozen_froms.iter().map(|f| f.trim().to_owned()).filter(|f| !f.is_empty()).collect();
    match &tab.dirty_delta {
        Some(delta) if !delta.upserts.is_empty() || !delta.deleted.is_empty() => {
            let drafted = delta
                .upserts
                .iter()
                .map(entry_from_key)
                .chain(delta.deleted.iter().map(|id| id.from_parts.first().map(|p| p.trim().to_owned()).unwrap_or_default()));
            for from in drafted {
                if !from.is_empty() && !frozen.contains(&from) {
                    return Some(format!(
                        "Mapping has unsaved edits outside the check preview (e.g. “{from}”). Save or discard them before Confirm."
                    ));
                }
            }
            None
        }
        _ if tab.local_draft => Some("Save or discard Mapping editor drafts before confirming check remap.".into()),
        _ => None,
    }
}

/// Dirty delta for Confirm: preserve attrs; freeze baselines for concurrency.
/// `prior_entries` is the authoritative pre-image (seed/ref: `map.entries`; source: warehouse rows
/// for the remapped From keys — never infer absence from empty metadata-only entries).
pub fn dirty_delta_from_frozen_remap(
    map: &KeyMapDef,
    changes: &[FrozenRemapChange],
    next_map: &KeyMapDef,
    prior_entries: Option<&[KeyMapEntry]>,
) -> Result<KeyMapDirtyDelta, String> {
    let is_source = matches!(map.storage, KeyMapStorage::Source { .. });
    if is_source && prior_entries.is_none() {
        return Err("Source Mapping Confirm requires warehouse baselines for the remapped From keys.".into());
    }
    let baseline_rows: &[KeyMapEntry] = prior_entries.unwrap_or(&map.entries);
    let prev_by_from: HashMap<String, &KeyMapEntry> = baseline_rows.iter().map(|e| (entry_from_key(e), e)).collect();
    let next_by_from: HashMap<String, &KeyMapEntry> = next_map.entries.iter().map(|e| (entry_from_key(e), e)).collect();
    let out_cols = map.output_columns_eff();
    let mut upserts = Vec::new();
    let mut baselines = Vec::new();
    for c in changes {
        let from = c.from.trim().to_owned();
        let prev = prev_by_from.get(&from).copied();
        let attrs_from_prior = prev.map(|p| p.attrs.clone()).unwrap_or_default();
        match next_by_from.get(&from) {
            Some(next) => {
                let attrs = if next.attrs.is_empty() { attrs_from_prior } else { next.attrs.clone() };
                upserts.push(KeyMapEntry { attrs, ..(*next).clone() });
            }
            None => upserts.push(KeyMapEntry {
                from_parts: vec![from.clone()],
                output_values: vec![c.to.clone()],
                attrs: attrs_from_prior,
            }),
        }
        baselines.push(match prev {
            Some(prev) => {
                let mut attrs: BTreeMap<String, Option<String>> =
                    map.editable_columns.iter().map(|col| (col.clone(), prev.attrs.get(col).cloned())).collect();
                for (k, v) in &prev.attrs {
                    attrs.insert(k.clone(), Some(v.clone()));
                }
                KeyMapDirtyBaseline {
                    from_parts: prev.from_parts.clone(),
                    valid_from: None,
                    existed: true,
                    outputs: out_cols
                        .iter()
                        .enumerate()
                        .map(|(i, col)| (col.clone(), prev.output_values.get(i).cloned().unwrap_or_default()))
                        .collect(),
                    attrs,
                }
            }
            // Absence only after a real prior read (source) or a seed entries scan.
            None => KeyMapDirtyBaseline {
                from_parts: vec![from],
                valid_from: None,
                existed: false,
                outputs: out_cols.iter().map(|col| (col.clone(), String::new())).collect(),
                attrs: BTreeMap::new(),
            },
        });
    }
    Ok(KeyMapDirtyDelta { upserts, deleted: vec![], baselines })
}

/// Build the next map revision for Confirm (literal: only frozen changes). The caller MUST fold
/// it via `mapping_apply_plan` `upsert` (+ source Save with the delta) — never patch `key_maps` alone.
pub fn confirm_frozen_check_remap(
    frozen: &FrozenRemapPreview,
    ws: &Workspace,
    checks: &[MappingCheck],
    prior_entries: Option<&[KeyMapEntry]>,
    open_tab: Option<&OpenTabDraft>,
) -> Result<ConfirmRemapPlan, String> {
    let map = ws.key_maps.iter().find(|m| m.id == frozen.map_id);
    let check = checks
        .iter()
        .find(|c| c.id == frozen.check_id)
        .ok_or_else(|| format!("Check “{}” not found — refresh and retry.", frozen.check_id))?;
    assert_remap_confirmable(frozen, map, Some(ws), Some(check))?;
    let froms: Vec<String> = frozen.changes.iter().map(|c| c.from.clone()).collect();
    if let Some(blocked) = unrelated_draft_blocks_confirm(&froms, open_tab) {
        return Err(blocked);
    }
    let map = map.expect("assert_remap_confirmable proved the map exists");
    let is_source = matches!(map.storage, KeyMapStorage::Source { .. });
    let prior: Option<&[KeyMapEntry]> = if is_source { prior_entries } else { Some(prior_entries.unwrap_or(&map.entries)) };
    if is_source && prior.is_none() {
        return Err("Source Mapping Confirm needs warehouse baselines for remapped keys — refresh and retry.".into());
    }
    let next_map = apply_frozen_remap_to_map(map, frozen, Some(ws), Some(check), prior)?;
    let dirty_delta = dirty_delta_from_frozen_remap(map, &frozen.changes, &next_map, prior)?;
    let message = format!("Check remap confirmed · {} link(s) via Mapping", frozen.changes.len());
    Ok(ConfirmRemapPlan { next_map, dirty_delta, message })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dwh_pipeline::{
        key_map_revision, CheckInputRevision, MappingCheckProjection, QueryDef, TransformationStep,
    };

    fn map(rows: &[(&str, &str)]) -> KeyMapDef {
        let mut m = KeyMapDef::new("m1", "m");
        m.entries = rows.iter().map(|(f, t)| KeyMapEntry::pair(*f, *t)).collect();
        m
    }

    fn ws(map: KeyMapDef) -> Workspace {
        Workspace {
            queries: vec![QueryDef {
                id: "host".into(),
                name: "host".into(),
                steps: vec![TransformationStep::CustomSql { raw_sql: "select 1".into() }],
                execution: Default::default(),
            }],
            focus_query_id: "host".into(),
            key_maps: vec![map],
        }
    }

    fn check() -> MappingCheck {
        MappingCheck {
            id: "c1".into(), name: "c".into(), map_id: "m1".into(), input_refs: vec!["host".into()],
            group_attributes: vec![], cohort_predicate: String::new(),
            projection: MappingCheckProjection::LabV1, allow_decisions: vec![],
        }
    }

    fn frozen(w: &Workspace, changes: &[(&str, &str)]) -> FrozenRemapPreview {
        FrozenRemapPreview {
            check_id: "c1".into(), map_id: "m1".into(),
            expected_map_revision: key_map_revision(w.key_maps.first(), Some(w)),
            expected_input_revisions: dwh_pipeline::collect_input_revisions(w, &check()),
            changes: changes.iter().map(|(f, t)| FrozenRemapChange { from: f.to_string(), to: t.to_string() }).collect(),
            previewed_at: "2026-01-01T00:00:00Z".into(),
        }
    }

    #[test]
    fn confirm_remaps_only_frozen_rows_and_freezes_baselines() {
        let w = ws(map(&[("a", "1"), ("b", "2")]));
        let plan = confirm_frozen_check_remap(&frozen(&w, &[("a", "9"), ("c", "3")]), &w, &[check()], None, None).unwrap();
        let outs: Vec<_> = plan.next_map.entries.iter().map(|e| (e.from_parts[0].as_str(), e.output_values[0].as_str())).collect();
        assert_eq!(outs, vec![("a", "9"), ("b", "2"), ("c", "3")]);
        assert_eq!(plan.dirty_delta.upserts.len(), 2);
        let existed: Vec<bool> = plan.dirty_delta.baselines.iter().map(|b| b.existed).collect();
        assert_eq!(existed, vec![true, false]);
        assert_eq!(plan.dirty_delta.baselines[0].outputs["to"], "1");
    }

    #[test]
    fn confirm_refuses_stale_mapping_moved_inputs_and_empty_preview() {
        let w = ws(map(&[("a", "1")]));
        let f = frozen(&w, &[("a", "9")]);
        let drifted = ws(map(&[("a", "changed")]));
        let err = confirm_frozen_check_remap(&f, &drifted, &[check()], None, None).unwrap_err();
        assert!(err.to_string().contains("Mapping changed since preview"), "{err}");
        // Known input revision moved at confirm → refuse.
        let mut moved = frozen(&w, &[("a", "9")]);
        moved.expected_input_revisions =
            vec![CheckInputRevision { ref_id: "host".into(), revision: Some("v3:other".into()), unknown_reason: None }];
        let err = confirm_frozen_check_remap(&moved, &w, &[check()], None, None).unwrap_err();
        assert!(err.to_string().contains("Inputs changed since preview"), "{err}");
        assert!(confirm_frozen_check_remap(&frozen(&w, &[]), &w, &[check()], None, None).unwrap_err().to_string().contains("No From→To"));
        assert!(confirm_frozen_check_remap(&f, &w, &[], None, None).unwrap_err().to_string().contains("not found"));
    }

    #[test]
    fn confirm_refuses_unrelated_drafts_composites_and_unread_source_baselines() {
        let w = ws(map(&[("a", "1")]));
        let f = frozen(&w, &[("a", "9")]);
        let draft = OpenTabDraft {
            dirty_delta: Some(KeyMapDirtyDelta { upserts: vec![KeyMapEntry::pair("zzz", "0")], ..Default::default() }),
            local_draft: true,
        };
        assert!(confirm_frozen_check_remap(&f, &w, &[check()], None, Some(&draft)).unwrap_err().to_string().contains("outside the check preview"));
        let local = OpenTabDraft { dirty_delta: None, local_draft: true };
        assert!(confirm_frozen_check_remap(&f, &w, &[check()], None, Some(&local)).unwrap_err().to_string().contains("Save or discard"));
        let same = OpenTabDraft {
            dirty_delta: Some(KeyMapDirtyDelta { upserts: vec![KeyMapEntry::pair("a", "9")], ..Default::default() }),
            local_draft: false,
        };
        assert!(confirm_frozen_check_remap(&f, &w, &[check()], None, Some(&same)).is_ok());
        let mut composite = map(&[("a", "1")]);
        composite.from_columns = vec!["x".into(), "y".into()];
        let cw = ws(composite);
        let err = confirm_frozen_check_remap(&frozen(&cw, &[("a", "9")]), &cw, &[check()], None, None).unwrap_err();
        assert!(err.to_string().contains("arity-1"), "{err}");
        let mut source = map(&[]);
        source.storage = KeyMapStorage::Source { source: "s".into(), table: "t".into(), connection_id: None, db_schema: None };
        let sw = ws(source);
        let err = confirm_frozen_check_remap(&frozen(&sw, &[("a", "9")]), &sw, &[check()], None, None).unwrap_err();
        assert!(err.to_string().contains("warehouse baselines"), "{err}");
    }
}
