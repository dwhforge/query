//! Mapping Apply domain authority (ADR-0056 Phase D, ADR-0038 / ADR-0037 / ADR-0024).
//!
//! Owns: Join ↔ Mapping binding, ApplyPlan resolution (output bindings, Join rewrite
//! legality, revision token), the Apply fold into a workspace (graph mutation), and the
//! Mapping-list mutations (`upsert` / `delete`) that keep ApplyKeyMap snapshots coherent.
//! Application only sequences calls through the `mapping_apply_plan` Host command.
//!
//! Revision tokens are Rust-owned and only ever compared against tokens produced by this
//! module (stale-refuse at commit); they are not a warehouse-freshness claim.

use crate::graph_authoring::{basis_query_fingerprints, key_map_definition_fingerprint, target_key};
use crate::model::{
    apply_keymap_output_bindings, ApplyKeyMapOutputBinding, JoinType, KeyMapDef, KeyMapStorage,
    QueryDef, TransformationStep, Workspace,
};
use crate::project::Project;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use ts_rs::TS;

/// Stable short digest for revision tokens (stale-refuse; not security-relevant).
pub fn revision_hash(input: &str) -> String {
    let digest = Sha256::digest(input.as_bytes());
    hex::encode(&digest[..8])
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
pub enum ApplySide {
    Left,
    Right,
    Both,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
pub enum ProbeSide {
    Left,
    Right,
}

/// Rewritten Join ON equalities (destinations ↔ right columns).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
#[serde(rename_all = "camelCase")]
pub struct JoinRewrite {
    pub left_on: Vec<String>,
    pub right_on: Vec<String>,
}

/// Join identity + probe context a Mapping operation was prepared against.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct KeyMapJoinCtx {
    pub host_query_id: String,
    #[ts(type = "number")]
    pub join_step_index: usize,
    pub right_query_id: String,
    pub left_on: Vec<String>,
    pub right_on: Vec<String>,
    /// Join type at open time — LEFT→INNER during Save must abort Apply.
    pub join_type: JoinType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub probe_side: Option<ProbeSide>,
    /// Fact columns for ApplyKeyMap (selected Join keys, ADR-0024).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub apply_left_on: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub apply_right_on: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub output_column_left: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub output_column_right: Option<String>,
    /// ADR-0037: multi-output Apply destinations per side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub output_bindings_left: Option<Vec<ApplyKeyMapOutputBinding>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub output_bindings_right: Option<Vec<ApplyKeyMapOutputBinding>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub join_rewrite: Option<JoinRewrite>,
}

/// Join coordinates sufficient to find the Mapping already wired to a Join key
/// (read-only; carries no join type, unlike [`KeyMapJoinCtx`]).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
#[serde(rename_all = "camelCase")]
pub struct JoinBindingProbe {
    pub host_query_id: String,
    #[ts(type = "number")]
    pub join_step_index: usize,
    pub right_query_id: String,
    pub left_on: Vec<String>,
    pub right_on: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub probe_side: Option<ProbeSide>,
}

impl KeyMapJoinCtx {
    pub fn probe(&self) -> JoinBindingProbe {
        JoinBindingProbe {
            host_query_id: self.host_query_id.clone(),
            join_step_index: self.join_step_index,
            right_query_id: self.right_query_id.clone(),
            left_on: self.left_on.clone(),
            right_on: self.right_on.clone(),
            probe_side: self.probe_side,
        }
    }
}

fn fold(s: &str) -> String {
    s.to_lowercase()
}

/// Names that refer to `join_col` at each step, walking renames backward; first matching
/// ApplyKeyMap wins. Never falls back to an unrelated ApplyKeyMap.
fn scan_map_for_join_col(steps: &[TransformationStep], upto: Option<usize>, join_col: Option<&str>) -> Option<String> {
    let join_col = join_col.filter(|c| !c.trim().is_empty())?;
    let end = upto.map_or(steps.len(), |u| u.min(steps.len()));
    let mut names: HashSet<String> = HashSet::from([fold(join_col)]);
    for step in steps[..end].iter().rev() {
        match step {
            TransformationStep::RenameColumn { from, to } => {
                if names.contains(&fold(to)) {
                    names.remove(&fold(to));
                    names.insert(fold(from));
                }
            }
            TransformationStep::ApplyKeyMap { columns, map_id, .. } => {
                if columns.iter().any(|c| names.contains(&fold(c))) {
                    return Some(target_key(map_id));
                }
            }
            _ => {}
        }
    }
    None
}

/// Prefer the KeyMap already wired via ApplyKeyMap on this Join's key column
/// (host before Join for left; right query for right).
pub fn find_apply_key_map_id_for_join(ws: &Workspace, probe: &JoinBindingProbe) -> Option<String> {
    let host = ws.queries.iter().find(|q| q.id == probe.host_query_id);
    let right = ws.queries.iter().find(|q| q.id == probe.right_query_id);
    let on_right = || right.and_then(|q| scan_map_for_join_col(&q.steps, None, probe.right_on.first().map(String::as_str)));
    let on_host = || {
        host.and_then(|q| {
            scan_map_for_join_col(&q.steps, Some(probe.join_step_index), probe.left_on.first().map(String::as_str))
        })
    };
    if probe.probe_side == Some(ProbeSide::Right) {
        on_right().or_else(on_host)
    } else {
        on_host().or_else(on_right)
    }
}

/// One Join in the workspace with the Mapping already wired to its key (left probe).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
#[serde(rename_all = "camelCase")]
pub struct JoinMapBinding {
    pub host_query_id: String,
    #[ts(type = "number")]
    pub join_step_index: usize,
    pub right_query_id: String,
    pub left_on: Vec<String>,
    pub right_on: Vec<String>,
    pub map_id: String,
}

/// Workspace-wide Join ↔ Mapping binding index (Join steps with a wired Mapping only).
/// Same integrity as [`find_apply_key_map_id_for_join`]; lets sync readers filter by map id
/// without re-implementing the binding walk.
pub fn join_map_bindings(ws: &Workspace) -> Vec<JoinMapBinding> {
    let mut out = Vec::new();
    for q in &ws.queries {
        for (i, step) in q.steps.iter().enumerate() {
            let TransformationStep::Join { right_query_id, left_on, right_on, .. } = step else { continue };
            let probe = JoinBindingProbe {
                host_query_id: q.id.clone(),
                join_step_index: i,
                right_query_id: target_key(right_query_id),
                left_on: left_on.clone(),
                right_on: right_on.clone(),
                probe_side: Some(ProbeSide::Left),
            };
            if let Some(map_id) = find_apply_key_map_id_for_join(ws, &probe) {
                out.push(JoinMapBinding {
                    host_query_id: probe.host_query_id,
                    join_step_index: i,
                    right_query_id: probe.right_query_id,
                    left_on: probe.left_on,
                    right_on: probe.right_on,
                    map_id,
                });
            }
        }
    }
    out
}

fn join_matches(step: Option<&TransformationStep>, ctx: &KeyMapJoinCtx) -> bool {
    matches!(step, Some(TransformationStep::Join { right_query_id, join_type, left_on, right_on })
        if target_key(right_query_id) == ctx.right_query_id
            && *left_on == ctx.left_on && *right_on == ctx.right_on && *join_type == ctx.join_type)
}

/// After an ApplyKeyMap insert the Join may shift; find the same Join by right + ON + type.
pub fn resolve_join_step(ws: &Workspace, ctx: &KeyMapJoinCtx) -> Option<usize> {
    let q = ws.queries.iter().find(|q| q.id == ctx.host_query_id)?;
    if join_matches(q.steps.get(ctx.join_step_index), ctx) {
        return Some(ctx.join_step_index);
    }
    (0..q.steps.len()).find(|i| join_matches(q.steps.get(*i), ctx))
}

// ---------------------------------------------------------------------------
// Revision
// ---------------------------------------------------------------------------

/// Apply-operation revision (ADR-0038).
/// - seed: definition + entry values (exact strings — no undocumented trim)
/// - query: binding + transitive known query defs and nested KeyMap definitions
/// - source/ref: definition/binding only — not a claim about warehouse content
pub fn key_map_revision_fingerprint(map: &KeyMapDef, ws: Option<&Workspace>) -> String {
    let definition = key_map_definition_fingerprint(map);
    let kind = map.storage_kind();
    let KeyMapStorage::Query { query_id } = &map.storage else {
        return format!("apply:{}:{kind}:{}", map.id, revision_hash(&definition));
    };
    let qid = query_id.trim();
    let q = ws.and_then(|w| w.queries.iter().find(|x| x.id == qid));
    let execution = q
        .map(|q| serde_json::to_value(q.execution).unwrap_or_default())
        .unwrap_or_else(|| serde_json::json!("local"));
    let basis = match ws {
        Some(w) if !qid.is_empty() => Some(match basis_query_fingerprints(w, qid) {
            Ok(ev) => {
                let defs: BTreeMap<_, _> = ev.defs.into_iter().collect();
                let maps: BTreeMap<_, _> = ev.maps.into_iter().collect();
                serde_json::json!([defs, maps])
            }
            Err(error) => serde_json::json!(error),
        }),
        _ => None,
    };
    let payload = serde_json::json!([definition, qid, execution, basis]);
    format!("apply:{}:query:{}", map.id, revision_hash(&payload.to_string()))
}

// ---------------------------------------------------------------------------
// ApplyPlan
// ---------------------------------------------------------------------------

/// Confirmed review / Lens choice — no defaults after this.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct ApplyUserChoice {
    pub side: ApplySide,
    /// Included output bindings (subset allowed). Empty is invalid when a choice is present.
    pub bindings: Vec<ApplyKeyMapOutputBinding>,
    /// When set, rewrite Join ON (requires the frozen Join identity at commit).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub join_rewrite: Option<JoinRewrite>,
}

