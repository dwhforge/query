//! MappingCheck / CheckRun IR — ADR-0027 / ADR-0029 (Rust SoT for wire + persistence).

use crate::graph_authoring::{step_upstream_ids, target_key};
use crate::mapping_apply::{join_map_bindings, revision_hash};
use crate::model::{KeyMapEntry, KeyMapStorage, QueryDef, TransformationStep, Workspace};
use crate::model::KeyMapDef;
use crate::project::Project;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use ts_rs::TS;

/// How a CheckRun may be compared to a prior run (ADR-0027).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(tag = "kind")]
pub enum CheckComparability {
    Full,
    Limited { reason: String },
}

/// Attribution of delta between two CheckRuns (ADR-0027).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum CheckDeltaAttribution {
    MappingChanged,
    InputsChanged,
    BothChanged,
    DefinitionChanged,
    Unchanged,
    Limited,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
pub struct MappingAllowDecision {
    pub id: String,
    pub group_key: String,
    pub explanation: String,
    pub created_at: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(tag = "kind")]
pub enum MappingCheckProjection {
    LabV1,
    /// Join-anchored attrs overview ([ADR-0035](../../../docs/adr/0035-mapping-check-attrs-ux.md)).
    /// Prefer `left_attrs` / `right_attrs` / `sample_columns`; singular fields soft-migrate on load.
    Attrs {
        host_query_id: String,
        /// First left-axis column (legacy wire + convenience).
        #[serde(default)]
        left_attr: String,
        /// First right-axis column (legacy wire + convenience).
        #[serde(default)]
        right_attr: String,
        /// First sample column (legacy wire + convenience).
        #[serde(default)]
        sample_column: String,
        /// Full row-axis columns (From/ON tuple when composite; includes date parts).
        #[serde(default)]
        #[serde(skip_serializing_if = "Vec::is_empty")]
        #[ts(as = "Option<Vec<String>>", optional)]
        left_attrs: Vec<String>,
        /// Full column-axis columns (usually one right-side label).
        #[serde(default)]
        #[serde(skip_serializing_if = "Vec::is_empty")]
        #[ts(as = "Option<Vec<String>>", optional)]
        right_attrs: Vec<String>,
        /// Inspect grain columns (typically aligns with left_attrs or Join left_on).
        #[serde(default)]
        #[serde(skip_serializing_if = "Vec::is_empty")]
        #[ts(as = "Option<Vec<String>>", optional)]
        sample_columns: Vec<String>,
    },
}

impl MappingCheckProjection {
    /// Normalize singular ↔ array fields after deserialize (ADR-0035).
    pub fn normalize_attrs(self) -> Self {
        match self {
            MappingCheckProjection::LabV1 => MappingCheckProjection::LabV1,
            MappingCheckProjection::Attrs {
                host_query_id,
                left_attr,
                right_attr,
                sample_column,
                left_attrs,
                right_attrs,
                sample_columns,
            } => {
                let left_attrs = if !left_attrs.is_empty() {
                    left_attrs
                } else if !left_attr.is_empty() {
                    vec![left_attr.clone()]
                } else {
                    vec![]
                };
                let right_attrs = if !right_attrs.is_empty() {
                    right_attrs
                } else if !right_attr.is_empty() {
                    vec![right_attr.clone()]
                } else {
                    vec![]
                };
                let sample_columns = if !sample_columns.is_empty() {
                    sample_columns
                } else if !sample_column.is_empty() {
                    vec![sample_column.clone()]
                } else {
                    left_attrs.clone()
                };
                MappingCheckProjection::Attrs {
                    host_query_id,
                    left_attr: left_attrs.first().cloned().unwrap_or_default(),
                    right_attr: right_attrs.first().cloned().unwrap_or_default(),
                    sample_column: sample_columns.first().cloned().unwrap_or_default(),
                    left_attrs,
                    right_attrs,
                    sample_columns,
                }
            }
        }
    }
}

