//! Matching host gates (ADR-0044). Renderer sends ids + revisions; host validates.

use crate::error::{HostError, RpcError};
use dwh_engine::{
    accept_draft_decision, commit_blocked_reason, gate_commit_write_policy, matching_retrieve,
    matching_persist_plan_fingerprint, merge_items_to_dirty_delta, MatchingConfirmMode,
    plan_bulk_confirm, validate_llm_intake, DatasetMatchingRun, KeyMapDirtyDelta, LlmIntakeRequest,
    MatchingCandidate, MatchingCandidateObservation, MatchingCheckpointPlan, MatchingDecision,
    MatchingDecisionKind, MatchingMapRowSnapshot, MatchingMergeItem, MatchingPlan, MatchingProposal,
    MatchingRetrieveRequest, MatchingValidateError, MaterializedDecision,
    LLM_CANDIDATES_PER_KEY, LLM_RETRIES_PER_REQUEST, LOCAL_TARGET_UNIVERSE_ROWS,
    MASS_RUN_UNIQUE_KEYS, MAX_LLM_CALLS_PER_RUN, PARALLEL_LLM_REQUESTS, RETRIEVAL_SHORTLIST_PER_KEY,
    TRIAL_UNIQUE_KEYS,
};
use dwh_pipeline::{PgImportRegistry, Workspace};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use ts_rs::TS;

/// Narrow live JOIN RPC. All execution context is typed, like join_fuzzy.
#[derive(Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatchingAcquireJoinArgs {
    pub workspace: dwh_pipeline::Workspace,
    #[serde(default)]
    pub connections: Vec<dwh_pipeline::ConnectionDef>,
    #[serde(default)]
    pub sources: Vec<dwh_pipeline::SourceDef>,
    #[serde(default)]
    #[ts(optional)]
    pub project_file: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub project_uid: Option<String>,
    #[serde(default)]
    pub references: Vec<dwh_pipeline::ProjectReference>,
    #[serde(default)]
    pub connection_bindings: Vec<dwh_pipeline::ConnectionBinding>,
    #[serde(default)]
    #[ts(optional)]
    pub execution_engine: Option<dwh_pipeline::WarehouseDialect>,
    pub query_id: String,
    #[ts(type = "number")]
    pub join_index: usize,
    pub session_id: String,
    /// Client may echo a prior Host-minted run for verify/lookup; ignored on acquire.
    #[serde(default)]
    #[ts(optional)]
    pub run_id: Option<String>,
    /// Echo of Host-minted evidence revision for verify/lookup; ignored on acquire.
    #[serde(default)]
    #[ts(optional, type = "number")]
    pub evidence_revision: Option<u64>,
    pub plan: MatchingPlan,
    pub mode: dwh_engine::MatchingRunMode,
    pub scope: dwh_engine::MatchingJoinScope,
    #[serde(default)]
    #[ts(optional)]
    pub source_parts: Option<Vec<String>>,
    #[serde(default)]
    pub allow_expand: bool,
    #[serde(default = "live_llm_budget")]
    pub llm_budget_remaining: u32,
    #[serde(default)]
    #[ts(optional)]
    pub verification: Option<MatchingJoinVerification>,
    #[serde(default)]
    #[ts(optional)]
    pub lookup: Option<MatchingJoinLookup>,
}

fn live_llm_budget() -> u32 { MAX_LLM_CALLS_PER_RUN as u32 }

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatchingJoinSnapshot {
    pub session_id: String,
    pub run_id: String,
    #[ts(type = "number")]
    pub evidence_revision: u64,
    pub plan: MatchingPlan,
    pub acquisition: dwh_engine::MatchingJoinAcquisition,
    pub retrieval: dwh_engine::MatchingRetrieveResult,
}

#[derive(Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatchingJoinVerification {
    #[ts(type = "number")]
    pub expected_semantic_revision: u64,
    /// Host-minted run identity (required). Evidence is resolved from the process-local cache.
    pub run_id: String,
    #[ts(type = "number")]
    pub evidence_revision: u64,
    pub decisions: Vec<MatchingJoinVerifyDecision>,
}

#[derive(Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatchingJoinVerifyDecision {
    #[serde(default)]
    #[ts(optional)]
    pub manual_lookup: Option<MatchingLookupPage>,
    pub candidate_id: String,
    pub source_parts: Vec<String>,
    pub output_values: Vec<String>,
    pub run_id: String,
    #[ts(type = "number")]
    pub evidence_revision: u64,
}

