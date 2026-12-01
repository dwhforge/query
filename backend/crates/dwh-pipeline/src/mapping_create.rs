//! Query-based Mapping creation domain (ADR-0056 Phase D, ADR-0034 / ADR-0037).
//!
//! Owns plan → validate → commit: relation column allocation, Fields-restore legality,
//! schema-evidence freshness (basis fingerprints), consumer evidence, id allocation and
//! the atomic fold (patches + Mapping upsert) onto a project snapshot. The wizard draft
//! (form state) stays in the UI; Application only sequences calls through the single
//! `mapping_create_plan` Host command.

use crate::graph_authoring::{basis_query_fingerprints, step_dependencies};
use crate::mapping_apply::upsert_key_map_into_project;
use crate::model::{KeyMapAuthoringContext, KeyMapDef, KeyMapStorage, QueryDef, TransformationStep, Workspace};
use crate::project::Project;
use crate::query_edit::new_id;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use ts_rs::TS;

/// Session-only wizard draft — never serialized into a Project.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct MappingCreateDraft {
    pub name: String,
    pub source_query_id: String,
    pub source_columns: Vec<String>,
    pub target_query_id: String,
    pub target_column: String,
    /// ADR-0037: ordered target fields; when non-empty, wins over `target_column`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub target_columns: Option<Vec<String>>,
    /// Columns chosen for last-Fields restore, keyed by query id.
    #[serde(default)]
    pub restore_columns_by_query: BTreeMap<String, Vec<String>>,
}