/// Durable mapping quality check definition (ADR-0027).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
pub struct MappingCheck {
    pub id: String,
    pub name: String,
    pub map_id: String,
    #[serde(default)]
    pub input_refs: Vec<String>,
    #[serde(default)]
    pub group_attributes: Vec<String>,
    #[serde(default)]
    pub cohort_predicate: String,
    pub projection: MappingCheckProjection,
    #[serde(default)]
    pub allow_decisions: Vec<MappingAllowDecision>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
pub struct CheckInputRevision {
    pub ref_id: String,
    pub revision: Option<String>,
    #[serde(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub unknown_reason: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
pub struct CheckAggregateCell {
    pub row: String,
    pub column: String,
    pub signal: String,
    #[ts(type = "number")]
    pub positions: i64,
    pub revenue: f64,
    #[serde(default)]
    pub samples: Vec<String>,
}

/// Result of one execution of a MappingCheck (ADR-0027).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
pub struct CheckRun {
    pub id: String,
    pub check_id: String,
    pub ran_at: String,
    pub map_revision: String,
    #[serde(default)]
    pub input_revisions: Vec<CheckInputRevision>,
    pub check_definition_revision: String,
    #[ts(type = "number")]
    pub total_positions: i64,
    #[serde(default)]
    pub cells: Vec<CheckAggregateCell>,
    pub comparability: CheckComparability,
    /// True when `cells` are a budgeted top-N, not the full aggregate matrix.
    #[serde(default)]
    pub cells_incomplete: bool,
    #[serde(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub group_count: Option<i64>,
    #[serde(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub covered_positions: Option<i64>,
    /// Full-aggregate unmapped positions (not inferred from a truncated cell list).
    #[serde(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub unmapped_positions: Option<i64>,
}


// ---------------------------------------------------------------------------
// Authority gates (ADR-0056 Phase D) — revisions, comparability, remap legality,
// binding integrity, CheckRun recording. Pure; no I/O. The Application layer only
// sequences these calls and supplies the clock / ids (`now`, `run_id`).
//
// Revision tokens are Rust-minted and compared only Rust-to-Rust. The `v3:` prefix marks
// the canonical encoding; older (`v2:`, TS-minted) runs report `Limited` comparability.
// ---------------------------------------------------------------------------

/// Retention of CheckRuns kept on the project.
pub const MAX_CHECK_RUNS: usize = 20;

/// Preview payload held until confirm (not persisted on Project).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
pub struct FrozenRemapChange {
    pub from: String,
    pub to: String,
}

/// Frozen remap preview: the literal changes plus the Rust revisions they were computed against.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
pub struct FrozenRemapPreview {
    pub check_id: String,
    pub map_id: String,
    pub expected_map_revision: String,
    /// Snapshotted at preview — confirm refuses if inputs moved (ADR-0027).
    #[serde(default)]
    pub expected_input_revisions: Vec<CheckInputRevision>,
    #[serde(default)]
    pub changes: Vec<FrozenRemapChange>,
    pub previewed_at: String,
}

fn snapshot_key(entry: &KeyMapEntry) -> String {
    serde_json::json!({ "from_parts": entry.from_parts, "output_values": entry.output_values, "attrs": entry.attrs }).to_string()
}

fn map_schema(map: &KeyMapDef) -> serde_json::Value {
    serde_json::json!({
        "from_columns": map.from_columns_eff(), "output_columns": map.output_columns_eff(),
        "editable_columns": map.editable_columns,
        "time_mode": serde_json::to_value(&map.time_mode).unwrap_or_default(),
        "valid_from_column": map.valid_from_column, "valid_to_column": map.valid_to_column,
        "storage": map.storage,
    })
}

/// Semantic map fingerprint — links, attrs, SCD bounds, schema, storage, Apply bindings
/// (ADR-0027/0028/0036/0037).
pub fn key_map_revision(map: Option<&KeyMapDef>, ws: Option<&Workspace>) -> String {
    let Some(map) = map else { return "missing_map".to_owned() };
    // Apply output_bindings change remap semantics without map rows.
    let mut consumers: Vec<(String, serde_json::Value)> = ws
        .into_iter()
        .flat_map(|w| w.queries.iter())
        .flat_map(|q| {
            q.steps.iter().filter_map(move |step| match step {
                TransformationStep::ApplyKeyMap { map_id, output_bindings, .. }
                    if target_key(map_id) == map.id && !output_bindings.is_empty() =>
                {
                    Some((q.id.clone(), serde_json::to_value(output_bindings).unwrap_or_default()))
                }
                _ => None,
            })
        })
        .collect();
    consumers.sort_by(|a, b| a.0.cmp(&b.0));
    let consumers: Vec<_> = consumers.into_iter().map(|(q, b)| serde_json::json!({ "q": q, "output_bindings": b })).collect();
    let schema = map_schema(map);
    if let KeyMapStorage::Query { query_id } = &map.storage {
        // ADR-0036: query-backed SoT is the query definition, not entries.
        let qid = query_id.trim();
        let q = ws.and_then(|w| w.queries.iter().find(|x| x.id == qid));
        let q_finger = match q {
            Some(q) => serde_json::json!({ "id": q.id, "steps": q.steps, "execution": q.execution }),
            None => serde_json::json!(format!("missing:{qid}")),
        };
        let payload = serde_json::json!([q_finger, schema, consumers]);
        return format!("v3:map:{}:query:h={}", map.id, revision_hash(&payload.to_string()));
    }
    let mut rows: Vec<String> = map.entries.iter().map(snapshot_key).collect();
    rows.sort();
    let payload = serde_json::json!([rows, schema, consumers]);
    format!("v3:map:{}:n={}:h={}", map.id, rows.len(), revision_hash(&payload.to_string()))
}

/// Binding identity of a Mapping (warehouse / seed / ref / query relation). Late Save-ack and
/// Confirm gates compare it to refuse a rebound Mapping.
pub fn key_map_binding_fingerprint(map: &KeyMapDef) -> String {
    match &map.storage {
        KeyMapStorage::Seed => "seed".to_owned(),
        KeyMapStorage::Ref { model } => serde_json::json!(["ref", model]).to_string(),
        KeyMapStorage::Query { query_id } => serde_json::json!(["query", query_id]).to_string(),
        KeyMapStorage::Source { source, table, connection_id, db_schema } => serde_json::json!([
            "source",
            connection_id.clone().unwrap_or_default(),
            source,
            table,
            db_schema.clone().unwrap_or_default()
        ])
        .to_string(),
    }
}

pub fn check_definition_revision(check: &MappingCheck) -> String {
    let payload = serde_json::json!({
        "map_id": check.map_id, "input_refs": check.input_refs, "group_attributes": check.group_attributes,
        "projection": check.projection, "cohort_predicate": check.cohort_predicate,
    });
    format!("def:{}", revision_hash(&payload.to_string()))
}

/// Removes `{{query:id}}` placeholders; anything left that still contains `{{` is unresolved.
fn has_unsupported_placeholders(sql: &str) -> bool {
    let mut rest = sql;
    let mut kept = String::new();
    while let Some(i) = rest.find("{{query:") {
        kept.push_str(&rest[..i]);
        let after = &rest[i + "{{query:".len()..];
        match after.find('}') {
            Some(j) if j > 0 && after[j..].starts_with("}}") => rest = &after[j + 2..],
            _ => {
                kept.push_str("{{query:");
                rest = after;
            }
        }
    }
    kept.push_str(rest);
    kept.contains("{{")
}

struct InputRevisionReader<'a> {
    queries: HashMap<&'a str, &'a QueryDef>,
    ws: &'a Workspace,
    memo: HashMap<String, CheckInputRevision>,
    active: HashSet<String>,
}

impl<'a> InputRevisionReader<'a> {
    fn new(ws: &'a Workspace) -> Self {
        Self { queries: ws.queries.iter().map(|q| (q.id.as_str(), q)).collect(), ws, memo: HashMap::new(), active: HashSet::new() }
    }