pub fn matching_acquire_join(
    db: &dwh_engine::DbSession, args: &MatchingAcquireJoinArgs,
    workspace: &dwh_pipeline::Workspace, sources: &[dwh_pipeline::SourceDef],
    run_id: &str, evidence_revision: u64,
) -> Result<MatchingJoinSnapshot, RpcError> {
    if args.session_id.trim().is_empty()
        || !run_id.starts_with(&format!("{}:", args.session_id))
        || run_id.len() <= args.session_id.len() + 1
        || evidence_revision == 0
    {
        return Err(HostError::validation("Invalid live session/run/evidence identity").into());
    }
    let acquisition = dwh_engine::acquire_matching_join(db, workspace, &args.connections, sources,
        &args.query_id, args.join_index, &args.plan, args.mode, args.scope, args.source_parts.as_deref())?;
    let retrieval = matching_retrieve(MatchingRetrieveRequest {
        session_id: args.session_id.clone(), plan: args.plan.clone(), mode: args.mode,
        source_rows: acquisition.source_rows.clone(), target_rows: acquisition.retrieval_targets(),
        llm_budget_remaining: args.llm_budget_remaining, allow_expand: args.allow_expand,
        evidence_revision,
    }).map_err(|e| RpcError::from(HostError::validation(e)))?;
    Ok(MatchingJoinSnapshot {
        session_id: args.session_id.clone(),
        run_id: run_id.to_string(),
        evidence_revision,
        plan: args.plan.clone(),
        acquisition,
        retrieval,
    })
}

/// Freshness check against an expected snapshot (client-sent or cache-resolved).
/// Reacquisition validates current selected evidence — cache membership alone is insufficient.
pub fn matching_verify_join_candidates(
    fresh: MatchingJoinSnapshot,
    expected: &MatchingJoinSnapshot,
    verification: MatchingJoinVerification,
) -> Result<MatchingJoinVerified, RpcError> {
    let stale = || RpcError::from(HostError::validation("Stale, forged or changed Advanced evidence; refresh and review again"));
    if verification.decisions.is_empty() { return Err(stale()); }
    validate_join_snapshot(&fresh, expected, verification.expected_semantic_revision)?;
    let mut seen = HashSet::new();
    let mut materialized = Vec::new();
    for decision in verification.decisions {
        let source = fresh.acquisition.source_rows.iter().find(|r| r.map_key == decision.source_parts).ok_or_else(stale)?;
        let candidate = fresh.retrieval.candidates.iter().find(|c| c.candidate_id == decision.candidate_id).ok_or_else(stale)?;
        let target = fresh.acquisition.target_rows.iter().find(|r| r.target_id == candidate.target_id).ok_or_else(stale)?;
        let proposal = fresh.retrieval.proposals.iter().find(|p| p.map_key == source.map_key).ok_or_else(stale)?;
        let scored = if let Some(page) = &decision.manual_lookup {
            matching_lookup_page(&fresh, &decision.source_parts, page)?
                .candidates.iter().any(|c| c.candidate_id == decision.candidate_id)
        } else {
            fresh.retrieval.candidate_scores_by_proposal.get(&proposal.proposal_id)
                .map_or(false, |scores| scores.iter().any(|s| s.candidate_id == candidate.candidate_id))
        };
        // Host evidence owns materializable outputs — client-claimed output_values are not SoT.
        if !scored
            || decision.run_id != fresh.run_id || decision.evidence_revision != fresh.evidence_revision
            || !seen.insert(source.map_key.clone())
            || source.map_key.iter().chain(target.output_values.iter()).any(|s| s.trim().is_empty()) {
            return Err(stale());
        }
        materialized.push(MatchingJoinMaterialized {
            source_parts: source.map_key.clone(),
            output_values: target.output_values.clone(),
            candidate_id: candidate.candidate_id.clone(),
        });
    }
    Ok(MatchingJoinVerified {
        session_id: fresh.session_id,
        run_id: fresh.run_id,
        evidence_revision: fresh.evidence_revision,
        materialized,
    })
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatchingLookupPage {
    pub text: String,
    #[ts(type = "number")]
    pub offset: usize,
}

#[derive(Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatchingJoinLookup {
    /// Host-minted run identity (required). Evidence is resolved from the process-local cache.
    pub run_id: String,
    #[ts(type = "number")]
    pub evidence_revision: u64,
    pub source_parts: Vec<String>,
    pub page: MatchingLookupPage,
}