/// Observed schema from describe — never mutated with planned restores.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
#[serde(rename_all = "camelCase")]
pub struct SchemaEvidence {
    pub query_id: String,
    pub output_columns: Vec<String>,
    /// Columns immediately before the last SelectColumns when that is the last step.
    pub upstream_columns: Option<Vec<String>>,
    pub digest: String,
    /// Query id → steps fingerprint for this evidence's dependency basis.
    pub basis_query_defs: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
#[serde(rename_all = "camelCase")]
pub struct QueryFieldsPatch {
    pub query_id: String,
    /// Full SelectColumns list after append.
    pub columns: Vec<String>,
    pub before: Vec<String>,
    pub after: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
#[serde(rename_all = "camelCase")]
pub struct QueryConsumer {
    pub query_id: String,
    pub query_name: String,
    pub via: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct MappingCreatePlan {
    pub project_id: String,
    pub map: KeyMapDef,
    pub authoring_context: KeyMapAuthoringContext,
    /// Expected step fingerprints at review (touched queries ∪ evidence basis); re-checked at commit.
    pub expected_query_defs: BTreeMap<String, String>,
    pub schema_evidence: Vec<SchemaEvidence>,
    pub patches: Vec<QueryFieldsPatch>,
    pub consumers: Vec<QueryConsumer>,
    pub warnings: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum MappingCreateApplyResult {
    Applied {
        #[serde(rename = "opId")]
        op_id: String,
        #[serde(rename = "mapId")]
        map_id: String,
        map: KeyMapDef,
        message: String,
    },
    Stale {
        #[serde(rename = "opId")]
        op_id: String,
        reason: String,
    },
    Error {
        #[serde(rename = "opId")]
        op_id: String,
        reason: String,
    },
}

fn fold(s: &str) -> String {
    s.trim().to_lowercase()
}

/// Trimmed, non-empty, case-insensitively unique, order preserved.
pub fn unique_ordered(cols: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    cols.iter()
        .map(|c| c.trim())
        .filter(|c| !c.is_empty() && seen.insert(c.to_lowercase()))
        .map(str::to_owned)
        .collect()
}

pub fn is_local_query_id(id: &str) -> bool {
    !id.trim().is_empty() && !id.starts_with("xref:")
}

/// Ordered selected target fields (ADR-0037); falls back to the legacy single column.
pub fn draft_target_columns(draft: &MappingCreateDraft) -> Vec<String> {
    match draft.target_columns.as_ref().filter(|c| !c.is_empty()) {
        Some(cols) => unique_ordered(cols),
        None => unique_ordered(std::slice::from_ref(&draft.target_column)),
    }
}

/// Keep restores only for queries still in the source/target pair.
pub fn restores_for_pair(
    restores: &BTreeMap<String, Vec<String>>,
    source_query_id: &str,
    target_query_id: &str,
) -> BTreeMap<String, Vec<String>> {
    restores
        .iter()
        .filter(|(id, cols)| (*id == source_query_id || *id == target_query_id) && !id.is_empty() && !cols.is_empty())
        .map(|(id, cols)| (id.clone(), cols.clone()))
        .collect()
}

/// Physical relation column names — unique within the seed CSV header (From… + outputs).
/// Authoring context keeps the original query column names.
pub fn allocate_map_relation_columns(
    source_columns: &[String],
    preferred_outputs: &[String],
) -> Result<(Vec<String>, Vec<String>), String> {
    let from_columns = unique_ordered(source_columns);
    if from_columns.is_empty() {
        return Err("allocateMapRelationColumns: empty From columns".into());
    }
    let mut used: HashSet<String> = from_columns.iter().map(|c| c.to_lowercase()).collect();
    let wants: Vec<String> = if preferred_outputs.is_empty() {
        vec!["to".into()]
    } else {
        preferred_outputs
            .iter()
            .map(|c| if c.trim().is_empty() { "to".to_owned() } else { c.trim().to_owned() })
            .collect()
    };
    let output_columns = wants
        .into_iter()
        .map(|want| {
            let mut name = want.clone();
            if used.contains(&name.to_lowercase()) {
                let mut i = 2;
                while used.contains(&format!("{want}_{i}").to_lowercase()) {
                    i += 1;
                }
                name = format!("{want}_{i}");
            }
            used.insert(name.to_lowercase());
            name
        })
        .collect();
    Ok((from_columns, output_columns))
}

/// Planned output after applying a Fields patch for this query (if any).
pub fn planned_output_columns(evidence: &SchemaEvidence, patches: &[QueryFieldsPatch]) -> Vec<String> {
    patches
        .iter()
        .find(|p| p.query_id == evidence.query_id)
        .map(|p| p.after.clone())
        .unwrap_or_else(|| evidence.output_columns.clone())
}

/// Last-Fields restore: only when the last step is SelectColumns, the column exists in the
/// upstream schema, and is missing from the projection. Returns the canonical column name.
pub fn probe_last_fields_restore(query: &QueryDef, upstream_columns: &[String], column: &str) -> Result<String, String> {
    let col = column.trim();
    if col.is_empty() {
        return Err("Column name is empty.".into());
    }
    let Some(TransformationStep::SelectColumns { columns }) = query.steps.last() else {
        return Err("Restore is only available when the last step is Fields (SelectColumns).".into());
    };
    let up: Vec<&str> = upstream_columns.iter().map(|c| c.trim()).filter(|c| !c.is_empty()).collect();
    if up.is_empty() {
        return Err("Schema before Fields is unknown — cannot restore safely.".into());
    }
    let hits: Vec<&&str> = up.iter().filter(|c| c.to_lowercase() == col.to_lowercase()).collect();
    match hits.len() {
        0 => return Err(format!("“{col}” is not in the schema immediately before Fields.")),
        1 => {}
        _ => return Err(format!("Column “{col}” is ambiguous in the upstream schema.")),
    }
    let canonical = (*hits[0]).to_owned();
    if columns.iter().any(|c| c.trim().to_lowercase() == canonical.to_lowercase()) {
        return Err(format!("“{canonical}” is already in the Fields projection."));
    }
    Ok(canonical)
}

/// Merge restore picks into one SelectColumns patch (append order preserved).
pub fn build_fields_patch(
    query: &QueryDef,
    upstream_columns: &[String],
    columns_to_include: &[String],
) -> Result<QueryFieldsPatch, String> {
    let Some(TransformationStep::SelectColumns { columns }) = query.steps.last() else {
        return Err("Query last step is not Fields — cannot build a Fields patch.".into());
    };
    let before = columns.clone();
    let mut next = before.clone();
    let mut seen: HashSet<String> = next.iter().map(|c| fold(c)).collect();
    for raw in columns_to_include {
        let probed = probe_last_fields_restore(query, upstream_columns, raw)?;
        if !seen.insert(fold(&probed)) {
            continue;
        }
        next.push(probed);
    }
    if next.len() == before.len() {
        return Err("No Fields changes to apply.".into());
    }
    Ok(QueryFieldsPatch { query_id: query.id.clone(), columns: next.clone(), before, after: next })
}

fn step_type(step: &TransformationStep) -> String {
    serde_json::to_value(step)
        .ok()
        .and_then(|v| v.get("type").and_then(|t| t.as_str().map(str::to_owned)))
        .unwrap_or_default()
}

/// Direct dependents of `query_id` (same step set as `graph_authoring::step_dependencies`).
/// Not Mapping consumers.
pub fn direct_query_consumers(ws: &Workspace, query_id: &str) -> Vec<QueryConsumer> {
    let want = query_id.trim();
    if want.is_empty() {
        return vec![];
    }
    ws.queries
        .iter()
        .filter(|q| q.id != want)
        .filter_map(|q| {
            let mut vias: Vec<String> = Vec::new();
            for step in &q.steps {
                if step_dependencies(step, ws, false).iter().any(|d| d == want) {
                    let t = step_type(step);
                    if !vias.contains(&t) {
                        vias.push(t);
                    }
                }
            }
            (!vias.is_empty()).then(|| QueryConsumer {
                query_id: q.id.clone(),
                query_name: q.name.clone(),
                via: vias.join("+"),
            })
        })
        .collect()
}

pub fn fingerprint_steps(steps: &[TransformationStep]) -> String {
    serde_json::to_string(steps).unwrap_or_default()
}

pub fn schema_digest(columns: &[String]) -> String {
    columns.iter().map(|c| c.trim()).filter(|c| !c.is_empty()).collect::<Vec<_>>().join("\0")
}

/// Schema evidence for one described query, bound to the live dependency basis.
pub fn make_schema_evidence(
    ws: &Workspace,
    query_id: &str,
    output_columns: Vec<String>,
    upstream_columns: Option<Vec<String>>,
) -> Result<SchemaEvidence, String> {
    let basis = basis_query_fingerprints(ws, query_id)?;
    let digest_cols: Vec<String> = output_columns
        .iter()
        .cloned()
        .chain(upstream_columns.iter().flatten().map(|c| format!("up:{c}")))
        .collect();
    Ok(SchemaEvidence {
        query_id: query_id.to_owned(),
        output_columns,
        upstream_columns,
        digest: schema_digest(&digest_cols),
        basis_query_defs: basis.defs.into_iter().collect(),
    })
}

/// Stable fingerprint of local query definitions (wizard workspace-drift detection).
pub fn workspace_query_defs_fingerprint(ws: &Workspace) -> String {
    let mut rows: Vec<(String, String)> = ws.queries.iter().map(|q| (q.id.clone(), fingerprint_steps(&q.steps))).collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    serde_json::to_string(&rows).unwrap_or_default()
}

fn validate_draft_selection(
    ws: &Workspace,
    draft: &MappingCreateDraft,
    source_output: &[String],
    target_output: &[String],
) -> Result<(), String> {
    if draft.name.trim().is_empty() {
        return Err("Name the mapping.".into());
    }
    if !is_local_query_id(&draft.source_query_id) {
        return Err("Source must be a local workspace query (not an external reference).".into());
    }
    if !is_local_query_id(&draft.target_query_id) {
        return Err("Target must be a local workspace query (not an external reference).".into());
    }
    if !ws.queries.iter().any(|q| q.id == draft.source_query_id) {
        return Err("Source query is missing.".into());
    }
    if !ws.queries.iter().any(|q| q.id == draft.target_query_id) {
        return Err("Target query is missing.".into());
    }
    let from_cols = unique_ordered(&draft.source_columns);
    if from_cols.is_empty() {
        return Err("Pick at least one source key column.".into());
    }
    let to_cols = draft_target_columns(draft);
    if to_cols.is_empty() {
        return Err("Pick a target value column.".into());
    }
    for c in &from_cols {
        if !source_output.iter().any(|x| fold(x) == c.to_lowercase()) {
            return Err(format!("Source column “{c}” is not available after planned Fields changes."));
        }
    }
    for c in &to_cols {
        if !target_output.iter().any(|x| fold(x) == c.to_lowercase()) {
            return Err(format!("Target column “{c}” is not available after planned Fields changes."));
        }
    }
    Ok(())
}

fn assert_evidence_basis_fresh(ws: &Workspace, ev: &SchemaEvidence) -> Result<(), String> {
    let live = basis_query_fingerprints(ws, &ev.query_id)?;
    let live_defs: BTreeMap<_, _> = live.defs.into_iter().collect();
    let ids: HashSet<&String> = live_defs.keys().chain(ev.basis_query_defs.keys()).collect();
    let mut ids: Vec<_> = ids.into_iter().collect();
    ids.sort();
    for id in ids {
        if live_defs.get(id) != ev.basis_query_defs.get(id) {
            let name = ws.queries.iter().find(|q| &q.id == id).map(|q| q.name.as_str()).unwrap_or(id.as_str());
            return Err(format!("Query “{name}” (schema basis) changed since describe — refresh and confirm again."));
        }
    }
    Ok(())
}

/// Build a review plan from draft + **observed** schema evidence. Does not mutate the project.
pub fn build_mapping_create_plan(
    project: &Project,
    draft: &MappingCreateDraft,
    schemas: &[SchemaEvidence],
) -> Result<MappingCreatePlan, String> {
    let ws = &project.workspace;
    let source_cols = unique_ordered(&draft.source_columns);
    let target_cols = draft_target_columns(draft);
    let (Some(src_ev), Some(tgt_ev)) = (
        schemas.iter().find(|s| s.query_id == draft.source_query_id),
        schemas.iter().find(|s| s.query_id == draft.target_query_id),
    ) else {
        return Err("Schema evidence incomplete — re-describe queries.".into());
    };
    for ev in schemas {
        assert_evidence_basis_fresh(ws, ev)?;
    }

    let restores = restores_for_pair(&draft.restore_columns_by_query, &draft.source_query_id, &draft.target_query_id);
    let mut patches = Vec::new();
    for (qid, cols) in &restores {
        let (Some(q), Some(ev)) = (ws.queries.iter().find(|x| &x.id == qid), schemas.iter().find(|s| &s.query_id == qid)) else {
            return Err(format!("Cannot restore Fields on missing query “{qid}”."));
        };
        let Some(upstream) = &ev.upstream_columns else {
            return Err(format!("Upstream schema for “{}” is unknown — restore blocked.", q.name));
        };
        patches.push(build_fields_patch(q, upstream, &unique_ordered(cols))?);
    }

    let planned_source = planned_output_columns(src_ev, &patches);
    let planned_target = planned_output_columns(tgt_ev, &patches);
    let normalized = MappingCreateDraft {
        source_columns: source_cols.clone(),
        target_column: target_cols.first().cloned().unwrap_or_default(),
        target_columns: Some(target_cols.clone()),
        ..draft.clone()
    };
    validate_draft_selection(ws, &normalized, &planned_source, &planned_target)?;

    let name = draft.name.trim();
    let map_id = new_id("map", name, ws.key_maps.iter().map(|m| m.id.as_str()));
    let authoring_context = KeyMapAuthoringContext {
        source_query_id: draft.source_query_id.clone(),
        source_columns: source_cols.clone(),
        target_query_id: draft.target_query_id.clone(),
        target_columns: target_cols.clone(),
    };
    let (from_columns, output_columns) = allocate_map_relation_columns(&source_cols, &target_cols)?;
    let mut map = KeyMapDef::new(map_id, name);
    map.storage = KeyMapStorage::Seed;
    map.from_columns = from_columns;
    map.output_columns = output_columns;
    map.authoring_context = Some(authoring_context.clone());

    let mut expected_query_defs: BTreeMap<String, String> = BTreeMap::new();
    for ev in schemas {
        expected_query_defs.extend(ev.basis_query_defs.clone());
    }
    for id in [&draft.source_query_id, &draft.target_query_id].into_iter().chain(patches.iter().map(|p| &p.query_id)) {
        let Some(q) = ws.queries.iter().find(|x| &x.id == id) else {
            return Err(format!("Query “{id}” disappeared."));
        };
        expected_query_defs.insert(id.clone(), fingerprint_steps(&q.steps));
    }

    let patched: Vec<&String> = {
        let mut seen = HashSet::new();
        patches.iter().map(|p| &p.query_id).filter(|id| seen.insert(*id)).collect()
    };
    let consumers: Vec<QueryConsumer> = patched.iter().flat_map(|id| direct_query_consumers(ws, id)).collect();
    let mut warnings = vec![
        "External databases, existing Joins, and Apply steps will not change.".to_owned(),
        "Changes apply to the in-app project; disk save is separate.".to_owned(),
        "Automatic undo after create is not provided in this slice.".to_owned(),
    ];
    if !consumers.is_empty() {
        let list: Vec<String> = consumers.iter().map(|c| format!("{} ({})", c.query_name, c.via)).collect();
        warnings.push(format!("Direct consumers of patched queries: {}. Output schema may widen.", list.join(", ")));
    } else if !patches.is_empty() {
        warnings.push("No direct workspace dependents found — this does not prove absence of external or unparsed consumers.".into());
    }

    Ok(MappingCreatePlan {
        project_id: project.id.clone(),
        map,
        authoring_context,
        expected_query_defs,
        schema_evidence: schemas.to_vec(),
        patches,
        consumers,
        warnings,
    })
}

/// Compare freshly described evidence to the plan (live schema gate). Does not mutate the plan.
pub fn assert_live_schema_matches_plan(plan: &MappingCreatePlan, live: &[SchemaEvidence]) -> Result<(), String> {
    for ev in &plan.schema_evidence {
        let Some(cur) = live.iter().find(|s| s.query_id == ev.query_id) else {
            return Err(format!("Schema for “{}” could not be re-confirmed — describe again.", ev.query_id));
        };
        if cur.digest != ev.digest {
            return Err(format!("Schema for “{}” changed since review — refresh and confirm again.", ev.query_id));
        }
        for (id, fp) in &ev.basis_query_defs {
            if cur.basis_query_defs.get(id) != Some(fp) {
                return Err(format!(
                    "Schema basis for “{}” drifted during re-describe — refresh and confirm again.",
                    ev.query_id
                ));
            }
        }
        // Definitions must still match what the live describe just bound.
        for (id, fp) in &cur.basis_query_defs {
            if plan.expected_query_defs.get(id) != Some(fp) {
                return Err("Query definitions changed during schema check — refresh and confirm again.".into());
            }
        }
    }
    Ok(())
}

/// Freshness + identity checks against the live project (before fold).
pub fn validate_mapping_create_plan(project: &Project, plan: &MappingCreatePlan) -> Result<(), String> {
    let ws = &project.workspace;
    if project.id != plan.project_id {
        return Err("Project changed — re-run review.".into());
    }
    if ws.key_maps.iter().any(|m| m.id == plan.map.id) {
        return Err(format!("Mapping id “{}” already exists.", plan.map.id));
    }
    for (qid, fp) in &plan.expected_query_defs {
        let Some(q) = ws.queries.iter().find(|x| &x.id == qid) else {
            return Err(format!("Query “{qid}” is missing — re-run review."));
        };
        if &fingerprint_steps(&q.steps) != fp {
            return Err(format!("Query “{}” changed since review — refresh and confirm again.", q.name));
        }
    }
    for ev in &plan.schema_evidence {
        assert_evidence_basis_fresh(ws, ev)?;
    }
    for patch in &plan.patches {
        let q = ws.queries.iter().find(|x| x.id == patch.query_id);
        let upstream = plan
            .schema_evidence
            .iter()
            .find(|s| s.query_id == patch.query_id)
            .and_then(|s| s.upstream_columns.as_ref());
        let (Some(q), Some(upstream)) = (q, upstream) else {
            return Err(format!("Cannot re-validate Fields patch for “{}”.", patch.query_id));
        };
        let added: Vec<String> = patch.after.iter().filter(|c| !patch.before.contains(c)).cloned().collect();
        let rebuilt = build_fields_patch(q, upstream, &added)?;
        if rebuilt.columns != patch.columns {
            return Err(format!("Fields patch for “{}” is no longer valid — re-run review.", q.name));
        }
    }
    let ctx = &plan.authoring_context;
    let (Some(src_ev), Some(tgt_ev)) = (
        plan.schema_evidence.iter().find(|s| s.query_id == ctx.source_query_id),
        plan.schema_evidence.iter().find(|s| s.query_id == ctx.target_query_id),
    ) else {
        return Err("Schema evidence incomplete on plan.".into());
    };
    let planned_source = planned_output_columns(src_ev, &plan.patches);
    let planned_target = planned_output_columns(tgt_ev, &plan.patches);
    for col in &ctx.source_columns {
        if !planned_source.iter().any(|c| c.to_lowercase() == col.to_lowercase()) {
            return Err(format!("Source key “{col}” is not available after planned Fields changes."));
        }
    }
    for col in &ctx.target_columns {
        if !planned_target.iter().any(|c| c.to_lowercase() == col.to_lowercase()) {
            return Err(format!("Target column “{col}” is not available after planned Fields changes."));
        }
    }
    Ok(())
}

fn apply_patch_to_query(q: &QueryDef, patch: &QueryFieldsPatch) -> Result<QueryDef, String> {
    let Some(TransformationStep::SelectColumns { columns }) = q.steps.last() else {
        return Err(format!("“{}” no longer ends with Fields.", q.name));
    };
    if columns != &patch.before {
        return Err(format!("Fields projection on “{}” changed since review.", q.name));
    }
    let mut steps = q.steps[..q.steps.len() - 1].to_vec();
    steps.push(TransformationStep::SelectColumns { columns: patch.columns.clone() });
    Ok(QueryDef { steps, ..q.clone() })
}

/// Pure fold: apply patches + upsert the Mapping, or leave the project untouched.
pub fn apply_mapping_create_onto_project(
    project: &Project,
    op_id: &str,
    plan: &MappingCreatePlan,
) -> (Project, MappingCreateApplyResult) {
    let op_id = op_id.to_owned();
    if let Err(reason) = validate_mapping_create_plan(project, plan) {
        return (project.clone(), MappingCreateApplyResult::Stale { op_id, reason });
    }
    let mut queries = project.workspace.queries.clone();
    for patch in &plan.patches {
        let Some(idx) = queries.iter().position(|q| q.id == patch.query_id) else {
            return (project.clone(), MappingCreateApplyResult::Stale {
                op_id,
                reason: format!("Query “{}” missing during commit.", patch.query_id),
            });
        };
        match apply_patch_to_query(&queries[idx], patch) {
            Ok(q) => queries[idx] = q,
            Err(reason) => return (project.clone(), MappingCreateApplyResult::Stale { op_id, reason }),
        }
    }
    let with_queries = Project { workspace: Workspace { queries, ..project.workspace.clone() }, ..project.clone() };
    let next = upsert_key_map_into_project(&with_queries, &plan.map);
    let message = if plan.patches.is_empty() {
        format!("Created “{}”", plan.map.name)
    } else {
        format!("Created “{}” and updated Fields", plan.map.name)
    };
    (next, MappingCreateApplyResult::Applied { op_id, map_id: plan.map.id.clone(), map: plan.map.clone(), message })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(v: serde_json::Value) -> Vec<TransformationStep> {
        serde_json::from_value(v).unwrap()
    }

    fn project() -> Project {
        let csv = |p: &str| serde_json::json!({ "type": "LoadCsv", "payload": { "path": p } });
        serde_json::from_value(serde_json::json!({
            "format_version": 6, "id": "p", "name": "P", "project_uid": "u",
            "workspace": { "focus_query_id": "src", "key_maps": [], "queries": [
                { "id": "src", "name": "Source", "steps": steps(serde_json::json!([
                    csv("/s.csv"), { "type": "SelectColumns", "payload": { "columns": ["sku"] } } ])) },
                { "id": "tgt", "name": "Target", "steps": steps(serde_json::json!([ csv("/t.csv") ])) },
                { "id": "dep", "name": "Dep", "steps": [
                    { "type": "FromQuery", "payload": { "query_id": "src" } } ] },
            ] },
        }))
        .unwrap()
    }

    fn evidence(p: &Project, id: &str, out: &[&str], up: Option<&[&str]>) -> SchemaEvidence {
        make_schema_evidence(
            &p.workspace,
            id,
            out.iter().map(|s| s.to_string()).collect(),
            up.map(|u| u.iter().map(|s| s.to_string()).collect()),
        )
        .unwrap()
    }

    fn draft(restore: &[&str]) -> MappingCreateDraft {
        MappingCreateDraft {
            name: "SKU map".into(),
            source_query_id: "src".into(),
            source_columns: vec!["sku".into()],
            target_query_id: "tgt".into(),
            target_column: "item".into(),
            target_columns: None,
            restore_columns_by_query: if restore.is_empty() {
                BTreeMap::new()
            } else {
                BTreeMap::from([("src".to_owned(), restore.iter().map(|s| s.to_string()).collect())])
            },
        }
    }

    fn evidences(p: &Project) -> Vec<SchemaEvidence> {
        vec![evidence(p, "src", &["sku"], Some(&["sku", "name"])), evidence(p, "tgt", &["item"], None)]
    }

    #[test]
    fn plan_is_pure_and_commit_creates_map_once() {
        let p = project();
        let plan = build_mapping_create_plan(&p, &draft(&[]), &evidences(&p)).unwrap();
        assert_eq!(plan.map.id, "map_sku_map");
        assert_eq!(plan.map.from_columns, vec!["sku"]);
        assert_eq!(plan.map.output_columns, vec!["item"]);
        assert!(plan.patches.is_empty());
        let (next, r) = apply_mapping_create_onto_project(&p, "op1", &plan);
        assert!(matches!(r, MappingCreateApplyResult::Applied { .. }), "{r:?}");
        assert_eq!(next.workspace.key_maps.len(), 1);
        // Duplicate commit of the same plan is refused as stale (id exists) — no second Mapping.
        let (again, r2) = apply_mapping_create_onto_project(&next, "op2", &plan);
        assert!(matches!(r2, MappingCreateApplyResult::Stale { .. }));
        assert_eq!(again, next);
    }

    #[test]
    fn restore_patches_fields_and_reports_consumers() {
        let p = project();
        let plan = build_mapping_create_plan(&p, &draft(&["name"]), &evidences(&p)).unwrap();
        assert_eq!(plan.patches[0].after, vec!["sku", "name"]);
        assert_eq!(plan.consumers.len(), 1);
        assert!(plan.warnings.iter().any(|w| w.contains("Dep (FromQuery)")));
        let (next, r) = apply_mapping_create_onto_project(&p, "op", &plan);
        assert!(matches!(r, MappingCreateApplyResult::Applied { .. }));
        let Some(TransformationStep::SelectColumns { columns }) = next.workspace.queries[0].steps.last() else { panic!() };
        assert_eq!(columns, &vec!["sku".to_string(), "name".to_string()]);
    }

    #[test]
    fn restore_legality_and_selection_are_refused() {
        let p = project();
        let ev = evidences(&p);
        for bad in [&["nope"][..], &["sku"][..]] {
            assert!(build_mapping_create_plan(&p, &draft(bad), &ev).is_err(), "{bad:?}");
        }
        let mut no_name = draft(&[]);
        no_name.name = "  ".into();
        assert_eq!(build_mapping_create_plan(&p, &no_name, &ev).unwrap_err(), "Name the mapping.");
        let mut xref = draft(&[]);
        xref.source_query_id = "xref:r:query:q".into();
        assert!(build_mapping_create_plan(&p, &xref, &ev).is_err());
        let mut absent = draft(&[]);
        absent.source_columns = vec!["missing".into()];
        assert!(build_mapping_create_plan(&p, &absent, &ev).unwrap_err().contains("not available"));
        assert!(build_mapping_create_plan(&p, &draft(&[]), &ev[..1]).unwrap_err().contains("incomplete"));
    }

    #[test]
    fn stale_query_definition_blocks_commit() {
        let p = project();
        let plan = build_mapping_create_plan(&p, &draft(&[]), &evidences(&p)).unwrap();
        let mut moved = p.clone();
        moved.workspace.queries[1].steps.push(TransformationStep::Limit { n: 5 });
        let (out, r) = apply_mapping_create_onto_project(&moved, "op", &plan);
        assert!(matches!(r, MappingCreateApplyResult::Stale { .. }));
        assert_eq!(out, moved);
        let mut other = p.clone();
        other.id = "other".into();
        assert!(validate_mapping_create_plan(&other, &plan).unwrap_err().contains("Project changed"));
    }

    #[test]
    fn live_schema_gate_refuses_drift() {
        let p = project();
        let plan = build_mapping_create_plan(&p, &draft(&[]), &evidences(&p)).unwrap();
        assert!(assert_live_schema_matches_plan(&plan, &evidences(&p)).is_ok());
        let mut live = evidences(&p);
        live[1] = evidence(&p, "tgt", &["item", "extra"], None);
        assert!(assert_live_schema_matches_plan(&plan, &live).unwrap_err().contains("changed since review"));
        assert!(assert_live_schema_matches_plan(&plan, &live[..1]).unwrap_err().contains("could not be re-confirmed"));
    }

    #[test]
    fn relation_columns_are_unique_and_ids_do_not_collide() {
        let (from, out) = allocate_map_relation_columns(
            &["Key".into(), "key".into(), "region".into()],
            &["key".into(), "region".into()],
        )
        .unwrap();
        assert_eq!(from, vec!["Key", "region"]);
        assert_eq!(out, vec!["key_2", "region_2"]);
        assert!(allocate_map_relation_columns(&[], &[]).is_err());
        let mut p = project();
        p.workspace.key_maps.push(KeyMapDef::new("map_sku_map", "x"));
        let plan = build_mapping_create_plan(&p, &draft(&[]), &evidences(&p)).unwrap();
        assert_eq!(plan.map.id, "map_sku_map_2");
    }
}