    fn limited(id: &str, reason: impl Into<String>) -> CheckInputRevision {
        CheckInputRevision { ref_id: id.to_owned(), revision: None, unknown_reason: Some(reason.into()) }
    }

    /// Honest input versioning (ADR-0027): path-only file loads and live Postgres cannot prove
    /// content identity → limited. Known upstream revisions are folded into the digest.
    fn read(&mut self, id: &str) -> CheckInputRevision {
        if let Some(hit) = self.memo.get(id) {
            return hit.clone();
        }
        if self.active.contains(id) {
            return Self::limited(id, format!("query dependency cycle: {id}"));
        }
        let Some(q) = self.queries.get(id).copied() else { return Self::limited(id, "query missing") };
        self.active.insert(id.to_owned());
        let result = self.compute(q);
        self.active.remove(id);
        self.memo.insert(id.to_owned(), result.clone());
        result
    }

    fn compute(&mut self, q: &QueryDef) -> CheckInputRevision {
        for step in &q.steps {
            let reason = match step {
                TransformationStep::LoadCsv { .. } => Some("LoadCsv content version not tracked (path-only)"),
                TransformationStep::LoadParquet { .. } => Some("LoadParquet content version not tracked (path-only)"),
                TransformationStep::LoadPostgres { .. } => Some("postgres relation version not tracked"),
                TransformationStep::LoadDuckdb { .. } => Some("duckdb file content version not tracked"),
                TransformationStep::ApplyKeyMap { .. } => Some("applied Mapping content version not tracked"),
                TransformationStep::SqlModel { raw_sql } if has_unsupported_placeholders(raw_sql) => {
                    Some("SqlModel has unsupported placeholders")
                }
                TransformationStep::CustomSql { raw_sql } if has_unsupported_placeholders(raw_sql) => {
                    Some("CustomSql has unsupported placeholders")
                }
                _ => None,
            };
            if let Some(reason) = reason {
                return Self::limited(&q.id, reason);
            }
        }
        let mut seen = HashSet::new();
        let deps: Vec<String> =
            step_upstream_ids(q, self.ws, false).into_iter().filter(|id| !id.is_empty() && seen.insert(id.clone())).collect();
        let mut dep_revs: Vec<String> = Vec::new();
        for id in &deps {
            let dep = self.read(id);
            let Some(rev) = dep.revision else {
                let reason = dep.unknown_reason.unwrap_or_else(|| format!("dependency {id} has no reliable version"));
                return Self::limited(&q.id, reason);
            };
            dep_revs.push(serde_json::json!([id, rev]).to_string());
        }
        dep_revs.sort();
        let revision = format!(
            "v3:steps:{}|deps:{}",
            revision_hash(&serde_json::to_string(&q.steps).unwrap_or_default()),
            revision_hash(&serde_json::to_string(&dep_revs).unwrap_or_default())
        );
        CheckInputRevision { ref_id: q.id.clone(), revision: Some(revision), unknown_reason: None }
    }
}

pub fn input_revision_for_query(ws: &Workspace, query_id: &str) -> CheckInputRevision {
    InputRevisionReader::new(ws).read(query_id)
}

pub fn collect_input_revisions(ws: &Workspace, check: &MappingCheck) -> Vec<CheckInputRevision> {
    let mut reader = InputRevisionReader::new(ws);
    check.input_refs.iter().map(|id| reader.read(id)).collect()
}

pub fn run_comparability(inputs: &[CheckInputRevision]) -> CheckComparability {
    match inputs.iter().find(|r| r.revision.is_none()) {
        Some(unknown) => CheckComparability::Limited {
            reason: unknown.unknown_reason.clone().unwrap_or_else(|| format!("input {} has no reliable version", unknown.ref_id)),
        },
        None => CheckComparability::Full,
    }
}

pub fn attribute_delta(prev: &CheckRun, next: &CheckRun) -> CheckDeltaAttribution {
    if matches!(prev.comparability, CheckComparability::Limited { .. })
        || matches!(next.comparability, CheckComparability::Limited { .. })
    {
        return CheckDeltaAttribution::Limited;
    }
    if prev.check_definition_revision != next.check_definition_revision {
        return CheckDeltaAttribution::DefinitionChanged;
    }
    // Revision encoding changed with canonical identity. Runs minted by another encoding
    // cannot establish change attribution merely by differing tokens.
    if prev.map_revision.starts_with("v3:") != next.map_revision.starts_with("v3:") {
        return CheckDeltaAttribution::Limited;
    }
    let map_changed = prev.map_revision != next.map_revision;
    let inputs_changed = prev.input_revisions != next.input_revisions;
    match (map_changed, inputs_changed) {
        (true, true) => CheckDeltaAttribution::BothChanged,
        (true, false) => CheckDeltaAttribution::MappingChanged,
        (false, true) => CheckDeltaAttribution::InputsChanged,
        (false, false) => CheckDeltaAttribution::Unchanged,
    }
}

/// Legality of confirming a frozen remap against the live document.
pub fn assert_remap_confirmable(
    freeze: &FrozenRemapPreview,
    map: Option<&KeyMapDef>,
    ws: Option<&Workspace>,
    check: Option<&MappingCheck>,
) -> Result<(), String> {
    let Some(map) = map.filter(|m| m.id == freeze.map_id) else {
        return Err("Mapping missing or mismatched — refresh the remap preview.".into());
    };
    if key_map_revision(Some(map), ws) != freeze.expected_map_revision {
        return Err("Mapping changed since preview — run a new preview before confirming.".into());
    }
    if let (Some(ws), Some(check)) = (ws, check) {
        if !freeze.expected_input_revisions.is_empty() {
            let now = collect_input_revisions(ws, check);
            // When versions were known at preview, refuse if they moved. Path-only/unknown
            // inputs stay mapping-gated only (comparability is already limited on the CheckRun).
            let had_known = freeze.expected_input_revisions.iter().any(|r| r.revision.is_some());
            if had_known && now != freeze.expected_input_revisions {
                return Err("Inputs changed since preview — run a new preview before confirming.".into());
            }
        }
    }
    if freeze.changes.is_empty() {
        return Err("No From→To changes in the frozen preview.".into());
    }
    Ok(())
}

/// v1 batch remap: static arity-1 single-output only (ADR-0027 review — composite/SCD refused).
/// `prior_entries`: rows known before Confirm (seed: `map.entries`; source: warehouse read).
pub fn apply_frozen_remap_to_map(
    map: &KeyMapDef,
    freeze: &FrozenRemapPreview,
    ws: Option<&Workspace>,
    check: Option<&MappingCheck>,
    prior_entries: Option<&[KeyMapEntry]>,
) -> Result<KeyMapDef, String> {
    assert_remap_confirmable(freeze, Some(map), ws, check)?;
    if map.from_columns_eff().len() != 1 || map.output_columns_eff().len() != 1 || map.is_range_scd() {
        return Err("Frozen batch remap v1 supports only static arity-1 single-output maps (not composite / range SCD).".into());
    }
    let is_source = matches!(map.storage, KeyMapStorage::Source { .. });
    if is_source && prior_entries.is_none() {
        return Err("Source Mapping Confirm requires warehouse baselines for the remapped From keys.".into());
    }
    let base: &[KeyMapEntry] = if is_source { prior_entries.unwrap_or(&[]) } else { &map.entries };
    // Last change per From wins (a repeated From is one logical edit).
    let mut by_from: BTreeMap<String, String> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for c in &freeze.changes {
        let from = c.from.trim().to_owned();
        if by_from.insert(from.clone(), c.to.clone()).is_none() {
            order.push(from);
        }
    }
    let mut entries: Vec<KeyMapEntry> = Vec::with_capacity(base.len());
    for e in base {
        let from = e.from_parts.first().map(|p| p.trim().to_owned()).unwrap_or_default();
        match by_from.remove(&from) {
            Some(to) => entries.push(KeyMapEntry { output_values: vec![to], ..e.clone() }),
            None => entries.push(e.clone()),
        }
    }
    for from in order {
        if let Some(to) = by_from.remove(&from) {
            entries.push(KeyMapEntry { from_parts: vec![from], output_values: vec![to], attrs: BTreeMap::new() });
        }
    }
    Ok(KeyMapDef { entries, ..map.clone() })
}

/// Allow-difference decision for one group (explanation is mandatory).
pub fn upsert_allow_decision(check: &MappingCheck, group_key: &str, explanation: &str, now: &str) -> Result<MappingCheck, String> {
    let trimmed = explanation.trim();
    if trimmed.is_empty() {
        return Err("Allow-difference requires an explanation.".into());
    }
    let mut next = check.clone();
    next.allow_decisions.retain(|d| d.group_key != group_key);
    next.allow_decisions.push(MappingAllowDecision {
        id: format!("allow_{}", revision_hash(&format!("{group_key}{trimmed}"))),
        group_key: group_key.to_owned(),
        explanation: trimmed.to_owned(),
        created_at: now.to_owned(),
    });
    Ok(next)
}

/// Clock- and id-free input to [`build_check_run`] (Application supplies `run_id` / `now`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct CheckRunDraft {
    pub run_id: String,
    pub now: String,
    pub cells: Vec<CheckAggregateCell>,
    #[ts(type = "number")]
    pub total_positions: i64,
    #[serde(default)]
    pub cells_incomplete: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub group_count: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub covered_positions: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub unmapped_positions: Option<i64>,
}