/// Register LLM/lookup expansion targets from Host-held run acquisition evidence.
/// Never invents materializable outputs — unknown target ids are refused.
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatchingRegisterRunCandidatesArgs {
    #[serde(default)]
    #[ts(optional)]
    pub project_uid: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub project_file: Option<String>,
    pub session_id: String,
    pub run_id: String,
    #[ts(type = "number")]
    pub evidence_revision: u64,
    pub plan: MatchingPlan,
    pub target_ids: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingRegisterRunCandidatesResult {
    pub candidates: Vec<MatchingCandidate>,
    pub observations: Vec<MatchingCandidateObservation>,
    pub refused_target_ids: Vec<String>,
}

/// Resolve target identities from the process-local run cache into registered candidates.
pub fn matching_register_run_candidates(
    cache: &mut crate::matching_run_cache::MatchingRunCache,
    args: MatchingRegisterRunCandidatesArgs,
) -> Result<MatchingRegisterRunCandidatesResult, RpcError> {
    use crate::matching_run_cache::MatchingRunCache;
    let pk = MatchingRunCache::project_key(args.project_uid.as_deref(), args.project_file.as_deref());
    let snap = cache
        .get(
            &pk,
            &args.session_id,
            &args.run_id,
            args.evidence_revision,
            Some(args.plan.semantic_revision),
        )
        .map_err(|e| RpcError::from(e.into_host_error()))?;
    let mut candidates = Vec::new();
    let mut observations = Vec::new();
    let mut refused = Vec::new();
    let mut seen = HashSet::new();
    for tid in &args.target_ids {
        let tid = tid.trim();
        if tid.is_empty() || !seen.insert(tid.to_string()) {
            continue;
        }
        let Some(row) = snap.acquisition.target_rows.iter().find(|t| t.target_id == tid) else {
            refused.push(tid.to_string());
            continue;
        };
        if row.output_values.len() != args.plan.outputs.len()
            || row.output_values.iter().any(|v| v.trim().is_empty())
        {
            refused.push(tid.to_string());
            continue;
        }
        let candidate_id = format!("cand:run:{}:{}", args.run_id, tid);
        candidates.push(MatchingCandidate {
            candidate_id: candidate_id.clone(),
            session_id: args.session_id.clone(),
            target_id: tid.to_string(),
            output_values: row.output_values.clone(),
            evidence_revision: args.evidence_revision,
        });
        observations.push(MatchingCandidateObservation {
            candidate_id,
            target_id: tid.to_string(),
            fields: row
                .fields
                .iter()
                .map(|(k, v)| (k.clone(), Some(v.clone())))
                .collect(),
            identity_parts: Some(row.identity_values.clone()),
            occurrences: Some(row.occurrences),
            score: None,
        });
    }
    Ok(MatchingRegisterRunCandidatesResult {
        candidates,
        observations,
        refused_target_ids: refused,
    })
}

/// Evict Matching run-cache entries (tab close / project close / cancel).
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatchingRunCacheEvictArgs {
    #[serde(default)]
    #[ts(optional)]
    pub project_uid: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub project_file: Option<String>,
    /// When set with project identity, evict only that Matching session's runs.
    #[serde(default)]
    #[ts(optional)]
    pub session_id: Option<String>,
    /// When true, bump install generation so in-flight acquire cannot install.
    #[serde(default)]
    pub cancel_in_flight: bool,
    /// Evict every run for the project (project close / replace).
    #[serde(default)]
    pub all_for_project: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingJoinMaterialized {
    pub source_parts: Vec<String>,
    pub output_values: Vec<String>,
    pub candidate_id: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingJoinVerified {
    pub session_id: String,
    pub run_id: String,
    #[ts(type = "number")]
    pub evidence_revision: u64,
    pub materialized: Vec<MatchingJoinMaterialized>,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingJoinLookupCandidate {
    pub candidate_id: String,
    pub target_id: String,
    pub output_values: Vec<String>,
    pub identity_parts: Vec<String>,
    #[ts(type = "Record<string, string>")]
    pub fields: std::collections::HashMap<String, String>,
    pub occurrences: u32,
    #[ts(type = "number | null")]
    pub score: Option<f64>,
    pub field_scores: Vec<Option<f64>>,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingJoinLookupResult {
    pub session_id: String,
    pub run_id: String,
    #[ts(type = "number")]
    pub evidence_revision: u64,
    pub source_parts: Vec<String>,
    pub page: MatchingLookupPage,
    #[ts(type = "number")]
    pub total: usize,
    #[ts(type = "number")]
    pub page_size: usize,
    #[ts(type = "number")]
    pub universe_count: usize,
    #[ts(type = "number")]
    pub universe_cap: usize,
    pub candidates: Vec<MatchingJoinLookupCandidate>,
}

fn validate_join_snapshot(fresh: &MatchingJoinSnapshot, expected: &MatchingJoinSnapshot, semantic_revision: u64) -> Result<(), RpcError> {
    let stale = || RpcError::from(HostError::validation("Stale, forged or changed Advanced evidence; refresh and review again"));
    let stable_metrics = |result: &dwh_engine::MatchingRetrieveResult| -> Result<Value, RpcError> {
        let mut metrics = serde_json::to_value(&result.metrics).map_err(|_| stale())?;
        metrics.as_object_mut().ok_or_else(stale)?.remove("durationMs");
        Ok(metrics)
    };
    // UI-only plan revisions do not change semantics.
    let mut expected_plan = expected.plan.clone();
    expected_plan.ui_revision = fresh.plan.ui_revision;
    if semantic_revision != fresh.plan.semantic_revision
        || expected_plan != fresh.plan || expected.session_id != fresh.session_id
        || expected.run_id != fresh.run_id || expected.evidence_revision != fresh.evidence_revision
        || serde_json::to_value(&expected.acquisition).map_err(|_| stale())? != serde_json::to_value(&fresh.acquisition).map_err(|_| stale())?
        || expected.retrieval.candidates != fresh.retrieval.candidates
        || expected.retrieval.proposals != fresh.retrieval.proposals
        || expected.retrieval.candidate_scores_by_proposal != fresh.retrieval.candidate_scores_by_proposal
        || expected.retrieval.llm_candidate_ids_by_proposal != fresh.retrieval.llm_candidate_ids_by_proposal
        || stable_metrics(&expected.retrieval)? != stable_metrics(&fresh.retrieval)? {
        return Err(stale());
    }
    Ok(())
}

fn matching_lookup_page(fresh: &MatchingJoinSnapshot, source_parts: &[String], page: &MatchingLookupPage) -> Result<MatchingJoinLookupResult, RpcError> {
    if page.text.chars().count() > 200 || page.offset > LOCAL_TARGET_UNIVERSE_ROWS || page.offset % 20 != 0 {
        return Err(HostError::validation("Lookup text/page exceeds bounded search limits").into());
    }
    let source = fresh.acquisition.source_rows.iter().find(|r| r.map_key == source_parts)
        .ok_or_else(|| HostError::validation("Unknown lookup source tuple"))?;
    let text = page.text.to_lowercase();
    let mut rows = Vec::new();
    for t in &fresh.acquisition.target_rows {
        if !t.fields.values().chain(t.identity_values.iter()).chain(t.output_values.iter()).any(|v| v.to_lowercase().contains(&text)) { continue; }
        let target = dwh_engine::MatchingTargetRow { target_id: t.target_id.clone(), fields: t.fields.clone(), output_values: t.output_values.clone() };
        let score = dwh_engine::matching_pair_evidence(&fresh.plan, source, &target)
            .map_err(|e| HostError::validation(e))?;
        if let Some(score) = score {
            rows.push(MatchingJoinLookupCandidate {
                candidate_id: score.candidate_id,
                target_id: t.target_id.clone(),
                output_values: t.output_values.clone(),
                identity_parts: t.identity_values.clone(),
                fields: t.fields.clone(),
                occurrences: t.occurrences,
                score: score.score,
                field_scores: score.field_scores,
            });
        }
    }
    rows.sort_by(|a, b| a.candidate_id.cmp(&b.candidate_id));
    let total = rows.len();
    let candidates: Vec<_> = rows.into_iter().skip(page.offset).take(20).collect();
    Ok(MatchingJoinLookupResult {
        session_id: fresh.session_id.clone(),
        run_id: fresh.run_id.clone(),
        evidence_revision: fresh.evidence_revision,
        source_parts: source_parts.to_vec(),
        page: page.clone(),
        total,
        page_size: 20,
        universe_count: fresh.acquisition.target_rows.len(),
        universe_cap: fresh.acquisition.target_row_cap,
        candidates,
    })
}

pub fn matching_lookup_join_candidates(
    fresh: MatchingJoinSnapshot,
    expected: &MatchingJoinSnapshot,
    lookup: MatchingJoinLookup,
) -> Result<MatchingJoinLookupResult, RpcError> {
    validate_join_snapshot(&fresh, expected, expected.plan.semantic_revision)?;
    matching_lookup_page(&fresh, &lookup.source_parts, &lookup.page)
}

pub fn matching_run_cache_evict(
    cache: &mut crate::matching_run_cache::MatchingRunCache,
    args: MatchingRunCacheEvictArgs,
) -> Result<Value, RpcError> {
    use crate::matching_run_cache::MatchingRunCache;
    let pk = MatchingRunCache::project_key(args.project_uid.as_deref(), args.project_file.as_deref());
    if args.all_for_project {
        cache.evict_project(&pk);
    } else if let Some(session_id) = args.session_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if args.cancel_in_flight {
            cache.cancel_acquire(&pk, session_id);
        }
        cache.evict_session(&pk, session_id);
    } else if args.cancel_in_flight {
        return Err(HostError::validation("cancel_in_flight requires sessionId").into());
    } else {
        return Err(HostError::validation("matching_run_cache_evict requires sessionId or allForProject").into());
    }
    Ok(serde_json::json!({
        "ok": true,
        "cachedRuns": cache.len(),
        "cachedBytes": cache.total_bytes(),
    }))
}

fn map_err(e: MatchingValidateError) -> RpcError {
    HostError::validation(format!("{}: {}", e.code(), e.message())).into()
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingCapsDto {
    pub trial_unique_keys: u32,
    pub mass_run_unique_keys: u32,
    pub retrieval_shortlist_per_key: u32,
    pub llm_candidates_per_key: u32,
    pub local_target_universe_rows: u32,
    pub parallel_llm_requests: u32,
    pub llm_retries_per_request: u32,
    pub max_llm_calls_per_run: u32,
}

pub fn matching_retrieve_cmd(args: MatchingRetrieveRequest) -> Result<Value, RpcError> {
    let out = matching_retrieve(args).map_err(|e| RpcError::from(HostError::validation(e)))?;
    serde_json::to_value(out).map_err(|e| RpcError::from(e.to_string()))
}

pub fn matching_caps() -> Result<Value, RpcError> {
    let dto = MatchingCapsDto {
        trial_unique_keys: TRIAL_UNIQUE_KEYS as u32,
        mass_run_unique_keys: MASS_RUN_UNIQUE_KEYS as u32,
        retrieval_shortlist_per_key: RETRIEVAL_SHORTLIST_PER_KEY as u32,
        llm_candidates_per_key: LLM_CANDIDATES_PER_KEY as u32,
        local_target_universe_rows: LOCAL_TARGET_UNIVERSE_ROWS as u32,
        parallel_llm_requests: PARALLEL_LLM_REQUESTS as u32,
        llm_retries_per_request: LLM_RETRIES_PER_REQUEST as u32,
        max_llm_calls_per_run: MAX_LLM_CALLS_PER_RUN as u32,
    };
    serde_json::to_value(dto).map_err(|e| RpcError::from(e.to_string()))
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingLlmIntakeArgs {
    pub session_id: String,
    pub plan: MatchingPlan,
    pub candidates: Vec<MatchingCandidate>,
    pub allowlist_target_ids: Vec<String>,
    pub request: LlmIntakeRequest,
}

pub fn matching_validate_llm_intake(args: MatchingLlmIntakeArgs) -> Result<Value, RpcError> {
    let reg: HashMap<_, _> = args
        .candidates
        .into_iter()
        .map(|c| (c.candidate_id.clone(), c))
        .collect();
    let allow: HashSet<_> = args.allowlist_target_ids.into_iter().collect();
    let cand = validate_llm_intake(
        &args.plan,
        &args.session_id,
        &reg,
        &allow,
        &args.request,
    )
    .map_err(map_err)?;
    serde_json::to_value(cand).map_err(|e| RpcError::from(e.to_string()))
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingDraftAcceptArgs {
    pub session_id: String,
    pub plan: MatchingPlan,
    pub proposals: Vec<MatchingProposal>,
    pub candidates: Vec<MatchingCandidate>,
    pub decision: MatchingDecision,
    /// Manual vs automatic/bulk confirmation eligibility (Phase 1b).
    pub confirm_mode: MatchingConfirmMode,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingDraftAcceptResult {
    pub accepted: bool,
    #[ts(optional)]
    pub materialized: Option<MaterializedDecision>,
}

pub fn matching_accept_draft(args: MatchingDraftAcceptArgs) -> Result<Value, RpcError> {
    let proposals: HashMap<_, _> = args
        .proposals
        .into_iter()
        .map(|p| (p.proposal_id.clone(), p))
        .collect();
    let reg: HashMap<_, _> = args
        .candidates
        .into_iter()
        .map(|c| (c.candidate_id.clone(), c))
        .collect();
    let mat = accept_draft_decision(
        &args.plan,
        &args.session_id,
        &proposals,
        &reg,
        &args.decision,
        args.confirm_mode,
    )
    .map_err(map_err)?;
    let dto = MatchingDraftAcceptResult {
        accepted: true,
        materialized: mat,
    };
    serde_json::to_value(dto).map_err(|e| RpcError::from(e.to_string()))
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingPlanCommitArgs {
    pub decisions: Vec<MaterializedDecision>,
    pub baseline: Vec<MatchingMapRowSnapshot>,
    pub live: Vec<MatchingMapRowSnapshot>,
    #[serde(default)]
    pub explicit_replace_keys: Vec<Vec<String>>,
    pub write_allowed: bool,
    #[serde(default)]
    #[ts(optional)]
    pub write_refusal_reason: Option<String>,
    /// Mapping output column names (arity must match materialized outputs).
    #[serde(default)]
    pub output_columns: Vec<String>,
}

/// Binds the exact decision set + dirty delta planned for Save (Phase 1b).
/// In-flight edits after this receipt must remain independent drafts.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingPersistPlanReceipt {
    pub fingerprint: String,
    #[ts(type = "number")]
    pub decision_count: u32,
    #[ts(type = "number")]
    pub upsert_count: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingPlanCommitResult {
    pub ok: bool,
    #[ts(optional)]
    pub blocked_reason: Option<String>,
    pub items: Vec<MatchingMergeItem>,
    /// Phase 1a dirty delta when `ok` — persist via `write_key_map` / dirty-delta only.
    #[serde(default)]
    #[ts(optional)]
    pub dirty_delta: Option<KeyMapDirtyDelta>,
    #[serde(default)]
    #[ts(optional)]
    pub persist_receipt: Option<MatchingPersistPlanReceipt>,
}

fn matching_default_page_size() -> u64 {
    50
}

/// Shared page / compare / history args for dataset Matching RPCs (ADR-0056 Z3).
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatchingDatasetPageArgs {
    pub run_id: String,
    #[serde(default)]
    #[ts(type = "number")]
    pub page: u64,
    #[serde(default = "matching_default_page_size")]
    #[ts(type = "number")]
    pub page_size: u64,
    #[serde(default)]
    #[ts(type = "number | null")]
    pub left_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub other_run_id: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub filter: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatchingProgressArgs {
    pub project_file: String,
    pub project_uid: String,
    pub slot: String,
    #[serde(default)]
    #[ts(optional)]
    pub label: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub run: Option<DatasetMatchingRun>,
    #[serde(default)]
    #[ts(optional)]
    pub plan: Option<MatchingCheckpointPlan>,
    #[serde(default)]
    pub finished: bool,
    #[serde(default)]
    #[ts(optional)]
    pub expected_revision: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatchingProgressListArgs {
    pub project_file: String,
    pub project_uid: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatchingPublishSourceArgs {
    pub run_id: String,
    pub workspace: Workspace,
    pub key_map_id: String,
    pub connection_string: String,
    #[serde(default)]
    #[ts(optional)]
    pub import_registry: Option<PgImportRegistry>,
    #[serde(default)]
    #[ts(type = "number | null")]
    pub max_batches: Option<u64>,
}

/// Draft decision identity for Host authorize (no client-materialized outputs).
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatchingAuthorizeDecision {
    pub proposal_id: String,
    pub kind: MatchingDecisionKind,
    #[serde(default)]
    #[ts(optional)]
    pub candidate_id: Option<String>,
    pub confirm_mode: MatchingConfirmMode,
    #[serde(default)]
    #[ts(optional)]
    pub manual_lookup: Option<MatchingLookupPage>,
}

/// Authorize JOIN Save against Host-cached run evidence; returns Host-materialized tuples + FinalDiff.
/// Does not persist Mapping — TS orchestrates Apply / KeyMap write afterwards.
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatchingAuthorizeJoinSaveArgs {
    #[serde(default)]
    #[ts(optional)]
    pub project_uid: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub project_file: Option<String>,
    pub session_id: String,
    pub run_id: String,
    #[ts(type = "number")]
    pub evidence_revision: u64,
    pub decisions: Vec<MatchingAuthorizeDecision>,
    /// Live map rows for FinalDiff planning only (not warehouse SoT / not evidence).
    #[serde(default)]
    pub map_live: Vec<MatchingMapRowSnapshot>,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingAuthorizeJoinSaveResult {
    pub session_id: String,
    pub run_id: String,
    #[ts(type = "number")]
    pub evidence_revision: u64,
    pub materialized: Vec<MatchingJoinMaterialized>,
    pub final_diff: Vec<dwh_engine::MatchingFinalDiffRow>,
    pub final_diff_summary: dwh_engine::MatchingFinalDiffSummary,
}

/// Auto-eligible proposal ids for the Host-cached Advanced run.
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatchingAutoEligibleArgs {
    #[serde(default)]
    #[ts(optional)]
    pub project_uid: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub project_file: Option<String>,
    pub session_id: String,
    pub run_id: String,
    #[ts(type = "number")]
    pub evidence_revision: u64,
    #[serde(default)]
    pub user_touched_proposal_ids: Vec<String>,
    #[serde(default = "default_score_cutoff")]
    pub score_cutoff: f64,
    #[serde(default = "default_ambiguity_gap")]
    pub gap_threshold: f64,
}

fn default_score_cutoff() -> f64 {
    dwh_engine::MATCHING_HIGH_CONFIDENCE_SCORE
}
fn default_ambiguity_gap() -> f64 {
    dwh_engine::MATCHING_AMBIGUITY_GAP
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingAutoEligibleResult {
    pub proposal_ids: Vec<String>,
}

pub fn matching_auto_eligible(
    cache: &mut crate::matching_run_cache::MatchingRunCache,
    args: MatchingAutoEligibleArgs,
) -> Result<MatchingAutoEligibleResult, RpcError> {
    use crate::matching_run_cache::MatchingRunCache;
    let pk = MatchingRunCache::project_key(args.project_uid.as_deref(), args.project_file.as_deref());
    let snap = cache
        .get(&pk, &args.session_id, &args.run_id, args.evidence_revision, None)
        .map_err(|e| RpcError::from(e.into_host_error()))?;
    let touched: HashSet<_> = args.user_touched_proposal_ids.into_iter().collect();
    let ids = dwh_engine::advanced_auto_eligible_proposal_ids(
        &snap.retrieval,
        args.score_cutoff,
        args.gap_threshold,
        &touched,
    );
    Ok(MatchingAutoEligibleResult { proposal_ids: ids })
}

pub fn matching_authorize_join_save(
    cache: &mut crate::matching_run_cache::MatchingRunCache,
    args: MatchingAuthorizeJoinSaveArgs,
) -> Result<MatchingAuthorizeJoinSaveResult, RpcError> {
    use crate::matching_run_cache::MatchingRunCache;
    use dwh_engine::{
        authorize_decisions_against_evidence, build_final_diff, map_key_token, summarize_final_diff,
        unresolved_from_proposals, MatchingDecision,
    };
    if args.decisions.is_empty() {
        return Err(HostError::validation("Authorize requires at least one decision").into());
    }
    let pk = MatchingRunCache::project_key(args.project_uid.as_deref(), args.project_file.as_deref());
    let snap = cache
        .get(&pk, &args.session_id, &args.run_id, args.evidence_revision, None)
        .map_err(|e| RpcError::from(e.into_host_error()))?;
    let proposals: HashMap<_, _> = snap
        .retrieval
        .proposals
        .iter()
        .cloned()
        .map(|p| (p.proposal_id.clone(), p))
        .collect();
    let registry: HashMap<_, _> = snap
        .retrieval
        .candidates
        .iter()
        .cloned()
        .map(|c| (c.candidate_id.clone(), c))
        .collect();
    let mut drafts = Vec::new();
    let mut manual_lookups: HashMap<String, MatchingLookupPage> = HashMap::new();
    for d in &args.decisions {
        let proposal = proposals
            .get(&d.proposal_id)
            .ok_or_else(|| HostError::validation("unknown_proposal: authorize"))?;
        if let Some(page) = &d.manual_lookup {
            // Ensure lookup candidate is admissible against Host evidence before accept.
            let page_result = matching_lookup_page(&snap, &proposal.map_key, page)?;
            let cid = d.candidate_id.as_deref().ok_or_else(|| {
                HostError::validation("manual_lookup requires candidateId")
            })?;
            if !page_result.candidates.iter().any(|c| c.candidate_id == cid) {
                return Err(HostError::validation(
                    "manual_lookup candidate not in Host page",
                )
                .into());
            }
            manual_lookups.insert(d.proposal_id.clone(), page.clone());
        }
        drafts.push((
            MatchingDecision {
                map_key: proposal.map_key.clone(),
                kind: d.kind.clone(),
                candidate_id: d.candidate_id.clone(),
                proposal_id: d.proposal_id.clone(),
                expected_semantic_revision: snap.plan.semantic_revision,
            },
            d.confirm_mode,
        ));
    }
    let authorized = authorize_decisions_against_evidence(
        &snap.plan,
        &args.session_id,
        &proposals,
        &registry,
        &drafts,
    )
    .map_err(map_err)?;
    if authorized.is_empty() {
        return Err(HostError::validation("No confirmable decisions after Host authorize").into());
    }
    let decided: HashSet<_> = authorized.iter().map(|m| map_key_token(&m.map_key)).collect();
    let unresolved = unresolved_from_proposals(&snap.retrieval.proposals, &decided);
    let final_diff = build_final_diff(&authorized, &unresolved, &args.map_live);
    let final_diff_summary = summarize_final_diff(&final_diff);
    let materialized = authorized
        .into_iter()
        .map(|m| MatchingJoinMaterialized {
            source_parts: m.map_key,
            output_values: m.output_values,
            candidate_id: m.candidate_id,
        })
        .collect();
    let _ = manual_lookups;
    Ok(MatchingAuthorizeJoinSaveResult {
        session_id: args.session_id,
        run_id: args.run_id,
        evidence_revision: args.evidence_revision,
        materialized,
        final_diff,
        final_diff_summary,
    })
}

/// Plan a Matching commit: merge classify + write-policy gate + Phase 1a dirty delta.
/// On conflict/stale/needs-replace in the set → ok=false, no implied partial Save.
/// Persistence receipt binds the exact decision set and delta; Saved only after KeyMap write.
/// JOIN Apply paths use matching_authorize_join_save instead of dirty-delta.
pub fn matching_plan_commit(args: MatchingPlanCommitArgs) -> Result<Value, RpcError> {
    gate_commit_write_policy(args.write_allowed, args.write_refusal_reason.as_deref())
        .map_err(map_err)?;
    let baseline: HashMap<_, _> = args
        .baseline
        .into_iter()
        .map(|r| (r.key_token(), r))
        .collect();
    let live: HashMap<_, _> = args.live.into_iter().map(|r| (r.key_token(), r)).collect();
    let explicit: HashSet<_> = args
        .explicit_replace_keys
        .into_iter()
        .map(|k| dwh_engine::map_key_token(&k))
        .collect();
    let items = plan_bulk_confirm(&args.decisions, &baseline, &live, &explicit);
    let blocked = commit_blocked_reason(&items).map(|s| s.to_string());
    let (dirty_delta, persist_receipt) = if blocked.is_none() && !args.output_columns.is_empty() {
        match merge_items_to_dirty_delta(&items, &args.output_columns, &live) {
            Ok(delta) => {
                let fingerprint = matching_persist_plan_fingerprint(&args.decisions, &delta);
                let receipt = MatchingPersistPlanReceipt {
                    fingerprint,
                    decision_count: args.decisions.len() as u32,
                    upsert_count: delta.upserts.len() as u32,
                };
                (Some(delta), Some(receipt))
            }
            Err(reason) => {
                return Ok(serde_json::to_value(MatchingPlanCommitResult {
                    ok: false,
                    blocked_reason: Some(reason.to_string()),
                    items,
                    dirty_delta: None,
                    persist_receipt: None,
                }).map_err(|e| RpcError::from(e.to_string()))?);
            }
        }
    } else {
        (None, None)
    };
    let dto = MatchingPlanCommitResult {
        ok: blocked.is_none(),
        blocked_reason: blocked,
        items,
        dirty_delta,
        persist_receipt,
    };
    serde_json::to_value(dto).map_err(|e| RpcError::from(e.to_string()))
}

#[cfg(test)]
mod forged_host_tests {
    use super::*;
    use dwh_engine::{
        MatchingAmbiguityPolicy, MatchingDecisionKind, MatchingFieldRole, MatchingPlanComparison,
        MatchingProposalState, MatchingProvenance, MatchingScopeKind,
    };

    fn plan() -> MatchingPlan {
        MatchingPlan {
            source_ref: "Client".into(),
            target_ref: "A".into(),
            map_key_fields: vec!["provider".into(), "region".into()],
            target_identity_fields: vec!["id".into()],
            comparisons: vec![MatchingPlanComparison {
                source_field: "provider".into(),
                target_field: "name".into(),
                role: MatchingFieldRole::SoftSignal,
            }],
            normalization: vec![],
            outputs: vec!["id".into()],
            ambiguity: MatchingAmbiguityPolicy::LeaveForManual,
            scope: MatchingScopeKind::Selected,
            semantic_revision: 1,
            ui_revision: 0,
        }
    }

    #[test]
    fn host_rejects_unknown_target() {
        let err = matching_validate_llm_intake(MatchingLlmIntakeArgs {
            session_id: "s1".into(),
            plan: plan(),
            candidates: vec![MatchingCandidate {
                candidate_id: "c1".into(),
                session_id: "s1".into(),
                target_id: "1".into(),
                output_values: vec!["1".into()],
                evidence_revision: 1,
            }],
            allowlist_target_ids: vec!["1".into()],
            request: LlmIntakeRequest {
                session_id: "s1".into(),
                semantic_plan_revision: 1,
                map_key: vec!["a1".into(), "Eurpope".into()],
                target_id: "999".into(),
                claimed_output_values: vec![],
            },
        })
        .expect_err("unknown target");
        assert!(err.message().contains("target_not_in_allowlist"), "{}", err.message());
    }

    #[test]
    fn host_rejects_other_session_on_draft() {
        let err = matching_accept_draft(MatchingDraftAcceptArgs {
            session_id: "s1".into(),
            plan: plan(),
            proposals: vec![MatchingProposal {
                proposal_id: "p1".into(),
                session_id: "s1".into(),
                map_key: vec!["a1".into(), "Europe".into()],
                affected_source_rows: 1,
                proposed_candidate_id: Some("c1".into()),
                alternative_candidate_ids: vec![],
                state: MatchingProposalState::Proposed,
                provenance: MatchingProvenance::Llm,
                semantic_plan_revision: 1,
                evidence_revision: 1,
                search_incomplete: false,
            }],
            candidates: vec![MatchingCandidate {
                candidate_id: "c1".into(),
                session_id: "other".into(),
                target_id: "1".into(),
                output_values: vec!["1".into()],
                evidence_revision: 1,
            }],
            decision: MatchingDecision {
                map_key: vec!["a1".into(), "Europe".into()],
                kind: MatchingDecisionKind::ConfirmProposed,
                candidate_id: Some("c1".into()),
                proposal_id: "p1".into(),
                expected_semantic_revision: 1,
            },
            confirm_mode: MatchingConfirmMode::Manual,
        })
        .expect_err("session");
        assert!(
            err.message().contains("candidate_session_mismatch"),
            "{}",
            err.message()
        );
    }

    #[test]
    fn host_rejects_readonly_commit() {
        let err = matching_plan_commit(MatchingPlanCommitArgs {
            decisions: vec![],
            baseline: vec![],
            live: vec![],
            explicit_replace_keys: vec![],
            write_allowed: false,
            write_refusal_reason: Some("import write-back is not allowed".into()),
            output_columns: vec![],
        })
        .expect_err("ro");
        assert!(err.message().contains("write_policy_refused"), "{}", err.message());
    }

    #[test]
    fn host_commit_stops_on_stale_without_partial_ok() {
        let live = MatchingMapRowSnapshot {
            from_parts: vec!["k".into()],
            output_values: vec!["concurrent".into()],
        };
        let baseline = MatchingMapRowSnapshot {
            from_parts: vec!["k".into()],
            output_values: vec!["1".into()],
        };
        let out = matching_plan_commit(MatchingPlanCommitArgs {
            decisions: vec![MaterializedDecision {
                map_key: vec!["k".into()],
                candidate_id: "c".into(),
                target_id: "2".into(),
                output_values: vec!["2".into()],
                proposal_id: "p".into(),
                affected_source_rows: 1,
            }],
            baseline: vec![baseline],
            live: vec![live],
            explicit_replace_keys: vec![],
            write_allowed: true,
            write_refusal_reason: None,
            output_columns: vec!["id".into()],
        })
        .expect("rpc ok");
        assert_eq!(out["ok"], false);
        assert_eq!(out["blockedReason"], "stale_baseline");
        assert!(out.get("dirtyDelta").map(|v| v.is_null()).unwrap_or(true));
    }

    #[test]
    fn host_commit_emits_dirty_delta_and_persist_receipt() {
        let out = matching_plan_commit(MatchingPlanCommitArgs {
            decisions: vec![MaterializedDecision {
                map_key: vec!["k".into()],
                candidate_id: "c".into(),
                target_id: "1".into(),
                output_values: vec!["1".into()],
                proposal_id: "p".into(),
                affected_source_rows: 2,
            }],
            baseline: vec![],
            live: vec![],
            explicit_replace_keys: vec![],
            write_allowed: true,
            write_refusal_reason: None,
            output_columns: vec!["id".into()],
        })
        .expect("rpc ok");
        assert_eq!(out["ok"], true);
        assert_eq!(out["dirtyDelta"]["upserts"].as_array().unwrap().len(), 1);
        assert_eq!(out["persistReceipt"]["upsertCount"], 1);
        assert_eq!(out["persistReceipt"]["decisionCount"], 1);
        assert!(out["persistReceipt"]["fingerprint"].as_str().unwrap().len() == 16);
    }

    #[test]
    fn caps_rpc_exposes_shared_constants() {
        let v = matching_caps().unwrap();
        assert_eq!(v["massRunUniqueKeys"], 200);
        assert_eq!(v["retrievalShortlistPerKey"], 40);
        assert_eq!(v["llmCandidatesPerKey"], 10);
    }
}
