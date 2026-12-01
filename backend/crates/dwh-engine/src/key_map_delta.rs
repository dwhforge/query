//! KeyMap dirty-delta DTOs + single validator (ADR-0022 / ADR-0024).
//!
//! Wire JSON is accepted at the RPC boundary; DB writers consume
//! [`ValidatedMappingDelta`] only.

use dwh_pipeline::{KeyMapEntry, KeyMapRowId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use ts_rs::TS;

/// Warehouse row snapshot at first local edit of a Mapping row (row-level concurrency).
///
/// Row identity is [`KeyMapRowId`]: flat wire fields `fromParts` + optional `validFrom`
/// (range SCD only). Wire is camelCase and inbound-only (UI → host): `#[serde(default)]`
/// fields are optional in TS (ADR-0056 Phase 0).
#[derive(Serialize, Deserialize, Debug, Clone, Default, TS)]
#[serde(rename_all = "camelCase")]
pub struct KeyMapDirtyBaseline {
    /// Business key (From tuple).
    pub from_parts: Vec<String>,
    /// Range SCD: `valid_from` column value of the baselined row. Absent for static maps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub valid_from: Option<String>,
    /// false → row must be absent (insert).
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub existed: bool,
    /// Frozen output column → value at first local edit (name-keyed).
    #[serde(default)]
    #[ts(as = "Option<BTreeMap<String, String>>", optional)]
    pub outputs: BTreeMap<String, String>,
    /// Editable attrs: JSON `null` ≡ SQL NULL; string (incl. `""`) ≡ that value.
    #[serde(default)]
    #[ts(as = "Option<BTreeMap<String, Option<String>>>", optional)]
    pub attrs: BTreeMap<String, Option<String>>,
}

impl KeyMapDirtyBaseline {
    /// Canonical row identity of this baseline.
    pub fn row_id(&self) -> KeyMapRowId {
        KeyMapRowId {
            from_parts: self.from_parts.clone(),
            valid_from: self.valid_from.clone(),
        }
    }
}

/// Wire is camelCase and inbound-only; see [`KeyMapDirtyBaseline`].
#[derive(Serialize, Deserialize, Debug, Clone, Default, TS)]
#[serde(rename_all = "camelCase")]
pub struct KeyMapDirtyDelta {
    pub upserts: Vec<KeyMapEntry>,
    /// Row deletes by canonical identity ([ADR-0024](../../../docs/adr/0024-keymap-composite.md)):
    /// static maps `fromParts` only; range SCD `fromParts` + `validFrom` (one version).
    #[serde(default)]
    #[ts(as = "Option<Vec<KeyMapRowId>>", optional)]
    pub deleted: Vec<KeyMapRowId>,
    /// Per-row baselines frozen for the dirty session (preferred over table content_hash).
    #[serde(default)]
    #[ts(as = "Option<Vec<KeyMapDirtyBaseline>>", optional)]
    pub baselines: Vec<KeyMapDirtyBaseline>,
}

/// Canonical, DB-ready mapping change set.
/// Fields are private — construct only via [`validate_mapping_delta`].
#[derive(Debug, Clone)]
pub struct ValidatedMappingDelta {
    upserts: Vec<KeyMapEntry>,
    /// Normalized row identities (arity-checked, trimmed, no empty parts).
    deletes: Vec<KeyMapRowId>,
    /// Baseline per row identity, keyed by [`KeyMapRowId::token`].
    baselines: HashMap<String, KeyMapDirtyBaseline>,
}

impl ValidatedMappingDelta {
    pub fn upserts(&self) -> &[KeyMapEntry] {
        &self.upserts
    }

    pub fn deletes(&self) -> &[KeyMapRowId] {
        &self.deletes
    }

    pub fn baselines(&self) -> &HashMap<String, KeyMapDirtyBaseline> {
        &self.baselines
    }

    pub fn baseline_list(&self) -> Vec<KeyMapDirtyBaseline> {
        self.baselines.values().cloned().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.upserts.is_empty() && self.deletes.is_empty()
    }
}

fn normalize_from_parts(parts: &[String], arity: usize, ctx: &str) -> Result<Vec<String>, String> {
    if parts.len() != arity {
        return Err(format!(
            "refused: {ctx} from_parts len {} ≠ arity {arity} ({parts:?})",
            parts.len()
        ));
    }
    let out: Vec<String> = parts.iter().map(|p| p.trim().to_string()).collect();
    // Reject — never drop empty cells (that would shift a composite key).
    if out.iter().any(|p| p.is_empty()) {
        return Err(format!(
            "refused: {ctx} has empty from part (arity {arity}): {parts:?}"
        ));
    }
    Ok(out)
}

fn normalize_entry(entry: &KeyMapEntry, arity: usize) -> Result<KeyMapEntry, String> {
    let parts = normalize_from_parts(&entry.from_parts, arity, "upsert")?;
    let outs = entry.output_values.clone();
    if outs.is_empty() || outs.iter().any(|v| v.trim().is_empty()) {
        return Err(format!("refused: empty output for from {parts:?}"));
    }
    let mut out = entry.clone();
    out.from_parts = parts;
    out.output_values = outs;
    Ok(out)
}

/// Normalize a wire row identity (delete / baseline): arity + trim, and enforce the
/// static (`valid_from` absent) vs range-SCD (`valid_from` required) shape.
fn normalize_row_id(
    raw: &KeyMapRowId,
    arity: usize,
    range_scd: Option<&str>,
    ctx: &str,
) -> Result<KeyMapRowId, String> {
    let from_parts = normalize_from_parts(&raw.from_parts, arity, ctx)?;
    let valid_from = match (range_scd, raw.valid_from.as_deref()) {
        (None, None) => None,
        (None, Some(_)) => {
            return Err(format!(
                "refused: {ctx} for static map must not carry valid_from ({from_parts:?})"
            ));
        }
        (Some(col), v) => {
            let t = v.map(str::trim).filter(|s| !s.is_empty());
            Some(
                t.ok_or_else(|| {
                    format!("refused: range SCD {ctx} requires {col} for from {from_parts:?}")
                })?
                .to_string(),
            )
        }
    };
    Ok(KeyMapRowId {
        from_parts,
        valid_from,
    })
}

/// Build a validated delta. `range_scd` is the `valid_from` column name when the map is
/// range SCD (row identity = From + valid_from), `None` for static maps (identity = From).
/// When wire `baselines` is non-empty, every upsert/delete row identity must have a
/// matching baseline.
pub fn validate_mapping_delta(
    delta: &KeyMapDirtyDelta,
    from_arity: usize,
    range_scd: Option<&str>,
) -> Result<ValidatedMappingDelta, String> {
    if from_arity == 0 {
        return Err("refused: from_arity must be ≥ 1".into());
    }

    let mut upserts = Vec::with_capacity(delta.upserts.len());
    let mut seen_ups: HashSet<String> = HashSet::new();
    for e in &delta.upserts {
        let norm = normalize_entry(e, from_arity)?;
        let id = KeyMapRowId::from_entry_with_col(&norm, range_scd)?;
        if !seen_ups.insert(id.token()) {
            return Err(format!("refused: duplicate upsert for row {id:?}"));
        }
        upserts.push(norm);
    }

    let mut deletes: Vec<KeyMapRowId> = Vec::new();
    let mut seen_del: HashSet<String> = HashSet::new();
    for raw in &delta.deleted {
        let id = normalize_row_id(raw, from_arity, range_scd, "delete")?;
        let key = id.token();
        if !seen_del.insert(key.clone()) {
            return Err(format!("refused: duplicate delete for row {id:?}"));
        }
        if seen_ups.contains(&key) {
            return Err(format!(
                "refused: row {id:?} appears in both upserts and deletes"
            ));
        }
        deletes.push(id);
    }

    let mut baselines: HashMap<String, KeyMapDirtyBaseline> = HashMap::new();
    for b in &delta.baselines {
        let id = normalize_row_id(&b.row_id(), from_arity, range_scd, "baseline")?;
        let key = id.token();
        if baselines.contains_key(&key) {
            return Err(format!("refused: duplicate baseline for row {id:?}"));
        }
        let mut nb = b.clone();
        nb.from_parts = id.from_parts;
        nb.valid_from = id.valid_from;
        baselines.insert(key, nb);
    }

    if !delta.baselines.is_empty() {
        let mut required: Vec<(String, KeyMapRowId)> = Vec::new();
        for e in &upserts {
            let id = KeyMapRowId::from_entry_with_col(e, range_scd)?;
            required.push((id.token(), id));
        }
        for d in &deletes {
            required.push((d.token(), d.clone()));
        }
        for (key, id) in &required {
            let b = baselines
                .get(key)
                .ok_or_else(|| format!("refused: missing baseline for row {id:?}"))?;
            if seen_del.contains(key) && !b.existed {
                return Err(format!(
                    "refused: delete baseline for {id:?} must have existed=true"
                ));
            }
        }
    }

    Ok(ValidatedMappingDelta {
        upserts,
        deletes,
        baselines,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const VF: &str = "valid_from";

    fn upsert(from: &str, to: &str) -> KeyMapEntry {
        KeyMapEntry::pair(from, to)
    }

    fn scd_upsert(from: &str, to: &str, vf: &str) -> KeyMapEntry {
        let mut e = KeyMapEntry::pair(from, to);
        e.attrs.insert(VF.into(), vf.into());
        e
    }

    fn baseline(from: &str, existed: bool, to: &str) -> KeyMapDirtyBaseline {
        let mut outputs = BTreeMap::new();
        if !to.is_empty() {
            outputs.insert("to".into(), to.into());
        }
        KeyMapDirtyBaseline {
            from_parts: vec![from.into()],
            valid_from: None,
            existed,
            outputs,
            attrs: BTreeMap::new(),
        }
    }

    fn scd_baseline(from: &str, vf: &str, existed: bool) -> KeyMapDirtyBaseline {
        KeyMapDirtyBaseline {
            valid_from: Some(vf.into()),
            ..baseline(from, existed, "")
        }
    }

    fn rid(from: &str) -> KeyMapRowId {
        KeyMapRowId::static_key(vec![from.into()])
    }

    fn scd_rid(from: &str, vf: &str) -> KeyMapRowId {
        KeyMapRowId::versioned(vec![from.into()], vf)
    }

    #[test]
    fn rejects_empty_part_in_composite_delete() {
        let delta = KeyMapDirtyDelta {
            upserts: vec![],
            deleted: vec![KeyMapRowId::static_key(vec!["A".into(), "".into()])],
            baselines: vec![KeyMapDirtyBaseline {
                from_parts: vec!["A".into(), "".into()],
                existed: true,
                ..Default::default()
            }],
        };
        let err = validate_mapping_delta(&delta, 2, None).unwrap_err();
        assert!(err.to_string().contains("empty from part"), "{err}");
    }

    #[test]
    fn requires_baseline_for_each_key_when_any_present() {
        let delta = KeyMapDirtyDelta {
            upserts: vec![upsert("A", "Y")],
            deleted: vec![],
            baselines: vec![],
        };
        assert!(validate_mapping_delta(&delta, 1, None).is_ok());

        let delta2 = KeyMapDirtyDelta {
            upserts: vec![upsert("A", "Y")],
            deleted: vec![],
            baselines: vec![baseline("B", true, "X")],
        };
        let err = validate_mapping_delta(&delta2, 1, None).unwrap_err();
        assert!(err.to_string().contains("missing baseline"), "{err}");
    }

    #[test]
    fn static_deletes_use_from_parts_only() {
        let delta = KeyMapDirtyDelta {
            upserts: vec![],
            deleted: vec![rid("A")],
            baselines: vec![baseline("A", true, "X")],
        };
        let v = validate_mapping_delta(&delta, 1, None).unwrap();
        assert_eq!(v.deletes(), &[rid("A")]);
    }

    #[test]
    fn static_delete_with_valid_from_refused() {
        let delta = KeyMapDirtyDelta {
            upserts: vec![],
            deleted: vec![scd_rid("A", "2020-01-01")],
            baselines: vec![],
        };
        let err = validate_mapping_delta(&delta, 1, None).unwrap_err();
        assert!(err.to_string().contains("must not carry valid_from"), "{err}");
    }

    #[test]
    fn rename_needs_both_baselines() {
        let delta = KeyMapDirtyDelta {
            upserts: vec![upsert("B", "X")],
            deleted: vec![rid("A")],
            baselines: vec![baseline("A", true, "X"), baseline("B", false, "")],
        };
        let v = validate_mapping_delta(&delta, 1, None).unwrap();
        assert_eq!(v.deletes().len(), 1);
        assert_eq!(v.upserts().len(), 1);
    }

    #[test]
    fn rejects_upsert_and_delete_same_key() {
        let delta = KeyMapDirtyDelta {
            upserts: vec![upsert("A", "Y")],
            deleted: vec![rid("A")],
            baselines: vec![baseline("A", true, "X")],
        };
        assert!(validate_mapping_delta(&delta, 1, None)
            .unwrap_err()
            .contains("both upserts and deletes"));
    }

    #[test]
    fn scd_allows_multi_version_upserts_for_one_business_key() {
        let delta = KeyMapDirtyDelta {
            upserts: vec![
                scd_upsert("A", "X1", "2020-01-01"),
                scd_upsert("A", "X2", "2021-01-01"),
            ],
            deleted: vec![],
            baselines: vec![
                scd_baseline("A", "2020-01-01", true),
                scd_baseline("A", "2021-01-01", false),
            ],
        };
        let v = validate_mapping_delta(&delta, 1, Some(VF)).unwrap();
        assert_eq!(v.upserts().len(), 2);
        assert_eq!(v.baselines().len(), 2);
        assert!(v.baselines().contains_key(&scd_rid("A", "2021-01-01").token()));
    }

    #[test]
    fn scd_refuses_duplicate_upsert_same_valid_from() {
        let delta = KeyMapDirtyDelta {
            upserts: vec![
                scd_upsert("A", "X1", "2020-01-01"),
                scd_upsert("A", "X2", " 2020-01-01 "),
            ],
            deleted: vec![],
            baselines: vec![],
        };
        let err = validate_mapping_delta(&delta, 1, Some(VF)).unwrap_err();
        assert!(err.to_string().contains("duplicate upsert"), "{err}");
    }

    #[test]
    fn scd_upsert_without_valid_from_refused() {
        let delta = KeyMapDirtyDelta {
            upserts: vec![upsert("A", "X")],
            deleted: vec![],
            baselines: vec![],
        };
        let err = validate_mapping_delta(&delta, 1, Some(VF)).unwrap_err();
        assert!(err.to_string().contains("requires valid_from"), "{err}");
    }

    #[test]
    fn scd_delete_requires_valid_from() {
        let delta = KeyMapDirtyDelta {
            upserts: vec![],
            deleted: vec![rid("A")],
            baselines: vec![],
        };
        let err = validate_mapping_delta(&delta, 1, Some(VF)).unwrap_err();
        assert!(err.to_string().contains("requires valid_from"), "{err}");
    }

    #[test]
    fn scd_delete_one_version_vs_other_version_upsert_ok() {
        // Delete v2020, upsert v2021 of the same business key: distinct row identities.
        let delta = KeyMapDirtyDelta {
            upserts: vec![scd_upsert("A", "X2", "2021-01-01")],
            deleted: vec![scd_rid("A", "2020-01-01")],
            baselines: vec![
                scd_baseline("A", "2020-01-01", true),
                scd_baseline("A", "2021-01-01", true),
            ],
        };
        let v = validate_mapping_delta(&delta, 1, Some(VF)).unwrap();
        assert_eq!(v.deletes(), &[scd_rid("A", "2020-01-01")]);
        assert_eq!(v.upserts().len(), 1);
    }

    #[test]
    fn scd_refuses_upsert_and_delete_same_row_identity() {
        let delta = KeyMapDirtyDelta {
            upserts: vec![scd_upsert("A", "X", "2020-01-01")],
            deleted: vec![scd_rid("A", "2020-01-01")],
            baselines: vec![],
        };
        let err = validate_mapping_delta(&delta, 1, Some(VF)).unwrap_err();
        assert!(err.to_string().contains("both upserts and deletes"), "{err}");
    }

    #[test]
    fn scd_baseline_keyed_by_version_missing_version_refused() {
        let delta = KeyMapDirtyDelta {
            upserts: vec![scd_upsert("A", "X", "2021-01-01")],
            deleted: vec![],
            // Baseline for a different version of the same business key does not cover it.
            baselines: vec![scd_baseline("A", "2020-01-01", true)],
        };
        let err = validate_mapping_delta(&delta, 1, Some(VF)).unwrap_err();
        assert!(err.to_string().contains("missing baseline"), "{err}");
    }

    #[test]
    fn scd_duplicate_baseline_same_version_refused_different_version_ok() {
        let dup = KeyMapDirtyDelta {
            upserts: vec![],
            deleted: vec![],
            baselines: vec![
                scd_baseline("A", "2020-01-01", true),
                scd_baseline("A", "2020-01-01", true),
            ],
        };
        assert!(validate_mapping_delta(&dup, 1, Some(VF))
            .unwrap_err()
            .contains("duplicate baseline"));
        let ok = KeyMapDirtyDelta {
            baselines: vec![
                scd_baseline("A", "2020-01-01", true),
                scd_baseline("A", "2021-01-01", true),
            ],
            ..Default::default()
        };
        assert!(validate_mapping_delta(&ok, 1, Some(VF)).is_ok());
    }

    #[test]
    fn wire_uses_deleted_and_valid_from() {
        let delta: KeyMapDirtyDelta = serde_json::from_str(
            r#"{"upserts":[],"deleted":[{"fromParts":["A"],"validFrom":"2020-01-01"}],
                "baselines":[{"fromParts":["A"],"validFrom":"2020-01-01","existed":true}]}"#,
        )
        .unwrap();
        assert_eq!(delta.deleted, vec![scd_rid("A", "2020-01-01")]);
        assert_eq!(delta.baselines[0].valid_from.as_deref(), Some("2020-01-01"));
        // Legacy field is not soft-read.
        let legacy: KeyMapDirtyDelta =
            serde_json::from_str(r#"{"upserts":[],"deletedFromParts":[["A"]]}"#).unwrap();
        assert!(legacy.deleted.is_empty());
    }
}