pub fn build_check_run(check: &MappingCheck, ws: &Workspace, map: Option<&KeyMapDef>, draft: &CheckRunDraft) -> CheckRun {
    let input_revisions = collect_input_revisions(ws, check);
    let mut comparability = run_comparability(&input_revisions);
    if draft.cells_incomplete && comparability == CheckComparability::Full {
        let total = draft.group_count.map_or_else(|| "?".to_owned(), |g| g.to_string());
        comparability = CheckComparability::Limited {
            reason: format!("overview cells are top-{} of {total} groups — not a full matrix", draft.cells.len()),
        };
    }
    CheckRun {
        id: draft.run_id.clone(),
        check_id: check.id.clone(),
        ran_at: draft.now.clone(),
        map_revision: key_map_revision(map, Some(ws)),
        input_revisions,
        check_definition_revision: check_definition_revision(check),
        total_positions: draft.total_positions,
        cells: draft.cells.clone(),
        comparability,
        cells_incomplete: draft.cells_incomplete,
        group_count: draft.group_count,
        covered_positions: draft.covered_positions,
        unmapped_positions: draft.unmapped_positions,
    }
}

/// Outcome of recording a CheckRun on a project.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecordedCheckRun {
    pub run: CheckRun,
    /// Previous run of the same check (presentation reads its cells), if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub previous: Option<CheckRun>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub attribution: Option<CheckDeltaAttribution>,
    pub mapping_checks: Vec<MappingCheck>,
    pub mapping_check_runs: Vec<CheckRun>,
}