/// Fully resolved Apply operation. `map_revision` is checked at commit against the live map.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct ApplyPlan {
    pub map: KeyMapDef,
    pub ctx: KeyMapJoinCtx,
    pub side: ApplySide,
    pub left_cols: Vec<String>,
    pub right_cols: Vec<String>,
    pub output_column_left: String,
    pub output_column_right: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub output_bindings_left: Option<Vec<ApplyKeyMapOutputBinding>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub output_bindings_right: Option<Vec<ApplyKeyMapOutputBinding>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub join_rewrite: Option<JoinRewrite>,
    pub map_revision: String,
}

fn fact_cols_from_ctx(ctx: &KeyMapJoinCtx, map: &KeyMapDef, left: bool) -> Vec<String> {
    let apply_on = if left { &ctx.apply_left_on } else { &ctx.apply_right_on };
    if let Some(cols) = apply_on.as_ref().filter(|c| !c.is_empty()) {
        return cols.clone();
    }
    let on = if left { &ctx.left_on } else { &ctx.right_on };
    let from_len = map.from_columns_eff().len();
    if from_len > 1 && on.len() >= from_len {
        return on[..from_len].to_vec();
    }
    vec![on.first().cloned().unwrap_or_else(|| "key".into())]
}

fn validate_bindings(bindings: &[ApplyKeyMapOutputBinding], map_outs: &[String], label: &str) -> Result<(), String> {
    if bindings.is_empty() {
        return Err(format!("{label}: confirmed Apply choice has no output bindings."));
    }
    let known: HashSet<String> = map_outs.iter().map(|c| fold(c)).collect();
    let (mut seen_map, mut seen_dest) = (HashSet::new(), HashSet::new());
    for b in bindings {
        let (mc, dc) = (b.map_column.trim(), b.destination_column.trim());
        if mc.is_empty() || dc.is_empty() {
            return Err(format!("{label}: each binding needs map_column and destination_column."));
        }
        if !known.contains(&fold(mc)) {
            return Err(format!("{label}: unknown map output '{mc}' (map has: {}).", map_outs.join(", ")));
        }
        if !seen_map.insert(fold(mc)) {
            return Err(format!("{label}: duplicate map_column '{mc}'."));
        }
        if !seen_dest.insert(fold(dc)) {
            return Err(format!("{label}: duplicate destination '{dc}'."));
        }
    }
    Ok(())
}

