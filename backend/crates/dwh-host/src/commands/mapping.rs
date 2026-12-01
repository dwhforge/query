//! Mapping domain Host commands (ADR-0056 Phase D; ADR-0049/0050/0051 tuple Mapping,
//! ADR-0038 Apply, ADR-0034 create).
//!
//! Domain semantics live in `dwh_pipeline::{mapping_apply, mapping_create}` and
//! `dwh_engine::mapping_tuple_plan`. These handlers are transport only: decode a typed op,
//! call the pure domain entry, encode a typed response. All three commands are pure document
//! computation — they MUST NOT take the DuckDB lock and never persist (the Application layer
//! accepts a returned project by compare-and-swap, exactly like `query_edit`).
//!
//! A domain *refusal* is a normal `refused` response with a message (never a transport error).

use crate::error::{HostError, RpcError};
use serde_json::Value;
use dwh_engine::{
    confirm_frozen_check_remap, plan_batch_tuple_mapping, plan_tuple_mapping, resolve_tuple_mapping,
    ConfirmRemapPlan, MatchingMergeItem, OpenTabDraft, TupleMappingPlan, TupleMappingResolution,
    TupleMappingSelection,
};
use dwh_pipeline::{
    collect_input_revisions, commit_confirm_remap, create_mapping_check, key_map_revision, record_check_run,
    upsert_allow_decision, CheckRunDraft, ConfirmRemapCommit, ConfirmRemapCommitResult, FrozenRemapPreview,
    KeyMapEntry, MappingCheck, NewCheckInput, NewCheckResult, RecordedCheckRun,
    apply_mapping_create_onto_project, apply_plan_onto_project, assert_live_schema_matches_plan,
    build_mapping_create_plan, delete_key_map_from_project, find_apply_key_map_id_for_join, join_map_bindings, make_schema_evidence, JoinMapBinding,
    resolve_apply_plan, resolve_join_step, upsert_key_map_into_project, ApplyCommitResult, ApplyPlan, ApplySide,
    ApplyUserChoice, JoinBindingProbe, KeyMapDef, KeyMapJoinCtx, MappingCreateApplyResult, MappingCreateDraft,
    MappingCreatePlan, Project, SchemaEvidence, Workspace,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

// ---------------------------------------------------------------------------
// mapping_tuple_plan — full-tuple plan / resolve (db-free, workspace only)
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(tag = "op", rename_all = "camelCase")]
#[ts(tag = "op", rename_all = "camelCase")]
pub enum MappingTuplePlanOp {
    /// Compatible Mapping + relation shape for a Join (read-only baseline).
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Resolve { probe: JoinBindingProbe, strict: bool },
    /// Private, all-or-nothing preparation. `batch=false` is the single-row Suggest Right path
    /// (first selection only, never authorizes replacement).
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Plan {
        ctx: KeyMapJoinCtx,
        selections: Vec<TupleMappingSelection>,
        batch: bool,
        /// Rust merge decisions to consume (batch only). `None` = no Matching authorization.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        authorized: Option<Vec<MatchingMergeItem>>,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct MappingTuplePlanArgs {
    pub workspace: Workspace,
    pub op: MappingTuplePlanOp,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(tag = "kind", rename_all = "camelCase")]
pub enum MappingTuplePlanResponse {
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Resolution { resolution: TupleMappingResolution },
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Plan { plan: TupleMappingPlan },
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Refused { message: String },
}

pub fn tuple_plan(a: MappingTuplePlanArgs) -> Result<MappingTuplePlanResponse, RpcError> {
    let out = match a.op {
        MappingTuplePlanOp::Resolve { probe, strict } => match resolve_tuple_mapping(&a.workspace, &probe, strict) {
            Ok(resolution) => MappingTuplePlanResponse::Resolution { resolution },
            // Domain refusals stay as typed response outcomes (not transport errors).
            Err(e) => MappingTuplePlanResponse::Refused {
                message: e.message().to_string(),
            },
        },
        MappingTuplePlanOp::Plan { ctx, selections, batch, authorized } => {
            let planned = if batch {
                plan_batch_tuple_mapping(&a.workspace, &ctx, &selections, authorized.as_deref())
            } else {
                match selections.as_slice() {
                    [one] => plan_tuple_mapping(&a.workspace, &ctx, one),
                    _ => Err(dwh_pipeline::DomainError::validation(
                        "Suggest Right plans exactly one complete tuple.",
                    )),
                }
            };
            match planned {
                Ok(plan) => MappingTuplePlanResponse::Plan { plan },
                Err(e) => MappingTuplePlanResponse::Refused {
                    message: e.message().to_string(),
                },
            }
        }
    };
    Ok(out)
}

// ---------------------------------------------------------------------------
// mapping_apply_plan — Apply resolve / commit / atomic Mapping+Apply / document ops
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(tag = "op", rename_all = "camelCase")]
#[ts(tag = "op", rename_all = "camelCase")]
pub enum MappingApplyOp {
    /// Resolve the user's choice + Join context into a plan (no mutation).
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Resolve {
        map: KeyMapDef,
        ctx: KeyMapJoinCtx,
        side: ApplySide,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        choice: Option<ApplyUserChoice>,
    },
    /// Fold a previously resolved plan into the project (revision + Join gates).
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Commit { plan: ApplyPlan },
    /// Atomic Mapping + Apply: upsert `map`, resolve against the result, fold. A refusal at any
    /// stage leaves the caller's project untouched except the (already-published) Mapping upsert,
    /// which is returned on `refused` for the scalar path that keeps rows.
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    ApplyMap {
        map: KeyMapDef,
        ctx: KeyMapJoinCtx,
        side: ApplySide,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        choice: Option<ApplyUserChoice>,
    },
    /// Upsert a Mapping and refresh every ApplyKeyMap snapshot of it.
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Upsert { map: KeyMapDef },
    /// Remove a Mapping and every ApplyKeyMap step that references it.
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Delete { map_id: String },
    /// Mapping already wired to a Join key (read-only).
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    JoinBinding { probe: JoinBindingProbe },
    /// Every Join with a wired Mapping (sync readers filter this by map id).
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    JoinBindings {},
    /// Current index of the Join described by `ctx` (it may shift after an Apply insert).
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    JoinStep { ctx: KeyMapJoinCtx },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct MappingApplyArgs {
    pub project: Project,
    pub op: MappingApplyOp,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(tag = "kind", rename_all = "camelCase")]
pub enum MappingApplyResponse {
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Plan { plan: ApplyPlan },
    /// `project` equals the request project unless `result.status == "ok"`.
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Committed { project: Project, result: ApplyCommitResult },
    /// Atomic Mapping + Apply outcome. On a non-`ok` result `project` is the Mapping-upserted
    /// project WITHOUT the graph fold (callers that publish all-or-nothing discard it).
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Applied { project: Project, plan: ApplyPlan, result: ApplyCommitResult },
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Project { project: Project },
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Deleted {
        project: Project,
        #[ts(type = "number")]
        removed: usize,
    },
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    JoinBinding {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        map_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    JoinBindings { bindings: Vec<JoinMapBinding> },
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    JoinStep {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "number")]
        index: Option<usize>,
    },
    /// Domain refusal. `project` is set only when a Mapping upsert had already been folded.
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Refused {
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        project: Option<Project>,
    },
}