/// Build the run, attribute it against the previous run, and return the retained lists
/// (the check is appended when missing; at most [`MAX_CHECK_RUNS`] runs are kept).
pub fn record_check_run(project: &Project, check: &MappingCheck, draft: &CheckRunDraft) -> RecordedCheckRun {
    let ws = &project.workspace;
    let map = ws.key_maps.iter().find(|m| m.id == check.map_id);
    let run = build_check_run(check, ws, map, draft);
    let previous = project.mapping_check_runs.iter().rfind(|r| r.check_id == check.id).cloned();
    let attribution = previous.as_ref().map(|prev| attribute_delta(prev, &run));
    let mut mapping_checks = project.mapping_checks.clone();
    if !mapping_checks.iter().any(|c| c.id == check.id) {
        mapping_checks.push(check.clone());
    }
    let mut runs = project.mapping_check_runs.clone();
    runs.push(run.clone());
    let skip = runs.len().saturating_sub(MAX_CHECK_RUNS);
    RecordedCheckRun { run, previous, attribution, mapping_checks, mapping_check_runs: runs.split_off(skip) }
}

/// Explicit map ↔ Join-host ↔ attribute triple (ADR-0027 binding integrity). No first-of-list heuristics.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct NewCheckInput {
    pub map_id: String,
    pub host_query_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub join_step_index: Option<usize>,
    #[serde(default)]
    pub left_attrs: Vec<String>,
    #[serde(default)]
    pub right_attrs: Vec<String>,
    #[serde(default)]
    pub sample_columns: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(tag = "kind", rename_all = "camelCase")]
pub enum NewCheckResult {
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Created { check: MappingCheck, note: String },
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Refused { message: String },
}

pub fn new_check_id(existing: &[&str]) -> String {
    let base = "check_mapping";
    if !existing.contains(&base) {
        return base.to_owned();
    }
    (2..).map(|n| format!("{base}_{n}")).find(|id| !existing.contains(&id.as_str())).unwrap_or_default()
}

fn trimmed_nonempty(values: &[String]) -> Vec<String> {
    values.iter().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect()
}

pub fn create_mapping_check(project: &Project, input: &NewCheckInput) -> NewCheckResult {
    let refuse = |message: String| NewCheckResult::Refused { message };
    let ws = &project.workspace;
    let Some(map) = ws.key_maps.iter().find(|m| m.id == input.map_id) else {
        return refuse(format!("Mapping “{}” not found — pick a map that exists in the project.", input.map_id));
    };
    let left = trimmed_nonempty(&input.left_attrs);
    let right = trimmed_nonempty(&input.right_attrs);
    if left.is_empty() || right.is_empty() {
        return refuse("Choose left and right check attributes (side labels or From/ON tuple).".into());
    }
    let on_host: Vec<_> = join_map_bindings(ws)
        .into_iter()
        .filter(|b| b.map_id == map.id && b.host_query_id == input.host_query_id)
        .collect();
    if on_host.is_empty() {
        return refuse(format!(
            "Query “{}” has no Apply Mapping for map “{}”. Pick a Join host that uses this map.",
            input.host_query_id, map.name
        ));
    }
    let hit = match input.join_step_index {
        Some(idx) => match on_host.iter().find(|b| b.join_step_index == idx) {
            Some(exact) => exact,
            None => {
                return refuse(format!(
                    "Join step {idx} on “{}” is not wired to map “{}”.",
                    input.host_query_id, map.name
                ))
            }
        },
        None if on_host.len() > 1 => {
            return refuse(format!(
                "Query “{}” has {} Joins wired to “{}” — pick joinStepIndex explicitly.",
                input.host_query_id,
                on_host.len(),
                map.name
            ))
        }
        None => &on_host[0],
    };
    let sample = trimmed_nonempty(&input.sample_columns);
    let sample = if sample.is_empty() { left.clone() } else { sample };
    let projection = MappingCheckProjection::Attrs {
        host_query_id: hit.host_query_id.clone(),
        left_attr: left[0].clone(),
        right_attr: right[0].clone(),
        sample_column: sample[0].clone(),
        left_attrs: left.clone(),
        right_attrs: right.clone(),
        sample_columns: sample,
    }
    .normalize_attrs();
    let existing: Vec<&str> = project.mapping_checks.iter().map(|c| c.id.as_str()).collect();
    let check = MappingCheck {
        id: new_check_id(&existing),
        name: format!("Check · {}", map.name),
        map_id: map.id.clone(),
        input_refs: vec![hit.host_query_id.clone()],
        group_attributes: left.iter().chain(right.iter()).cloned().collect(),
        cohort_predicate: String::new(),
        projection,
        allow_decisions: vec![],
    };
    let host_name = ws.queries.iter().find(|q| q.id == hit.host_query_id).map_or(hit.host_query_id.as_str(), |q| q.name.as_str());
    let axis = if left.len() > 1 || right.len() > 1 {
        format!("{} × {}", left.join(" · "), right.join(" · "))
    } else {
        format!("{} ↔ {}", left[0], right[0])
    };
    let note = format!("Created {} · {host_name} · {axis}", check.name);
    NewCheckResult::Created { check, note }
}

/// Intent for the Confirm commit gate (computed by `confirm_frozen_check_remap` in the engine).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmRemapCommit {
    pub op_id: String,
    pub next_map: KeyMapDef,
    pub project_id_at_start: String,
    pub binding_at_start: String,
    pub expected_map_revision: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ConfirmRemapCommitResult {
    Applied {
        #[serde(rename = "opId")]
        op_id: String,
        #[serde(rename = "mapId")]
        map_id: String,
    },
    Stale {
        #[serde(rename = "opId")]
        op_id: String,
        reason: String,
    },
}