fn validate_map_basics(map: &KeyMapDef) -> Result<(), String> {
    let (from, outs) = (map.from_columns_eff(), map.output_columns_eff());
    if from.is_empty() || from.iter().any(|c| c.trim().is_empty()) {
        return Err(format!("Mapping '{}': from columns are required.", map.id));
    }
    if outs.is_empty() || outs.iter().any(|c| c.trim().is_empty()) {
        return Err(format!("Mapping '{}': output columns are required.", map.id));
    }
    let mut names = HashSet::new();
    for c in from.iter().chain(outs.iter()) {
        if !names.insert(fold(c)) {
            return Err(format!("Mapping '{}': duplicate map column name '{c}'.", map.id));
        }
    }
    if let KeyMapStorage::Query { query_id } = &map.storage {
        if query_id.trim().is_empty() {
            return Err(format!("Mapping '{}': query_id is empty.", map.id));
        }
    }
    Ok(())
}

fn default_bindings(outs: &[String], dest: &str) -> Vec<ApplyKeyMapOutputBinding> {
    if outs.len() > 1 {
        outs.iter()
            .enumerate()
            .map(|(i, c)| ApplyKeyMapOutputBinding {
                map_column: c.clone(),
                destination_column: if i == 0 { dest.to_owned() } else { c.clone() },
            })
            .collect()
    } else {
        apply_keymap_output_bindings(&[], &[dest.to_owned()], outs.first().map(String::as_str).unwrap_or("to"))
    }
}

/// Resolve user choice + Join context into an [`ApplyPlan`].
///
/// - `choice` omitted → defaults for the scalar / no-review path.
/// - `choice` present with empty or invalid bindings → error (never silent defaults).
///
/// Schema existence of destination columns is a prepare/describe concern; this layer
/// refuses elementary binding / map ambiguity only.
pub fn resolve_apply_plan(
    map: &KeyMapDef,
    ctx: &KeyMapJoinCtx,
    side: ApplySide,
    choice: Option<&ApplyUserChoice>,
    ws: Option<&Workspace>,
) -> Result<ApplyPlan, String> {
    validate_map_basics(map)?;
    let left_cols = fact_cols_from_ctx(ctx, map, true);
    let right_cols = fact_cols_from_ctx(ctx, map, false);
    let from_len = map.from_columns_eff().len();
    let outs = map.output_columns_eff();

    if matches!(side, ApplySide::Left | ApplySide::Both) && left_cols.len() < from_len {
        return Err(format!("Apply left keys ({}) must cover map From arity ({from_len}).", left_cols.len()));
    }
    if matches!(side, ApplySide::Right | ApplySide::Both) && right_cols.len() < from_len {
        return Err(format!("Apply right keys ({}) must cover map From arity ({from_len}).", right_cols.len()));
    }

    let output_column_left = ctx
        .output_column_left
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| left_cols[0].clone());
    let out_left_idx = left_cols.iter().position(|c| fold(c) == fold(&output_column_left));
    let output_column_right = ctx
        .output_column_right
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(str::to_owned)
        .or_else(|| right_cols.get(out_left_idx.unwrap_or(0)).cloned())
        .unwrap_or_else(|| right_cols[0].clone());

    let (mut bindings_left, mut bindings_right) = (None, None);
    let mut join_rewrite = None;
    let resolved_side;

    if let Some(choice) = choice {
        resolved_side = choice.side;
        join_rewrite = choice.join_rewrite.clone();
        match choice.side {
            ApplySide::Left => bindings_left = Some(choice.bindings.clone()),
            ApplySide::Right => bindings_right = Some(choice.bindings.clone()),
            ApplySide::Both => {
                bindings_left = Some(choice.bindings.clone());
                bindings_right = Some(choice.bindings.clone());
            }
        }
        if matches!(choice.side, ApplySide::Left | ApplySide::Both) {
            validate_bindings(bindings_left.as_deref().unwrap_or(&[]), &outs, "Apply review (left)")?;
        }
        if matches!(choice.side, ApplySide::Right | ApplySide::Both) {
            validate_bindings(bindings_right.as_deref().unwrap_or(&[]), &outs, "Apply review (right)")?;
        }
    } else {
        resolved_side = side;
        if matches!(side, ApplySide::Left | ApplySide::Both) {
            bindings_left = Some(default_bindings(&outs, &output_column_left));
        }
        if matches!(side, ApplySide::Right | ApplySide::Both) {
            bindings_right = Some(default_bindings(&outs, &output_column_right));
        }
        // "Apply map only" must not inherit a stale ctx rewrite.
    }

    if let Some(rewrite) = &join_rewrite {
        if rewrite.left_on.is_empty() || rewrite.left_on.len() != rewrite.right_on.len() {
            return Err("Join rewrite needs aligned leftOn/rightOn.".into());
        }
    }

    Ok(ApplyPlan {
        map: map.clone(),
        ctx: ctx.clone(),
        side: resolved_side,
        left_cols,
        right_cols,
        output_column_left,
        output_column_right,
        output_bindings_left: bindings_left,
        output_bindings_right: bindings_right,
        join_rewrite,
        map_revision: key_map_revision_fingerprint(map, ws),
    })
}