pub fn apply_plan(a: MappingApplyArgs) -> Result<MappingApplyResponse, RpcError> {
    let project = a.project;
    let out = match a.op {
        MappingApplyOp::Resolve { map, ctx, side, choice } => {
            match resolve_apply_plan(&map, &ctx, side, choice.as_ref(), Some(&project.workspace)) {
                Ok(plan) => MappingApplyResponse::Plan { plan },
                Err(message) => MappingApplyResponse::Refused { message, project: None },
            }
        }
        MappingApplyOp::Commit { plan } => {
            let (project, result) = apply_plan_onto_project(&project, &plan);
            MappingApplyResponse::Committed { project, result }
        }
        MappingApplyOp::ApplyMap { map, ctx, side, choice } => {
            let with_map = upsert_key_map_into_project(&project, &map);
            let live = with_map.workspace.key_maps.iter().find(|m| m.id == map.id).unwrap_or(&map);
            match resolve_apply_plan(live, &ctx, side, choice.as_ref(), Some(&with_map.workspace)) {
                Err(message) => MappingApplyResponse::Refused { message, project: Some(with_map) },
                Ok(plan) => {
                    let (folded, result) = apply_plan_onto_project(&with_map, &plan);
                    MappingApplyResponse::Applied { project: folded, plan, result }
                }
            }
        }
        MappingApplyOp::Upsert { map } => MappingApplyResponse::Project { project: upsert_key_map_into_project(&project, &map) },
        MappingApplyOp::Delete { map_id } => {
            let (project, removed) = delete_key_map_from_project(&project, &map_id);
            MappingApplyResponse::Deleted { project, removed }
        }
        MappingApplyOp::JoinBinding { probe } => MappingApplyResponse::JoinBinding {
            map_id: find_apply_key_map_id_for_join(&project.workspace, &probe),
        },
        MappingApplyOp::JoinBindings {} => MappingApplyResponse::JoinBindings { bindings: join_map_bindings(&project.workspace) },
        MappingApplyOp::JoinStep { ctx } => MappingApplyResponse::JoinStep { index: resolve_join_step(&project.workspace, &ctx) },
    };
    Ok(out)
}