/// Fold a confirmed remap only while identity, binding, and revision all still match.
pub fn commit_confirm_remap(project: &Project, intent: &ConfirmRemapCommit) -> (Project, ConfirmRemapCommitResult) {
    let stale = |reason: &str| {
        (project.clone(), ConfirmRemapCommitResult::Stale { op_id: intent.op_id.clone(), reason: reason.to_owned() })
    };
    if project.id != intent.project_id_at_start {
        return stale("Project changed before Confirm could apply — refresh and retry.");
    }
    let Some(live) = project.workspace.key_maps.iter().find(|m| m.id == intent.next_map.id) else {
        return stale("Mapping missing before Confirm could apply — refresh and retry.");
    };
    if key_map_binding_fingerprint(live) != intent.binding_at_start {
        return stale("Mapping binding changed before Confirm could apply — refresh and retry.");
    }
    if key_map_revision(Some(live), Some(&project.workspace)) != intent.expected_map_revision {
        return stale("Mapping changed before Confirm could apply — refresh the remap preview.");
    }
    (
        crate::mapping_apply::upsert_key_map_into_project(project, &intent.next_map),
        ConfirmRemapCommitResult::Applied { op_id: intent.op_id.clone(), map_id: intent.next_map.id.clone() },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attrs_singular_soft_migrates_to_arrays() {
        let json = serde_json::json!({
            "kind": "attrs",
            "host_query_id": "q1",
            "left_attr": "a",
            "right_attr": "b",
            "sample_column": "id"
        });
        let p: MappingCheckProjection = serde_json::from_value(json).unwrap();
        let n = p.normalize_attrs();
        match n {
            MappingCheckProjection::Attrs {
                left_attrs,
                right_attrs,
                sample_columns,
                ..
            } => {
                assert_eq!(left_attrs, vec!["a"]);
                assert_eq!(right_attrs, vec!["b"]);
                assert_eq!(sample_columns, vec!["id"]);
            }
            _ => panic!("expected attrs"),
        }
    }

    #[test]
    fn mapping_check_round_trip_json() {
        let check = MappingCheck {
            id: "check_lab_quality".into(),
            name: "Lab quality".into(),
            map_id: "map_lab".into(),
            input_refs: vec!["q_orders".into()],
            group_attributes: vec![],
            cohort_predicate: String::new(),
            projection: MappingCheckProjection::LabV1,
            allow_decisions: vec![],
        };
        let json = serde_json::to_value(&check).unwrap();
        assert_eq!(json["projection"]["kind"], "lab_v1");
        let back: MappingCheck = serde_json::from_value(json).unwrap();
        assert_eq!(back, check);
    }

    #[test]
    fn check_run_rejects_missing_comparability() {
        let bad = serde_json::json!({
            "id": "run_1",
            "check_id": "c1",
            "ran_at": "2026-01-01T00:00:00Z",
            "map_revision": "abc",
            "check_definition_revision": "def",
            "total_positions": 0,
            "cells": []
        });
        assert!(serde_json::from_value::<CheckRun>(bad).is_err());
    }

    fn ws_with(maps: Vec<KeyMapDef>, queries: Vec<serde_json::Value>) -> Workspace {
        serde_json::from_value(serde_json::json!({ "focus_query_id": "host", "key_maps": maps, "queries": queries })).unwrap()
    }

    fn sql_query(id: &str, sql: &str) -> serde_json::Value {
        serde_json::json!({ "id": id, "name": id, "steps": [{ "type": "CustomSql", "payload": { "raw_sql": sql } }] })
    }

    fn check_for(refs: &[&str]) -> MappingCheck {
        MappingCheck {
            id: "c".into(), name: "c".into(), map_id: "m".into(),
            input_refs: refs.iter().map(|s| s.to_string()).collect(), group_attributes: vec![],
            cohort_predicate: String::new(), projection: MappingCheckProjection::LabV1, allow_decisions: vec![],
        }
    }

    fn run_with(map_rev: &str, inputs: Vec<CheckInputRevision>, def: &str, comparability: CheckComparability) -> CheckRun {
        CheckRun {
            id: "r".into(), check_id: "c".into(), ran_at: "t".into(), map_revision: map_rev.into(),
            input_revisions: inputs, check_definition_revision: def.into(), total_positions: 1, cells: vec![],
            comparability, cells_incomplete: false, group_count: None, covered_positions: None, unmapped_positions: None,
        }
    }

    #[test]
    fn map_revision_tracks_rows_schema_and_apply_bindings_and_is_v3() {
        let mut a = KeyMapDef::new("m", "m");
        a.entries = vec![KeyMapEntry::pair("a", "1")];
        let ws = ws_with(vec![a.clone()], vec![sql_query("host", "select 1")]);
        let base = key_map_revision(Some(&a), Some(&ws));
        assert!(base.starts_with("v3:map:m:n=1:h="));
        assert_eq!(key_map_revision(None, None), "missing_map");
        let mut changed = a.clone();
        changed.entries[0].output_values = vec!["2".into()];
        assert_ne!(base, key_map_revision(Some(&changed), Some(&ws)));
        let mut scd = a.clone();
        scd.editable_columns = vec!["note".into()];
        assert_ne!(base, key_map_revision(Some(&scd), Some(&ws)));
        // Row order is not identity.
        let mut two = a.clone();
        two.entries = vec![KeyMapEntry::pair("a", "1"), KeyMapEntry::pair("b", "2")];
        let mut rev = two.clone();
        rev.entries.reverse();
        assert_eq!(key_map_revision(Some(&two), Some(&ws)), key_map_revision(Some(&rev), Some(&ws)));
        // Apply output bindings change remap semantics without map rows.
        let bound = ws_with(vec![a.clone()], vec![serde_json::json!({ "id": "host", "name": "host", "steps": [
            { "type": "ApplyKeyMap", "payload": { "columns": ["k"], "map_id": "m",
              "output_bindings": [{ "map_column": "to", "destination_column": "k" }] } } ] })]);
        assert_ne!(base, key_map_revision(Some(&a), Some(&bound)));
        // Query-backed: SoT is the query definition.
        let mut q = KeyMapDef::new("m", "m");
        q.storage = KeyMapStorage::Query { query_id: "src".into() };
        let w1 = ws_with(vec![q.clone()], vec![sql_query("src", "select 1")]);
        let w2 = ws_with(vec![q.clone()], vec![sql_query("src", "select 2")]);
        assert_ne!(key_map_revision(Some(&q), Some(&w1)), key_map_revision(Some(&q), Some(&w2)));
    }

    #[test]
    fn input_revisions_are_honest_about_path_only_cycles_and_placeholders() {
        let load = serde_json::json!({ "id": "csv", "name": "csv", "steps": [
            { "type": "LoadCsv", "payload": { "path": "/a.csv" } } ] });
        let ws = ws_with(vec![], vec![
            load,
            sql_query("clean", "select 1"),
            sql_query("bad", "select {{param}}"),
            sql_query("ok_ref", "select * from {{query:clean}}"),
        ]);
        let c = check_for(&["csv", "clean", "bad", "ok_ref", "ghost"]);
        let revs = collect_input_revisions(&ws, &c);
        assert!(revs[0].revision.is_none() && revs[0].unknown_reason.as_deref().unwrap().contains("path-only"));
        assert!(revs[1].revision.as_deref().unwrap().starts_with("v3:steps:"));
        assert!(revs[2].unknown_reason.as_deref().unwrap().contains("unsupported placeholders"));
        // Resolved `{{query:id}}` placeholders are fine.
        assert!(revs[3].revision.is_some());
        assert_eq!(revs[4].unknown_reason.as_deref(), Some("query missing"));
        match run_comparability(&revs) {
            CheckComparability::Limited { reason } => assert!(reason.contains("path-only")),
            other => panic!("{other:?}"),
        }
        assert_eq!(run_comparability(&revs[1..2]), CheckComparability::Full);
        // A dependency cycle degrades to limited, never loops.
        let cyc = ws_with(vec![], vec![
            sql_query("a", "select * from {{query:b}}"), sql_query("b", "select * from {{query:a}}"),
        ]);
        let r = input_revision_for_query(&cyc, "a");
        assert!(r.revision.is_none() && r.unknown_reason.unwrap().contains("cycle"));
    }

    #[test]
    fn attribution_requires_full_comparability_and_same_encoding() {
        let full = CheckComparability::Full;
        let inp = |r: &str| vec![CheckInputRevision { ref_id: "x".into(), revision: Some(r.into()), unknown_reason: None }];
        let a = run_with("v3:a", inp("1"), "d", full.clone());
        assert_eq!(attribute_delta(&a, &run_with("v3:a", inp("1"), "d", full.clone())), CheckDeltaAttribution::Unchanged);
        assert_eq!(attribute_delta(&a, &run_with("v3:b", inp("1"), "d", full.clone())), CheckDeltaAttribution::MappingChanged);
        assert_eq!(attribute_delta(&a, &run_with("v3:a", inp("2"), "d", full.clone())), CheckDeltaAttribution::InputsChanged);
        assert_eq!(attribute_delta(&a, &run_with("v3:b", inp("2"), "d", full.clone())), CheckDeltaAttribution::BothChanged);
        assert_eq!(attribute_delta(&a, &run_with("v3:a", inp("1"), "d2", full.clone())), CheckDeltaAttribution::DefinitionChanged);
        // A run minted by an older encoding cannot attribute change.
        assert_eq!(attribute_delta(&run_with("v2:a", inp("1"), "d", full.clone()), &a), CheckDeltaAttribution::Limited);
        let limited = CheckComparability::Limited { reason: "x".into() };
        assert_eq!(attribute_delta(&a, &run_with("v3:a", inp("1"), "d", limited)), CheckDeltaAttribution::Limited);
    }

    #[test]
    fn allow_decision_needs_explanation_and_replaces_same_group() {
        let c = check_for(&[]);
        assert!(upsert_allow_decision(&c, "g", "   ", "t").is_err());
        let once = upsert_allow_decision(&c, "g", " ok ", "t1").unwrap();
        let twice = upsert_allow_decision(&once, "g", "newer", "t2").unwrap();
        assert_eq!(twice.allow_decisions.len(), 1);
        assert_eq!(twice.allow_decisions[0].explanation, "newer");
        let other = upsert_allow_decision(&twice, "h", "more", "t3").unwrap();
        assert_eq!(other.allow_decisions.len(), 2);
    }

    fn project_with(ws: Workspace) -> Project {
        let mut p: Project = serde_json::from_value(serde_json::json!({
            "format_version": 6, "id": "p", "name": "P", "project_uid": "u",
            "workspace": { "focus_query_id": "host", "key_maps": [], "queries": [] },
        }))
        .unwrap();
        p.workspace = ws;
        p
    }

    #[test]
    fn check_creation_requires_explicit_wired_join_and_never_guesses() {
        let mut m = KeyMapDef::new("m", "Customers");
        m.entries = vec![KeyMapEntry::pair("a", "1")];
        let join = |on: &str| serde_json::json!({ "type": "Join", "payload": { "right_query_id": "dim",
            "join_type": "left", "left_on": [on], "right_on": ["x"] } });
        let wire = serde_json::json!({ "type": "ApplyKeyMap", "payload": { "columns": ["a"], "map_id": "m" } });
        let ws = ws_with(vec![m], vec![
            serde_json::json!({ "id": "host", "name": "Host", "steps": [wire.clone(), join("a"), join("a")] }),
            serde_json::json!({ "id": "other", "name": "Other", "steps": [join("a")] }),
            serde_json::json!({ "id": "dim", "name": "dim", "steps": [] }),
        ]);
        let project = project_with(ws);
        let input = |host: &str, idx: Option<usize>| NewCheckInput {
            map_id: "m".into(), host_query_id: host.into(), join_step_index: idx,
            left_attrs: vec![" city ".into()], right_attrs: vec!["tier".into()], sample_columns: vec![],
        };
        let refused = |r: NewCheckResult| match r { NewCheckResult::Refused { message } => message, o => panic!("{o:?}") };
        assert!(refused(create_mapping_check(&project, &NewCheckInput { map_id: "zz".into(), ..input("host", Some(1)) })).contains("not found"));
        assert!(refused(create_mapping_check(&project, &NewCheckInput { left_attrs: vec![], ..input("host", Some(1)) })).contains("Choose left and right"));
        assert!(refused(create_mapping_check(&project, &input("other", Some(0)))).contains("no Apply Mapping"));
        assert!(refused(create_mapping_check(&project, &input("host", Some(9)))).contains("not wired"));
        assert!(refused(create_mapping_check(&project, &input("host", None))).contains("pick joinStepIndex explicitly"));
        let NewCheckResult::Created { check, note } = create_mapping_check(&project, &input("host", Some(2))) else { panic!() };
        assert_eq!(check.id, "check_mapping");
        assert_eq!(check.input_refs, vec!["host"]);
        assert_eq!(check.group_attributes, vec!["city", "tier"]);
        assert!(note.contains("city ↔ tier"), "{note}");
        let MappingCheckProjection::Attrs { sample_columns, left_attr, .. } = check.projection else { panic!() };
        assert_eq!((sample_columns, left_attr), (vec!["city".to_owned()], "city".to_owned()));
        assert_eq!(new_check_id(&["check_mapping", "check_mapping_2"]), "check_mapping_3");
    }

    #[test]
    fn record_check_run_attributes_retains_twenty_and_appends_check_once() {
        let mut m = KeyMapDef::new("m", "m");
        m.entries = vec![KeyMapEntry::pair("a", "1")];
        let ws = ws_with(vec![m], vec![sql_query("host", "select 1")]);
        let mut project = project_with(ws);
        let check = check_for(&["host"]);
        let draft = |id: &str| CheckRunDraft {
            run_id: id.into(), now: "t".into(), cells: vec![], total_positions: 5, cells_incomplete: false,
            group_count: None, covered_positions: None, unmapped_positions: None,
        };
        let first = record_check_run(&project, &check, &draft("r0"));
        assert!(first.attribution.is_none() && first.previous.is_none());
        assert_eq!(first.mapping_checks.len(), 1);
        for i in 0..25 {
            let rec = record_check_run(&project, &check, &draft(&format!("r{i}")));
            project.mapping_checks = rec.mapping_checks;
            project.mapping_check_runs = rec.mapping_check_runs;
        }
        assert_eq!(project.mapping_checks.len(), 1);
        assert_eq!(project.mapping_check_runs.len(), MAX_CHECK_RUNS);
        assert_eq!(project.mapping_check_runs.last().unwrap().id, "r24");
        let next = record_check_run(&project, &check, &draft("r25"));
        assert_eq!(next.attribution, Some(CheckDeltaAttribution::Unchanged));
        // Truncated overview is never a full matrix.
        let truncated = CheckRunDraft { cells_incomplete: true, group_count: Some(80), ..draft("r26") };
        let rec = record_check_run(&project, &check, &truncated);
        assert!(matches!(rec.run.comparability, CheckComparability::Limited { ref reason } if reason.contains("top-0 of 80")));
    }

    #[test]
    fn confirm_commit_gate_checks_project_binding_and_revision() {
        let mut m = KeyMapDef::new("m", "m");
        m.entries = vec![KeyMapEntry::pair("a", "1")];
        let ws = ws_with(vec![m.clone()], vec![sql_query("host", "select 1")]);
        let project = project_with(ws);
        let mut next = m.clone();
        next.entries[0].output_values = vec!["9".into()];
        let intent = ConfirmRemapCommit {
            op_id: "o".into(), next_map: next.clone(), project_id_at_start: project.id.clone(),
            binding_at_start: key_map_binding_fingerprint(&m),
            expected_map_revision: key_map_revision(Some(&m), Some(&project.workspace)),
        };
        let (done, res) = commit_confirm_remap(&project, &intent);
        assert!(matches!(res, ConfirmRemapCommitResult::Applied { .. }));
        assert_eq!(done.workspace.key_maps[0].entries[0].output_values, vec!["9"]);
        let stale = |intent: &ConfirmRemapCommit, p: &Project| match commit_confirm_remap(p, intent) {
            (kept, ConfirmRemapCommitResult::Stale { reason, .. }) => {
                assert_eq!(&kept, p, "stale commit must not mutate");
                reason
            }
            _ => panic!("expected stale"),
        };
        assert!(stale(&ConfirmRemapCommit { project_id_at_start: "other".into(), ..intent.clone() }, &project).contains("Project changed"));
        assert!(stale(&ConfirmRemapCommit { binding_at_start: "x".into(), ..intent.clone() }, &project).contains("binding changed"));
        assert!(stale(&ConfirmRemapCommit { expected_map_revision: "x".into(), ..intent.clone() }, &project).contains("Mapping changed"));
        assert!(stale(&intent, &done).contains("Mapping changed"));
    }
}