// ---------------------------------------------------------------------------
// Fold (graph mutation)
// ---------------------------------------------------------------------------

/// Result of folding an [`ApplyPlan`] into a project.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ApplyCommitResult {
    Ok {
        #[serde(rename = "mapId")]
        map_id: String,
    },
    JoinGone {
        #[serde(rename = "mapId")]
        map_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        reason: Option<String>,
    },
    Stale {
        #[serde(rename = "mapId")]
        map_id: String,
        reason: String,
    },
}

impl ApplyCommitResult {
    pub fn is_ok(&self) -> bool {
        matches!(self, Self::Ok { .. })
    }
}

fn default_output_bindings(
    map: &KeyMapDef,
    fact_cols: &[String],
    output_column: Option<&str>,
    explicit: Option<&[ApplyKeyMapOutputBinding]>,
) -> Vec<ApplyKeyMapOutputBinding> {
    if let Some(b) = explicit.filter(|b| !b.is_empty()) {
        return b.to_vec();
    }
    let outs = map.output_columns_eff();
    let first_override = output_column.map(str::trim).filter(|c| !c.is_empty());
    if outs.len() <= 1 {
        let fact = first_override.map(|c| vec![c.to_owned()]).unwrap_or_else(|| fact_cols.to_vec());
        return apply_keymap_output_bindings(&[], &fact, outs.first().map(String::as_str).unwrap_or("to"));
    }
    // Multi-output: destination defaults to the map column name (new fact columns).
    outs.iter()
        .enumerate()
        .map(|(i, c)| ApplyKeyMapOutputBinding {
            map_column: c.clone(),
            destination_column: if i == 0 { first_override.unwrap_or(c).to_owned() } else { c.clone() },
        })
        .collect()
}

/// Insert or update ApplyKeyMap at `at`. Returns whether a new step was spliced in.
fn upsert_apply_step(
    steps: &[TransformationStep],
    at: usize,
    columns: &[String],
    map: &KeyMapDef,
    output_column: Option<&str>,
    explicit: Option<&[ApplyKeyMapOutputBinding]>,
) -> (Vec<TransformationStep>, bool) {
    let mut next = steps.to_vec();
    let cols: Vec<String> = columns.iter().filter(|c| !c.trim().is_empty()).cloned().collect();
    if cols.is_empty() {
        return (next, false);
    }
    let bindings = default_output_bindings(map, &cols, output_column, explicit);
    let key = |cs: &[String]| cs.iter().map(|c| fold(c)).collect::<Vec<_>>().join("\0");
    let wanted = key(&cols);
    let existing = next.iter().enumerate().position(|(i, s)| {
        i <= at
            && matches!(s, TransformationStep::ApplyKeyMap { map_id, columns, .. }
                if target_key(map_id) == map.id && key(columns) == wanted)
    });
    let as_of_column = existing.and_then(|i| match &next[i] {
        TransformationStep::ApplyKeyMap { as_of_column, .. } => as_of_column.clone(),
        _ => None,
    });
    let step = TransformationStep::ApplyKeyMap {
        columns: cols,
        output_bindings: bindings,
        as_of_column,
        map_id: map.id.clone().into(),
        entries: map.entries.clone(),
    };
    match existing {
        Some(i) => {
            next[i] = step;
            (next, false)
        }
        None => {
            next.insert(at.min(next.len()), step);
            (next, true)
        }
    }
}

pub fn upsert_key_map_list(maps: &[KeyMapDef], map: &KeyMapDef) -> Vec<KeyMapDef> {
    let mut next = maps.to_vec();
    match next.iter().position(|m| m.id == map.id) {
        Some(i) => next[i] = map.clone(),
        None => next.push(map.clone()),
    }
    next
}