// ---------------------------------------------------------------------------
// mapping_create_plan — wizard plan / live gate / commit
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(tag = "op", rename_all = "camelCase")]
#[ts(tag = "op", rename_all = "camelCase")]
pub enum MappingCreateOp {
    /// Bind observed columns to the live dependency basis (evidence for `plan` / `liveGate`).
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Evidence {
        query_id: String,
        output_columns: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        upstream_columns: Option<Vec<String>>,
    },
    /// Review plan from draft + observed evidence (no mutation).
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Plan { draft: MappingCreateDraft, schemas: Vec<SchemaEvidence> },
    /// Compare freshly described evidence to the plan (schema + basis drift gate).
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    LiveGate { plan: MappingCreatePlan, live: Vec<SchemaEvidence> },
    /// Fold the plan (patches + Mapping upsert), or leave the project untouched.
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Commit { op_id: String, plan: MappingCreatePlan },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct MappingCreateArgs {
    pub project: Project,
    pub op: MappingCreateOp,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(tag = "kind", rename_all = "camelCase")]
pub enum MappingCreateResponse {
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Evidence { evidence: SchemaEvidence },
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Plan { plan: MappingCreatePlan },
    /// Live gate passed.
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Confirmed {},
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Committed { project: Project, result: MappingCreateApplyResult },
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Refused { message: String },
}

pub fn create_plan(a: MappingCreateArgs) -> Result<MappingCreateResponse, RpcError> {
    let out = match a.op {
        MappingCreateOp::Evidence { query_id, output_columns, upstream_columns } => {
            match make_schema_evidence(&a.project.workspace, &query_id, output_columns, upstream_columns) {
                Ok(evidence) => MappingCreateResponse::Evidence { evidence },
                Err(message) => MappingCreateResponse::Refused { message },
            }
        }
        MappingCreateOp::Plan { draft, schemas } => match build_mapping_create_plan(&a.project, &draft, &schemas) {
            Ok(plan) => MappingCreateResponse::Plan { plan },
            Err(message) => MappingCreateResponse::Refused { message },
        },
        MappingCreateOp::LiveGate { plan, live } => match assert_live_schema_matches_plan(&plan, &live) {
            Ok(()) => MappingCreateResponse::Confirmed {},
            Err(message) => MappingCreateResponse::Refused { message },
        },
        MappingCreateOp::Commit { op_id, plan } => {
            let (project, result) = apply_mapping_create_onto_project(&a.project, &op_id, &plan);
            MappingCreateResponse::Committed { project, result }
        }
    };
    Ok(out)
}

// ---------------------------------------------------------------------------
// mapping_check_gate — MappingCheck authority gates (ADR-0027; db-free)
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(tag = "op", rename_all = "camelCase")]
#[ts(tag = "op", rename_all = "camelCase")]
pub enum MappingCheckOp {
    /// Rust-minted semantic revision of a Mapping in the current project.
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    MapRevision { map_id: String },
    /// Start a frozen remap preview: map + input revisions bound to the live document.
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Freeze { check: MappingCheck, now: String },
    /// Explicit map ↔ Join host ↔ attribute binding (refuses first-of-list guesses).
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    CreateCheck { input: NewCheckInput },
    /// Build + attribute + retain a CheckRun (Application supplies `runId` / `now`).
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    RecordRun { check: MappingCheck, draft: CheckRunDraft },
    /// Allow-difference decision (explanation mandatory).
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Allow { check: MappingCheck, group_key: String, explanation: String, now: String },
    /// Compute the confirmable remap (revision / inputs / draft isolation / baseline gates).
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Confirm {
        frozen: FrozenRemapPreview,
        /// Checks visible to the gate (must contain `frozen.checkId`).
        checks: Vec<MappingCheck>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        prior_entries: Option<Vec<KeyMapEntry>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        open_tab: Option<OpenTabDraft>,
    },
    /// Fold a confirmed remap only while project identity, binding, and revision still match.
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    CommitConfirm { intent: ConfirmRemapCommit },
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct MappingCheckGateArgs {
    pub project: Project,
    pub op: MappingCheckOp,
}

#[derive(Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(tag = "kind", rename_all = "camelCase")]
pub enum MappingCheckGateResponse {
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Revision { revision: String },
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Frozen { frozen: FrozenRemapPreview },
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    NewCheck { result: NewCheckResult },
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Recorded { recorded: RecordedCheckRun },
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Allowed { check: MappingCheck },
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Confirmable { plan: ConfirmRemapPlan },
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Committed { project: Project, result: ConfirmRemapCommitResult },
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Refused { message: String },
}

pub fn check_gate(a: MappingCheckGateArgs) -> Result<MappingCheckGateResponse, RpcError> {
    let project = a.project;
    let ws = &project.workspace;
    let out = match a.op {
        MappingCheckOp::MapRevision { map_id } => MappingCheckGateResponse::Revision {
            revision: key_map_revision(ws.key_maps.iter().find(|m| m.id == map_id), Some(ws)),
        },
        MappingCheckOp::Freeze { check, now } => match ws.key_maps.iter().find(|m| m.id == check.map_id) {
            Some(map) => MappingCheckGateResponse::Frozen {
                frozen: FrozenRemapPreview {
                    check_id: check.id.clone(),
                    map_id: map.id.clone(),
                    expected_map_revision: key_map_revision(Some(map), Some(ws)),
                    expected_input_revisions: collect_input_revisions(ws, &check),
                    changes: vec![],
                    previewed_at: now,
                },
            },
            None => MappingCheckGateResponse::Refused { message: format!("Mapping “{}” not found.", check.map_id) },
        },
        MappingCheckOp::CreateCheck { input } => MappingCheckGateResponse::NewCheck { result: create_mapping_check(&project, &input) },
        MappingCheckOp::RecordRun { check, draft } => {
            MappingCheckGateResponse::Recorded { recorded: record_check_run(&project, &check, &draft) }
        }
        MappingCheckOp::Allow { check, group_key, explanation, now } => {
            match upsert_allow_decision(&check, &group_key, &explanation, &now) {
                Ok(check) => MappingCheckGateResponse::Allowed { check },
                Err(message) => MappingCheckGateResponse::Refused { message },
            }
        }
        MappingCheckOp::Confirm { frozen, checks, prior_entries, open_tab } => {
            match confirm_frozen_check_remap(&frozen, ws, &checks, prior_entries.as_deref(), open_tab.as_ref()) {
                Ok(plan) => MappingCheckGateResponse::Confirmable { plan },
                Err(message) => MappingCheckGateResponse::Refused { message },
            }
        }
        MappingCheckOp::CommitConfirm { intent } => {
            let (project, result) = commit_confirm_remap(&project, &intent);
            MappingCheckGateResponse::Committed { project, result }
        }
    };
    Ok(out)
}

fn wire_value<A: serde::de::DeserializeOwned, R: Serialize>(
    f: fn(A) -> Result<R, RpcError>,
    args: Value,
) -> Result<Value, RpcError> {
    let a = serde_json::from_value(args)
        .map_err(|e| RpcError::from(HostError::validation(e.to_string())))?;
    serde_json::to_value(f(a)?).map_err(|e| RpcError::internal(e.to_string(), "mapping_serialize"))
}

/// Value-in / Value-out adapters for legacy `api.rs` dispatch arms.
pub fn handle_tuple_plan(args: Value) -> Result<Value, RpcError> {
    wire_value(tuple_plan, args)
}
pub fn handle_apply_plan(args: Value) -> Result<Value, RpcError> {
    wire_value(apply_plan, args)
}
pub fn handle_create_plan(args: Value) -> Result<Value, RpcError> {
    wire_value(create_plan, args)
}
pub fn handle_check_gate(args: Value) -> Result<Value, RpcError> {
    wire_value(check_gate, args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn project() -> Value {
        json!({
            "format_version": 6, "id": "p", "name": "P", "project_uid": "u",
            "workspace": { "focus_query_id": "fact", "key_maps": [], "queries": [
                { "id": "fact", "name": "fact", "steps": [
                    { "type": "Join", "payload": { "right_query_id": "dim", "join_type": "left",
                        "left_on": ["a"], "right_on": ["x"] } } ] },
                { "id": "dim", "name": "dim", "steps": [] },
            ] },
        })
    }

    fn ctx() -> Value {
        json!({ "hostQueryId": "fact", "joinStepIndex": 0, "rightQueryId": "dim",
                "leftOn": ["a"], "rightOn": ["x"], "joinType": "left" })
    }

    #[test]
    fn tuple_plan_then_atomic_apply_round_trips_over_the_wire() {
        let ws = project()["workspace"].clone();
        let plan = handle_tuple_plan(json!({
            "workspace": ws,
            "op": { "op": "plan", "ctx": ctx(), "batch": true, "selections": [
                { "leftOn": ["a"], "rightOn": ["x"], "fromParts": ["1"], "outputValues": ["9"] } ] },
        }))
        .unwrap();
        assert_eq!(plan["kind"], "plan");
        let map = plan["plan"]["map"].clone();
        let join_ctx = plan["plan"]["joinCtx"].clone();
        let applied = handle_apply_plan(json!({
            "project": project(),
            "op": { "op": "applyMap", "map": map, "ctx": join_ctx, "side": "left",
                    "choice": { "side": "left", "bindings": join_ctx["outputBindingsLeft"] } },
        }))
        .unwrap();
        assert_eq!(applied["kind"], "applied", "{applied}");
        assert_eq!(applied["result"]["status"], "ok");
        let steps = &applied["project"]["workspace"]["queries"][0]["steps"];
        assert_eq!(steps[0]["type"], "ApplyKeyMap");
        assert_eq!(applied["project"]["workspace"]["key_maps"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn domain_refusals_are_responses_and_bad_wire_is_validation() {
        let ws = project()["workspace"].clone();
        let refused = handle_tuple_plan(json!({
            "workspace": ws,
            "op": { "op": "plan", "ctx": ctx(), "batch": true, "selections": [] },
        }))
        .unwrap();
        assert_eq!(refused["kind"], "refused");
        match handle_tuple_plan(json!({ "workspace": ws, "op": { "op": "nope" } })) {
            Err(e) => assert!(matches!(e.detail(), HostError::Validation { .. })),
            Ok(_) => panic!("unknown op must fail"),
        }
        let gone = handle_apply_plan(json!({
            "project": project(),
            "op": { "op": "joinStep", "ctx": { "hostQueryId": "fact", "joinStepIndex": 0, "rightQueryId": "dim",
                    "leftOn": ["zz"], "rightOn": ["x"], "joinType": "left" } },
        }))
        .unwrap();
        assert_eq!(gone["kind"], "joinStep");
        assert!(gone.get("index").is_none());
    }

    #[test]
    fn create_commit_refuses_stale_project_without_mutation() {
        let evidence = |q: &str| {
            handle_create_plan(json!({
                "project": project(),
                "op": { "op": "evidence", "queryId": q, "outputColumns": ["a", "b"] },
            }))
            .unwrap()["evidence"]
                .clone()
        };
        let plan = handle_create_plan(json!({
            "project": project(),
            "op": { "op": "plan",
                    "draft": { "name": "m", "sourceQueryId": "fact", "sourceColumns": ["a"],
                               "targetQueryId": "dim", "targetColumn": "b", "restoreColumnsByQuery": {} },
                    "schemas": [evidence("fact"), evidence("dim")] },
        }))
        .unwrap();
        assert_eq!(plan["kind"], "plan", "{plan}");
        let mut other = project();
        other["id"] = json!("other");
        let stale = handle_create_plan(json!({
            "project": other, "op": { "op": "commit", "opId": "o1", "plan": plan["plan"] },
        }))
        .unwrap();
        assert_eq!(stale["result"]["status"], "stale");
        assert_eq!(stale["project"]["workspace"]["key_maps"].as_array().unwrap().len(), 0);
        let ok = handle_create_plan(json!({
            "project": project(), "op": { "op": "commit", "opId": "o1", "plan": plan["plan"] },
        }))
        .unwrap();
        assert_eq!(ok["result"]["status"], "applied");
        assert_eq!(ok["project"]["workspace"]["key_maps"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn check_gate_freeze_confirm_commit_round_trip() {
        let mut p = project();
        p["workspace"]["key_maps"] = json!([{ "id": "m", "name": "M", "entries": [
            { "from_parts": ["a"], "output_values": ["1"] } ] }]);
        let check = json!({ "id": "c", "name": "c", "map_id": "m", "input_refs": ["dim"],
            "group_attributes": [], "cohort_predicate": "", "projection": { "kind": "lab_v1" }, "allow_decisions": [] });
        let frozen = handle_check_gate(json!({ "project": p, "op": { "op": "freeze", "check": check, "now": "t" } })).unwrap();
        assert_eq!(frozen["kind"], "frozen");
        assert!(frozen["frozen"]["expected_map_revision"].as_str().unwrap().starts_with("v3:map:m"));
        let mut f = frozen["frozen"].clone();
        f["changes"] = json!([{ "from": "a", "to": "9" }]);
        let plan = handle_check_gate(json!({ "project": p, "op": { "op": "confirm", "frozen": f, "checks": [check] } })).unwrap();
        assert_eq!(plan["kind"], "confirmable", "{plan}");
        let next = plan["plan"]["nextMap"].clone();
        let intent = json!({ "opId": "o", "nextMap": next, "projectIdAtStart": "p",
            "bindingAtStart": "seed", "expectedMapRevision": f["expected_map_revision"] });
        let done = handle_check_gate(json!({ "project": p, "op": { "op": "commitConfirm", "intent": intent } })).unwrap();
        assert_eq!(done["result"]["status"], "applied", "{done}");
        assert_eq!(done["project"]["workspace"]["key_maps"][0]["entries"][0]["output_values"][0], "9");
        let gone = handle_check_gate(json!({ "project": p, "op": { "op": "allow", "check": check,
            "groupKey": "g", "explanation": " ", "now": "t" } })).unwrap();
        assert_eq!(gone["kind"], "refused");
    }
}