/// Fold an [`ApplyPlan`] into `ws` using the **live** map (never a stale plan snapshot).
fn apply_key_map_to_workspace(ws: &Workspace, plan: &ApplyPlan, join_idx: usize, live: &KeyMapDef) -> Result<Workspace, String> {
    let ctx = &plan.ctx;
    let join_rewrite = plan.join_rewrite.as_ref().or(ctx.join_rewrite.as_ref());
    let bindings_left = plan.output_bindings_left.as_ref().or(ctx.output_bindings_left.as_ref());
    let bindings_right = plan.output_bindings_right.as_ref().or(ctx.output_bindings_right.as_ref());
    let want_rewrite = join_rewrite.is_some_and(|r| !r.left_on.is_empty() && !r.right_on.is_empty());
    let gone = "Target Join was removed or changed — Apply+Join refused (no ambiguous fallback).";

    if want_rewrite && plan.side != ApplySide::Right {
        let host = ws.queries.iter().find(|q| q.id == ctx.host_query_id);
        if !host.is_some_and(|h| join_matches(h.steps.get(join_idx), ctx)) {
            return Err(gone.into());
        }
    }

    let mut queries: Vec<QueryDef> = Vec::with_capacity(ws.queries.len());
    for q in &ws.queries {
        if plan.side != ApplySide::Right && q.id == ctx.host_query_id {
            let (mut steps, inserted_before) = upsert_apply_step(
                &q.steps,
                join_idx,
                &plan.left_cols,
                live,
                Some(plan.output_column_left.as_str()),
                bindings_left.map(Vec::as_slice),
            );
            if let (true, Some(rewrite)) = (want_rewrite, join_rewrite) {
                let idx = if inserted_before { join_idx + 1 } else { join_idx };
                if !join_matches(steps.get(idx), ctx) {
                    return Err("Target Join could not be located after Apply insert — refused without rewriting another Join.".into());
                }
                if let TransformationStep::Join { left_on, right_on, .. } = &mut steps[idx] {
                    *left_on = rewrite.left_on.clone();
                    *right_on = rewrite.right_on.clone();
                }
            }
            queries.push(QueryDef { steps, ..q.clone() });
        } else if plan.side != ApplySide::Left && q.id == ctx.right_query_id {
            let (steps, _) = upsert_apply_step(
                &q.steps,
                q.steps.len(),
                &plan.right_cols,
                live,
                Some(plan.output_column_right.as_str()),
                bindings_right.map(Vec::as_slice),
            );
            queries.push(QueryDef { steps, ..q.clone() });
        } else {
            queries.push(q.clone());
        }
    }
    Ok(Workspace {
        queries,
        focus_query_id: ws.focus_query_id.clone(),
        key_maps: upsert_key_map_list(&ws.key_maps, live),
    })
}

/// Pure fold: ApplyKeyMap onto the latest project workspace. The project is returned
/// unchanged unless the result is [`ApplyCommitResult::Ok`].
pub fn apply_plan_onto_project(project: &Project, plan: &ApplyPlan) -> (Project, ApplyCommitResult) {
    let map_id = plan.map.id.clone();
    let Some(live) = project.workspace.key_maps.iter().find(|m| m.id == map_id) else {
        return (project.clone(), ApplyCommitResult::Stale {
            map_id: map_id.clone(),
            reason: format!("Mapping '{map_id}' is missing from the project — re-open Apply."),
        });
    };
    if key_map_revision_fingerprint(live, Some(&project.workspace)) != plan.map_revision {
        return (project.clone(), ApplyCommitResult::Stale {
            map_id,
            reason: "Mapping changed since Apply was prepared — re-open the map and Apply again.".into(),
        });
    }
    let Some(join_idx) = resolve_join_step(&project.workspace, &plan.ctx) else {
        return (project.clone(), ApplyCommitResult::JoinGone { map_id, reason: None });
    };
    match apply_key_map_to_workspace(&project.workspace, plan, join_idx, live) {
        Ok(workspace) => (Project { workspace, ..project.clone() }, ApplyCommitResult::Ok { map_id }),
        Err(reason) => (project.clone(), ApplyCommitResult::JoinGone { map_id, reason: Some(reason) }),
    }
}

/// Source maps must not stash row bodies in the project document (ADR-0022).
pub fn map_for_project_ast(map: &KeyMapDef) -> KeyMapDef {
    if matches!(map.storage, KeyMapStorage::Source { .. }) {
        KeyMapDef { entries: vec![], ..map.clone() }
    } else {
        map.clone()
    }
}

/// Upsert a Mapping and refresh every ApplyKeyMap entry snapshot that references it.
pub fn upsert_key_map_into_project(project: &Project, map: &KeyMapDef) -> Project {
    let for_ast = map_for_project_ast(map);
    let key_maps = upsert_key_map_list(&project.workspace.key_maps, &for_ast);
    let queries = project
        .workspace
        .queries
        .iter()
        .map(|q| QueryDef {
            steps: q
                .steps
                .iter()
                .map(|s| match s {
                    TransformationStep::ApplyKeyMap { columns, output_bindings, as_of_column, map_id, .. }
                        if target_key(map_id) == for_ast.id =>
                    {
                        TransformationStep::ApplyKeyMap {
                            columns: columns.clone(),
                            output_bindings: output_bindings.clone(),
                            as_of_column: as_of_column.clone(),
                            map_id: map_id.clone(),
                            entries: for_ast.entries.clone(),
                        }
                    }
                    other => other.clone(),
                })
                .collect(),
            ..q.clone()
        })
        .collect();
    Project {
        workspace: Workspace { key_maps, queries, focus_query_id: project.workspace.focus_query_id.clone() },
        ..project.clone()
    }
}

/// Remove a Mapping and every ApplyKeyMap step that references it.
pub fn delete_key_map_from_project(project: &Project, map_id: &str) -> (Project, usize) {
    let mut removed = 0;
    let queries = project
        .workspace
        .queries
        .iter()
        .map(|q| QueryDef {
            steps: q
                .steps
                .iter()
                .filter(|s| {
                    let hit = matches!(s, TransformationStep::ApplyKeyMap { map_id: m, .. } if target_key(m) == map_id);
                    removed += usize::from(hit);
                    !hit
                })
                .cloned()
                .collect(),
            ..q.clone()
        })
        .collect();
    let key_maps = project.workspace.key_maps.iter().filter(|m| m.id != map_id).cloned().collect();
    (
        Project {
            workspace: Workspace { queries, key_maps, focus_query_id: project.workspace.focus_query_id.clone() },
            ..project.clone()
        },
        removed,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::KeyMapEntry;

    fn ctx(host: &str, idx: usize) -> KeyMapJoinCtx {
        KeyMapJoinCtx {
            host_query_id: host.into(),
            join_step_index: idx,
            right_query_id: "dim".into(),
            left_on: vec!["sku".into()],
            right_on: vec!["item".into()],
            join_type: JoinType::Left,
            probe_side: None,
            apply_left_on: None,
            apply_right_on: None,
            output_column_left: None,
            output_column_right: None,
            output_bindings_left: None,
            output_bindings_right: None,
            join_rewrite: None,
        }
    }

    fn join() -> TransformationStep {
        TransformationStep::Join {
            right_query_id: "dim".into(),
            join_type: JoinType::Left,
            left_on: vec!["sku".into()],
            right_on: vec!["item".into()],
        }
    }

    fn project(steps: Vec<TransformationStep>, maps: Vec<KeyMapDef>) -> Project {
        serde_json::from_value(serde_json::json!({
            "format_version": 6, "id": "p", "name": "P", "project_uid": "u",
            "workspace": {
                "focus_query_id": "fact",
                "key_maps": maps,
                "queries": [
                    { "id": "fact", "name": "fact", "steps": steps },
                    { "id": "dim", "name": "dim", "steps": [] },
                ],
            },
        }))
        .unwrap()
    }

    fn map() -> KeyMapDef {
        let mut m = KeyMapDef::new("m1", "m1");
        m.entries = vec![KeyMapEntry::pair("a", "b")];
        m
    }

    #[test]
    fn join_bindings_index_lists_only_wired_joins() {
        let mut ws: Workspace = serde_json::from_value(serde_json::json!({
            "focus_query_id": "fact", "key_maps": [],
            "queries": [
                { "id": "fact", "name": "fact", "steps": [
                    { "type": "ApplyKeyMap", "payload": { "columns": ["a"], "map_id": "m1" } },
                    { "type": "Join", "payload": { "right_query_id": "dim", "join_type": "left",
                        "left_on": ["a"], "right_on": ["x"] } },
                    { "type": "Join", "payload": { "right_query_id": "dim", "join_type": "left",
                        "left_on": ["zz"], "right_on": ["x"] } } ] },
                { "id": "dim", "name": "dim", "steps": [] } ],
        })).unwrap();
        let rows = join_map_bindings(&ws);
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].join_step_index, rows[0].map_id.as_str()), (1, "m1"));
        ws.queries[0].steps.remove(0);
        assert!(join_map_bindings(&ws).is_empty());
    }

    #[test]
    fn default_plan_commits_apply_and_is_idempotent() {
        let p = project(vec![join()], vec![map()]);
        let plan = resolve_apply_plan(&p.workspace.key_maps[0], &ctx("fact", 0), ApplySide::Left, None, Some(&p.workspace)).unwrap();
        assert_eq!(plan.output_column_left, "sku");
        let (p1, r1) = apply_plan_onto_project(&p, &plan);
        assert!(r1.is_ok(), "{r1:?}");
        let steps = &p1.workspace.queries[0].steps;
        assert!(matches!(steps[0], TransformationStep::ApplyKeyMap { .. }), "Apply spliced before Join");
        assert!(matches!(steps[1], TransformationStep::Join { .. }));
        // Second commit with the Join now shifted: same Apply updated in place (no duplicate step).
        let (p2, r2) = apply_plan_onto_project(&p1, &plan);
        assert!(r2.is_ok());
        assert_eq!(p2.workspace.queries[0].steps.len(), 2);
    }

    #[test]
    fn stale_revision_refuses_without_mutation() {
        let p = project(vec![join()], vec![map()]);
        let plan = resolve_apply_plan(&p.workspace.key_maps[0], &ctx("fact", 0), ApplySide::Left, None, Some(&p.workspace)).unwrap();
        let mut moved = p.clone();
        moved.workspace.key_maps[0].entries.push(KeyMapEntry::pair("c", "d"));
        let (out, r) = apply_plan_onto_project(&moved, &plan);
        assert!(matches!(r, ApplyCommitResult::Stale { .. }));
        assert_eq!(out, moved);
        let (_, missing) = apply_plan_onto_project(&project(vec![join()], vec![]), &plan);
        assert!(matches!(missing, ApplyCommitResult::Stale { .. }));
    }

    #[test]
    fn join_changed_is_join_gone_and_rewrite_requires_frozen_identity() {
        let p = project(vec![join()], vec![map()]);
        let mut c = ctx("fact", 0);
        c.join_type = JoinType::Inner;
        let plan = resolve_apply_plan(&p.workspace.key_maps[0], &c, ApplySide::Left, None, Some(&p.workspace)).unwrap();
        let (out, r) = apply_plan_onto_project(&p, &plan);
        assert!(matches!(r, ApplyCommitResult::JoinGone { .. }));
        assert_eq!(out, p);
    }

    #[test]
    fn choice_validation_refuses_empty_unknown_and_duplicate_bindings() {
        let m = map();
        let c = ctx("fact", 0);
        let choice = |bindings: Vec<(&str, &str)>| ApplyUserChoice {
            side: ApplySide::Left,
            bindings: bindings
                .into_iter()
                .map(|(m, d)| ApplyKeyMapOutputBinding { map_column: m.into(), destination_column: d.into() })
                .collect(),
            join_rewrite: None,
        };
        let err = |ch: ApplyUserChoice| resolve_apply_plan(&m, &c, ApplySide::Left, Some(&ch), None).unwrap_err();
        assert!(err(choice(vec![])).contains("no output bindings"));
        assert!(err(choice(vec![("zzz", "x")])).contains("unknown map output"));
        let mut two = KeyMapDef::new("m2", "m2");
        two.output_columns = vec!["a".into(), "b".into()];
        let dup = choice(vec![("a", "x"), ("b", "X")]);
        assert!(resolve_apply_plan(&two, &c, ApplySide::Left, Some(&dup), None).unwrap_err().contains("duplicate destination"));
        let mut bad_rewrite = choice(vec![("to", "sku")]);
        bad_rewrite.join_rewrite = Some(JoinRewrite { left_on: vec!["a".into()], right_on: vec![] });
        assert!(err(bad_rewrite).contains("aligned"));
        let mut dup_cols = KeyMapDef::new("m3", "m3");
        dup_cols.output_columns = vec!["From".into()];
        assert!(resolve_apply_plan(&dup_cols, &c, ApplySide::Left, None, None).unwrap_err().contains("duplicate map column"));
    }

    #[test]
    fn join_rewrite_replaces_only_the_frozen_join() {
        let p = project(vec![join()], vec![map()]);
        let mut c = ctx("fact", 0);
        c.join_rewrite = None;
        let choice = ApplyUserChoice {
            side: ApplySide::Left,
            bindings: vec![ApplyKeyMapOutputBinding { map_column: "to".into(), destination_column: "sku_to".into() }],
            join_rewrite: Some(JoinRewrite { left_on: vec!["sku_to".into()], right_on: vec!["item".into()] }),
        };
        let plan = resolve_apply_plan(&p.workspace.key_maps[0], &c, ApplySide::Left, Some(&choice), Some(&p.workspace)).unwrap();
        let (out, r) = apply_plan_onto_project(&p, &plan);
        assert!(r.is_ok(), "{r:?}");
        let TransformationStep::Join { left_on, .. } = &out.workspace.queries[0].steps[1] else { panic!() };
        assert_eq!(left_on, &vec!["sku_to".to_string()]);
    }

    #[test]
    fn find_binding_traces_renames_and_does_not_fall_back() {
        let apply = TransformationStep::ApplyKeyMap {
            columns: vec!["sku0".into()],
            output_bindings: vec![],
            as_of_column: None,
            map_id: "m1".into(),
            entries: vec![],
        };
        let rename = TransformationStep::RenameColumn { from: "sku0".into(), to: "sku".into() };
        let p = project(vec![apply.clone(), rename, join()], vec![map()]);
        let probe = ctx("fact", 2).probe();
        assert_eq!(find_apply_key_map_id_for_join(&p.workspace, &probe).as_deref(), Some("m1"));
        let unrelated = project(vec![apply, join()], vec![map()]);
        assert_eq!(find_apply_key_map_id_for_join(&unrelated.workspace, &ctx("fact", 1).probe()), None);
    }

    #[test]
    fn find_apply_traces_rename_chains_before_join() {
        // Apply(sku0) → Rename(sku0→sku1) → Rename(sku1→sku) → Join(left_on=sku)
        let apply = TransformationStep::ApplyKeyMap {
            columns: vec!["sku0".into()],
            output_bindings: vec![],
            as_of_column: None,
            map_id: "m_chain".into(),
            entries: vec![],
        };
        let r1 = TransformationStep::RenameColumn {
            from: "sku0".into(),
            to: "sku1".into(),
        };
        let r2 = TransformationStep::RenameColumn {
            from: "sku1".into(),
            to: "sku".into(),
        };
        let mut m = map();
        m.id = "m_chain".into();
        let p = project(vec![apply, r1, r2, join()], vec![m]);
        let probe = ctx("fact", 3).probe();
        assert_eq!(
            find_apply_key_map_id_for_join(&p.workspace, &probe).as_deref(),
            Some("m_chain")
        );
    }

    #[test]
    fn upsert_syncs_snapshots_and_source_maps_drop_row_bodies() {
        let apply = TransformationStep::ApplyKeyMap {
            columns: vec!["sku".into()], output_bindings: vec![], as_of_column: None, map_id: "m1".into(), entries: vec![],
        };
        let p = project(vec![apply], vec![map()]);
        let next = upsert_key_map_into_project(&p, &map());
        let TransformationStep::ApplyKeyMap { entries, .. } = &next.workspace.queries[0].steps[0] else { panic!() };
        assert_eq!(entries.len(), 1);
        let mut src = map();
        src.storage = KeyMapStorage::Source { source: "s".into(), table: "t".into(), connection_id: None, db_schema: None };
        let next = upsert_key_map_into_project(&p, &src);
        assert!(next.workspace.key_maps[0].entries.is_empty());
        let (gone, removed) = delete_key_map_from_project(&p, "m1");
        assert_eq!(removed, 1);
        assert!(gone.workspace.key_maps.is_empty() && gone.workspace.queries[0].steps.is_empty());
    }

    #[test]
    fn query_backed_revision_tracks_the_query_definition() {
        let mut qm = KeyMapDef::new("qm", "qm");
        qm.storage = KeyMapStorage::Query { query_id: "dim".into() };
        let p = project(vec![], vec![qm.clone()]);
        let before = key_map_revision_fingerprint(&qm, Some(&p.workspace));
        let mut moved = p.clone();
        moved.workspace.queries[1].steps.push(TransformationStep::Limit { n: 1 });
        assert_ne!(before, key_map_revision_fingerprint(&qm, Some(&moved.workspace)));
        assert_eq!(before, key_map_revision_fingerprint(&qm, Some(&p.workspace)));
    }

    #[test]
    fn right_side_plan_binds_outputs_on_the_dim_query() {
        let p = project(vec![join()], vec![map()]);
        let plan = resolve_apply_plan(
            &p.workspace.key_maps[0],
            &ctx("fact", 0),
            ApplySide::Right,
            None,
            Some(&p.workspace),
        )
        .unwrap();
        assert!(plan.output_bindings_left.as_ref().map(|b| b.is_empty()).unwrap_or(true));
        assert!(
            plan.output_bindings_right.as_ref().is_some_and(|b| !b.is_empty())
                || !plan.output_column_right.is_empty()
        );
        let (out, r) = apply_plan_onto_project(&p, &plan);
        assert!(r.is_ok(), "{r:?}");
        // Right Apply lands on the dim query, not the host Join query.
        let dim = out.workspace.queries.iter().find(|q| q.id == "dim").unwrap();
        assert!(
            dim.steps.iter().any(|s| matches!(
                s,
                TransformationStep::ApplyKeyMap { map_id, .. } if target_key(map_id) == "m1"
            )),
            "expected ApplyKeyMap on dim: {:?}",
            dim.steps
        );
        let fact = out.workspace.queries.iter().find(|q| q.id == "fact").unwrap();
        assert!(
            !fact.steps.iter().any(|s| matches!(s, TransformationStep::ApplyKeyMap { .. })),
            "host must not receive a right-side Apply"
        );
    }

    #[test]
    fn multi_key_rewrite_keeps_untouched_keys_and_only_targeted_join() {
        let steps = vec![
            TransformationStep::Join {
                right_query_id: "dim".into(),
                join_type: JoinType::Left,
                left_on: vec!["sku".into(), "day".into()],
                right_on: vec!["item".into(), "d".into()],
            },
            TransformationStep::Join {
                right_query_id: "dim".into(),
                join_type: JoinType::Left,
                left_on: vec!["other".into()],
                right_on: vec!["item".into()],
            },
        ];
        let p = project(steps, vec![map()]);
        let mut c = ctx("fact", 0);
        c.left_on = vec!["sku".into(), "day".into()];
        c.right_on = vec!["item".into(), "d".into()];
        let choice = ApplyUserChoice {
            side: ApplySide::Left,
            bindings: vec![ApplyKeyMapOutputBinding {
                map_column: "to".into(),
                destination_column: "sku_to".into(),
            }],
            join_rewrite: Some(JoinRewrite {
                left_on: vec!["sku_to".into(), "day".into()],
                right_on: vec!["item".into(), "d".into()],
            }),
        };
        let plan = resolve_apply_plan(
            &p.workspace.key_maps[0],
            &c,
            ApplySide::Left,
            Some(&choice),
            Some(&p.workspace),
        )
        .unwrap();
        let (out, r) = apply_plan_onto_project(&p, &plan);
        assert!(r.is_ok(), "{r:?}");
        let fact = &out.workspace.queries[0].steps;
        // Apply + two Joins (first rewritten, second untouched).
        let TransformationStep::Join { left_on, .. } = &fact[1] else { panic!("{:?}", fact) };
        assert_eq!(left_on, &vec!["sku_to".to_string(), "day".to_string()]);
        let TransformationStep::Join { left_on: second, .. } = &fact[2] else { panic!("{:?}", fact) };
        assert_eq!(second, &vec!["other".to_string()]);
    }

    #[test]
    fn stale_when_entry_value_or_whitespace_changes_at_same_row_count() {
        let p = project(vec![join()], vec![map()]);
        let plan = resolve_apply_plan(
            &p.workspace.key_maps[0],
            &ctx("fact", 0),
            ApplySide::Left,
            None,
            Some(&p.workspace),
        )
        .unwrap();

        let mut value_changed = p.clone();
        value_changed.workspace.key_maps[0].entries[0] = KeyMapEntry::pair("a", "CHANGED");
        let (out, r) = apply_plan_onto_project(&value_changed, &plan);
        assert!(matches!(r, ApplyCommitResult::Stale { .. }));
        assert_eq!(out, value_changed);

        let mut whitespace = p.clone();
        whitespace.workspace.key_maps[0].entries[0] = KeyMapEntry::pair("a", " b ");
        let (out2, r2) = apply_plan_onto_project(&whitespace, &plan);
        assert!(matches!(r2, ApplyCommitResult::Stale { .. }));
        assert_eq!(out2, whitespace);
    }
}
