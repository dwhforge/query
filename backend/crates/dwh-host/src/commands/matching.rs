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
    /// Automatic requires stronger freshness (deterministic shortlist still present).
    /// Manual / lookup / expanded validate identities + hard constraints only.
    #[serde(default = "default_verify_confirm_mode")]
    pub confirm_mode: MatchingConfirmMode,
    pub candidate_id: String,
    pub source_parts: Vec<String>,
    pub output_values: Vec<String>,
    pub run_id: String,
    #[ts(type = "number")]
    pub evidence_revision: u64,
}

fn default_verify_confirm_mode() -> MatchingConfirmMode {
    MatchingConfirmMode::Manual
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
/// Reacquisition validates current warehouse acquisition — cache membership alone is insufficient.
/// Supplementary register/lookup mutations live on `expected` and are re-validated per decision.
pub fn matching_verify_join_candidates(
    fresh: MatchingJoinSnapshot,
    expected: &MatchingJoinSnapshot,
    verification: MatchingJoinVerification,
) -> Result<MatchingJoinVerified, RpcError> {
    let stale = || {
        RpcError::from(HostError::validation(
            "Stale, forged or changed Advanced evidence; refresh and review again",
        ))
    };
    if verification.decisions.is_empty() {
        return Err(stale());
    }
    validate_acquisition_freshness(&fresh, expected, verification.expected_semantic_revision)?;
    let mut seen = HashSet::new();
    let mut materialized = Vec::new();
    for decision in verification.decisions {
        if decision.run_id != fresh.run_id || decision.evidence_revision != fresh.evidence_revision {
            return Err(stale());
        }
        // Supplementary candidates are authoritative on the cached expected registry.
        let candidate = expected
            .retrieval
            .candidates
            .iter()
            .find(|c| c.candidate_id == decision.candidate_id)
            .ok_or_else(stale)?;
        let source = fresh
            .acquisition
            .source_rows
            .iter()
            .find(|r| r.map_key == decision.source_parts)
            .ok_or_else(stale)?;
        let target = fresh
            .acquisition
            .target_rows
            .iter()
            .find(|r| r.target_id == candidate.target_id)
            .ok_or_else(stale)?;
        if target.output_values != candidate.output_values
            || source.map_key.iter().chain(target.output_values.iter()).any(|s| s.trim().is_empty())
            || !seen.insert(source.map_key.clone())
        {
            return Err(stale());
        }
        let target_row = dwh_engine::MatchingTargetRow {
            target_id: target.target_id.clone(),
            fields: target.fields.clone(),
            output_values: target.output_values.clone(),
        };
        let pair = dwh_engine::matching_pair_evidence(&fresh.plan, source, &target_row)
            .map_err(|e| RpcError::from(HostError::validation(e)))?;
        if pair.is_none() {
            return Err(stale());
        }
        let confirm_mode = if decision.manual_lookup.is_some() {
            MatchingConfirmMode::Manual
        } else {
            decision.confirm_mode
        };
        match confirm_mode {
            MatchingConfirmMode::Automatic => {
                // Stronger freshness: deterministic shortlist must still present this target.
                let proposal = fresh
                    .retrieval
                    .proposals
                    .iter()
                    .find(|p| p.map_key == source.map_key)
                    .ok_or_else(stale)?;
                if !candidate_in_fresh_deterministic_shortlist(&fresh, proposal, candidate) {
                    return Err(stale());
                }
            }
            MatchingConfirmMode::Manual => {
                if let Some(page) = &decision.manual_lookup {
                    let page_result = matching_lookup_page(&fresh, &decision.source_parts, page)?;
                    let on_page = page_result.candidates.iter().any(|c| {
                        c.candidate_id == decision.candidate_id || c.target_id == candidate.target_id
                    });
                    if !on_page {
                        return Err(stale());
                    }
                }
                // Expanded / allowlist-installed: pair evidence + identities suffice.
            }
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

fn candidate_in_fresh_deterministic_shortlist(
    fresh: &MatchingJoinSnapshot,
    proposal: &MatchingProposal,
    candidate: &MatchingCandidate,
) -> bool {
    let det_id = format!("cand:{}", candidate.target_id);
    if let Some(scores) = fresh
        .retrieval
        .candidate_scores_by_proposal
        .get(&proposal.proposal_id)
    {
        if scores.iter().any(|s| {
            s.candidate_id == candidate.candidate_id || s.candidate_id == det_id
        }) {
            return true;
        }
    }
    if proposal.proposed_candidate_id.as_deref() == Some(candidate.candidate_id.as_str())
        || proposal.proposed_candidate_id.as_deref() == Some(det_id.as_str())
    {
        return true;
    }
    fresh
        .retrieval
        .candidates
        .iter()
        .any(|c| c.candidate_id == candidate.candidate_id || c.target_id == candidate.target_id)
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
/// Bind registered targets onto Host proposal allowlists (source-key eligibility).
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatchingRegisterBinding {
    pub proposal_id: String,
    pub target_ids: Vec<String>,
}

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
    /// When set, install each target onto that proposal's allowlist after hard-constraint check.
    #[serde(default)]
    pub bindings: Vec<MatchingRegisterBinding>,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingRegisterRunCandidatesResult {
    pub candidates: Vec<MatchingCandidate>,
    pub observations: Vec<MatchingCandidateObservation>,
    pub refused_target_ids: Vec<String>,
    /// Host evidence generation after install (bumped when registry changes).
    #[ts(type = "number")]
    pub evidence_revision: u64,
}

/// Resolve target identities from the process-local run cache into registered candidates
/// and install them into the authoritative cached registry (+ optional proposal allowlists).
pub fn matching_register_run_candidates(
    cache: &mut crate::matching_run_cache::MatchingRunCache,
    args: MatchingRegisterRunCandidatesArgs,
) -> Result<MatchingRegisterRunCandidatesResult, RpcError> {
    use crate::matching_run_cache::MatchingRunCache;
    use dwh_engine::{matching_pair_evidence, MatchingSourceRow, MatchingTargetRow};
    let pk = MatchingRunCache::project_key(args.project_uid.as_deref(), args.project_file.as_deref());
    let (candidates, observations, refused, new_evidence) = cache
        .with_snapshot_mut(
            &pk,
            &args.session_id,
            &args.run_id,
            args.evidence_revision,
            Some(args.plan.semantic_revision),
            |snap| -> Result<
                (
                    Vec<MatchingCandidate>,
                    Vec<MatchingCandidateObservation>,
                    Vec<String>,
                    u64,
                ),
                RpcError,
            > {
                let mut candidates = Vec::new();
                let mut observations = Vec::new();
                let mut refused = HashSet::new();
                let mut seen = HashSet::new();
                // Bump evidence when registry changes so subsequent authorize/verify bind to it.
                let next_evidence = snap.evidence_revision.saturating_add(1).max(args.evidence_revision + 1);
                let mut installed_by_target: HashMap<String, MatchingCandidate> = HashMap::new();
                for tid in &args.target_ids {
                    let tid = tid.trim();
                    if tid.is_empty() || !seen.insert(tid.to_string()) {
                        continue;
                    }
                    let Some(row) = snap.acquisition.target_rows.iter().find(|t| t.target_id == tid) else {
                        refused.insert(tid.to_string());
                        continue;
                    };
                    if row.output_values.len() != args.plan.outputs.len()
                        || row.output_values.iter().any(|v| v.trim().is_empty())
                    {
                        refused.insert(tid.to_string());
                        continue;
                    }
                    let candidate_id = format!("cand:run:{}:{}", args.run_id, tid);
                    let cand = MatchingCandidate {
                        candidate_id: candidate_id.clone(),
                        session_id: args.session_id.clone(),
                        target_id: tid.to_string(),
                        output_values: row.output_values.clone(),
                        evidence_revision: next_evidence,
                    };
                    snap.retrieval.candidates.retain(|c| c.candidate_id != candidate_id);
                    snap.retrieval.candidates.push(cand.clone());
                    observations.push(MatchingCandidateObservation {
                        candidate_id: candidate_id.clone(),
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
                    installed_by_target.insert(tid.to_string(), cand.clone());
                    candidates.push(cand);
                }
                for binding in &args.bindings {
                    let Some(proposal_idx) = snap
                        .retrieval
                        .proposals
                        .iter()
                        .position(|p| p.proposal_id == binding.proposal_id)
                    else {
                        continue;
                    };
                    let map_key = snap.retrieval.proposals[proposal_idx].map_key.clone();
                    let Some(src_row) = snap
                        .acquisition
                        .source_rows
                        .iter()
                        .find(|r| r.map_key == map_key)
                    else {
                        for tid in &binding.target_ids {
                            refused.insert(tid.trim().to_string());
                        }
                        continue;
                    };
                    let src = MatchingSourceRow {
                        map_key: src_row.map_key.clone(),
                        fields: src_row.fields.clone(),
                        affected_source_rows: src_row.affected_source_rows,
                    };
                    for tid in &binding.target_ids {
                        let tid = tid.trim();
                        if tid.is_empty() {
                            continue;
                        }
                        let Some(cand) = installed_by_target.get(tid).cloned().or_else(|| {
                            snap.retrieval
                                .candidates
                                .iter()
                                .find(|c| c.target_id == tid)
                                .cloned()
                        }) else {
                            refused.insert(tid.to_string());
                            continue;
                        };
                        let Some(trow) = snap.acquisition.target_rows.iter().find(|t| t.target_id == tid) else {
                            refused.insert(tid.to_string());
                            continue;
                        };
                        let target = MatchingTargetRow {
                            target_id: trow.target_id.clone(),
                            fields: trow.fields.clone(),
                            output_values: trow.output_values.clone(),
                        };
                        match matching_pair_evidence(&args.plan, &src, &target) {
                            Ok(Some(_)) => {
                                let proposal = &mut snap.retrieval.proposals[proposal_idx];
                                if proposal.proposed_candidate_id.as_deref() != Some(cand.candidate_id.as_str())
                                    && !proposal.alternative_candidate_ids.contains(&cand.candidate_id)
                                {
                                    proposal.alternative_candidate_ids.push(cand.candidate_id.clone());
                                }
                            }
                            _ => {
                                refused.insert(tid.to_string());
                            }
                        }
                    }
                }
                if !candidates.is_empty() || !args.bindings.is_empty() {
                    snap.evidence_revision = next_evidence;
                    for c in &mut snap.retrieval.candidates {
                        c.evidence_revision = next_evidence;
                    }
                    for p in &mut snap.retrieval.proposals {
                        p.evidence_revision = next_evidence;
                    }
                    for c in &mut candidates {
                        c.evidence_revision = next_evidence;
                    }
                }
                Ok((
                    candidates,
                    observations,
                    refused.into_iter().filter(|s| !s.is_empty()).collect(),
                    snap.evidence_revision,
                ))
            },
        )
        .map_err(|e| RpcError::from(e.into_host_error()))??;
    Ok(MatchingRegisterRunCandidatesResult {
        candidates,
        observations,
        refused_target_ids: refused,
        evidence_revision: new_evidence,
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

/// Source-data freshness: plan + acquisition must match. Supplementary retrieval
/// registries (register / manual lookup installs) are intentionally excluded —
/// they are re-validated per decision against fresh identities and hard constraints.
fn validate_acquisition_freshness(
    fresh: &MatchingJoinSnapshot,
    expected: &MatchingJoinSnapshot,
    semantic_revision: u64,
) -> Result<(), RpcError> {
    let stale = || {
        RpcError::from(HostError::validation(
            "Stale, forged or changed Advanced evidence; refresh and review again",
        ))
    };
    let mut expected_plan = expected.plan.clone();
    expected_plan.ui_revision = fresh.plan.ui_revision;
    if semantic_revision != fresh.plan.semantic_revision
        || expected_plan != fresh.plan
        || expected.session_id != fresh.session_id
        || expected.run_id != fresh.run_id
        || expected.evidence_revision != fresh.evidence_revision
        || serde_json::to_value(&expected.acquisition).map_err(|_| stale())?
            != serde_json::to_value(&fresh.acquisition).map_err(|_| stale())?
    {
        return Err(stale());
    }
    Ok(())
}

/// Lookup path: acquisition freshness only (cache may hold supplementary candidates).
fn validate_join_snapshot(
    fresh: &MatchingJoinSnapshot,
    expected: &MatchingJoinSnapshot,
    semantic_revision: u64,
) -> Result<(), RpcError> {
    validate_acquisition_freshness(fresh, expected, semantic_revision)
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
    /// Prepare-time map snapshot for merge stale detection.
    #[serde(default)]
    pub map_baseline: Vec<MatchingMapRowSnapshot>,
    /// Live map rows for merge classify + FinalDiff (not warehouse SoT / not evidence).
    #[serde(default)]
    pub map_live: Vec<MatchingMapRowSnapshot>,
    /// Keys the user explicitly agreed to overwrite (NeedsExplicitReplace → Replace).
    #[serde(default)]
    pub explicit_replace_keys: Vec<Vec<String>>,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingAuthorizeJoinSaveResult {
    pub ok: bool,
    #[serde(default)]
    #[ts(optional)]
    pub blocked_reason: Option<String>,
    pub session_id: String,
    pub run_id: String,
    #[ts(type = "number")]
    pub evidence_revision: u64,
    /// Saveable materialized tuples when `ok` (Add / Replace / AlreadyMatches filtered to Apply set).
    pub materialized: Vec<MatchingJoinMaterialized>,
    pub merge_items: Vec<MatchingMergeItem>,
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
        authorize_decisions_against_evidence, build_final_diff, bulk_saveable, commit_blocked_reason,
        map_key_token, plan_bulk_confirm, summarize_final_diff, unresolved_from_proposals,
        MatchingDecision,
    };
    if args.decisions.is_empty() {
        return Err(HostError::validation("Authorize requires at least one decision").into());
    }
    let pk = MatchingRunCache::project_key(args.project_uid.as_deref(), args.project_file.as_deref());
    // Mutate cache when manual lookup admits a candidate into the proposal allowlist.
    let (authorized, proposals_for_diff) = cache
        .with_snapshot_mut(
            &pk,
            &args.session_id,
            &args.run_id,
            args.evidence_revision,
            None,
            |snap| -> Result<(Vec<MaterializedDecision>, Vec<MatchingProposal>), RpcError> {
                let mut proposals: HashMap<_, _> = snap
                    .retrieval
                    .proposals
                    .iter()
                    .cloned()
                    .map(|p| (p.proposal_id.clone(), p))
                    .collect();
                let mut registry: HashMap<_, _> = snap
                    .retrieval
                    .candidates
                    .iter()
                    .cloned()
                    .map(|c| (c.candidate_id.clone(), c))
                    .collect();
                let mut drafts = Vec::new();
                for d in &args.decisions {
                    let proposal = proposals
                        .get(&d.proposal_id)
                        .ok_or_else(|| HostError::validation("unknown_proposal: authorize"))?
                        .clone();
                    if let Some(page) = &d.manual_lookup {
                        if d.confirm_mode != MatchingConfirmMode::Manual {
                            return Err(HostError::validation(
                                "manual_lookup requires confirmMode=manual",
                            )
                            .into());
                        }
                        let page_result = matching_lookup_page(snap, &proposal.map_key, page)?;
                        let cid = d.candidate_id.as_deref().ok_or_else(|| {
                            HostError::validation("manual_lookup requires candidateId")
                        })?;
                        let Some(lookup_cand) =
                            page_result.candidates.iter().find(|c| c.candidate_id == cid)
                        else {
                            return Err(HostError::validation(
                                "manual_lookup candidate not in Host page",
                            )
                            .into());
                        };
                        // Install into authoritative registry + proposal allowlist (not page check alone).
                        let cand = MatchingCandidate {
                            candidate_id: lookup_cand.candidate_id.clone(),
                            session_id: args.session_id.clone(),
                            target_id: lookup_cand.target_id.clone(),
                            output_values: lookup_cand.output_values.clone(),
                            evidence_revision: snap.evidence_revision,
                        };
                        snap.retrieval
                            .candidates
                            .retain(|c| c.candidate_id != cand.candidate_id);
                        snap.retrieval.candidates.push(cand.clone());
                        registry.insert(cand.candidate_id.clone(), cand);
                        if let Some(p) = snap
                            .retrieval
                            .proposals
                            .iter_mut()
                            .find(|p| p.proposal_id == d.proposal_id)
                        {
                            if p.proposed_candidate_id.as_deref() != Some(cid)
                                && !p.alternative_candidate_ids.iter().any(|a| a == cid)
                            {
                                p.alternative_candidate_ids.push(cid.to_string());
                            }
                            proposals.insert(p.proposal_id.clone(), p.clone());
                        }
                    }
                    let proposal = proposals
                        .get(&d.proposal_id)
                        .ok_or_else(|| HostError::validation("unknown_proposal: authorize"))?;
                    drafts.push((
                        MatchingDecision {
                            map_key: proposal.map_key.clone(),
                            kind: d.kind,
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
                    return Err(HostError::validation(
                        "No confirmable decisions after Host authorize",
                    )
                    .into());
                }
                Ok((authorized, snap.retrieval.proposals.clone()))
            },
        )
        .map_err(|e| RpcError::from(e.into_host_error()))??;

    let baseline: HashMap<_, _> = args
        .map_baseline
        .iter()
        .cloned()
        .map(|r| (r.key_token(), r))
        .collect();
    let live: HashMap<_, _> = args
        .map_live
        .iter()
        .cloned()
        .map(|r| (r.key_token(), r))
        .collect();
    let explicit: HashSet<_> = args
        .explicit_replace_keys
        .iter()
        .map(|k| map_key_token(k))
        .collect();
    let merge_items = plan_bulk_confirm(&authorized, &baseline, &live, &explicit);
    let blocked = commit_blocked_reason(&merge_items).map(|s| s.to_string());
    let decided: HashSet<_> = authorized.iter().map(|m| map_key_token(&m.map_key)).collect();
    let unresolved = unresolved_from_proposals(&proposals_for_diff, &decided);
    let final_diff = build_final_diff(&authorized, &unresolved, &args.map_live);
    let final_diff_summary = summarize_final_diff(&final_diff);
    let saveable_keys: HashSet<_> = bulk_saveable(&merge_items)
        .into_iter()
        .map(|i| map_key_token(&i.map_key))
        .collect();
    let materialized = if blocked.is_none() {
        authorized
            .into_iter()
            .filter(|m| saveable_keys.contains(&map_key_token(&m.map_key)))
            .map(|m| MatchingJoinMaterialized {
                source_parts: m.map_key,
                output_values: m.output_values,
                candidate_id: m.candidate_id,
            })
            .collect()
    } else {
        Vec::new()
    };
    Ok(MatchingAuthorizeJoinSaveResult {
        ok: blocked.is_none(),
        blocked_reason: blocked,
        session_id: args.session_id,
        run_id: args.run_id,
        evidence_revision: args.evidence_revision,
        materialized,
        merge_items,
        final_diff,
        final_diff_summary,
    })
}

/// Basic JOIN Save authorize: same eligibility matrix + merge classify against cached report.
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatchingAuthorizeBasicSaveArgs {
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
    #[serde(default = "default_score_cutoff")]
    pub score_cutoff: f64,
    pub decisions: Vec<MatchingAuthorizeDecision>,
    #[serde(default)]
    pub map_baseline: Vec<MatchingMapRowSnapshot>,
    #[serde(default)]
    pub map_live: Vec<MatchingMapRowSnapshot>,
    #[serde(default)]
    pub explicit_replace_keys: Vec<Vec<String>>,
}

/// Rebuild Basic Host proposals/candidates from a cached JoinTupleReport.
fn basic_evidence_from_report(
    report: &dwh_engine::JoinTupleReport,
    session_id: &str,
    run_id: &str,
    evidence_revision: u64,
    plan: &MatchingPlan,
    score_cutoff: f64,
) -> (
    HashMap<String, MatchingCandidate>,
    HashMap<String, MatchingProposal>,
) {
    use dwh_engine::{
        MatchingProposalState, MatchingProvenance, MATCHING_AMBIGUITY_GAP,
    };
    let mut registry: HashMap<String, MatchingCandidate> = HashMap::new();
    let mut proposals: HashMap<String, MatchingProposal> = HashMap::new();
    let mut seen_proposal_ids = HashSet::new();
    for (si, group) in report.sources.iter().enumerate() {
        let map_key: Vec<String> = group
            .source
            .parts
            .iter()
            .map(|p| p.clone().unwrap_or_default())
            .collect();
        let proposal_id = serde_json::to_string(&group.source.parts)
            .unwrap_or_else(|_| format!("basic:{si}"));
        if !seen_proposal_ids.insert(proposal_id.clone()) {
            continue;
        }
        let mut alts = Vec::new();
        let mut best_id = None;
        let mut best_score = -1.0_f64;
        let mut second_score: Option<f64> = None;
        let mut any_scored = false;
        let mut any_unknown = false;
        for c in &group.candidates {
            if c.right_index >= report.right_universe.len() {
                continue;
            }
            let parts = &report.right_universe[c.right_index].parts;
            let cand_id = serde_json::to_string(&[
                serde_json::Value::String(run_id.to_string()),
                serde_json::to_value(parts).unwrap_or(serde_json::Value::Null),
            ])
            .unwrap_or_else(|_| format!("cand:basic:{}", c.right_index));
            let outputs: Vec<String> = parts.iter().map(|p| p.clone().unwrap_or_default()).collect();
            if outputs.iter().any(|o| o.trim().is_empty()) && parts.iter().any(|p| p.is_none()) {
                continue;
            }
            registry.insert(
                cand_id.clone(),
                MatchingCandidate {
                    candidate_id: cand_id.clone(),
                    session_id: session_id.to_string(),
                    target_id: cand_id.clone(),
                    output_values: outputs,
                    evidence_revision,
                },
            );
            alts.push(cand_id.clone());
            match c.score {
                Some(s) if Number::is_finite_basic(s) => {
                    any_scored = true;
                    if s > best_score {
                        second_score = if best_id.is_some() {
                            Some(best_score)
                        } else {
                            second_score
                        };
                        best_score = s;
                        best_id = Some(cand_id);
                    } else if second_score.map(|x| s > x).unwrap_or(true)
                        && Some(&cand_id) != best_id.as_ref()
                    {
                        second_score = Some(s);
                    }
                }
                None => any_unknown = true,
                _ => any_unknown = true,
            }
        }
        let unknown = any_unknown || group.candidates.len() < report.right_universe.len();
        let gap_ok = match second_score {
            Some(s) => best_score - s >= MATCHING_AMBIGUITY_GAP,
            None => true,
        };
        let cutoff_best = best_id.is_some() && best_score >= score_cutoff;
        let auto_safe = cutoff_best && gap_ok && !report.right_truncated && !unknown;
        let incomplete = report.right_truncated || (!cutoff_best && unknown);
        let state = if incomplete {
            MatchingProposalState::IncompleteSearch
        } else if auto_safe {
            MatchingProposalState::Proposed
        } else if cutoff_best {
            MatchingProposalState::Ambiguous
        } else if any_scored {
            MatchingProposalState::BelowThreshold
        } else {
            MatchingProposalState::NoCandidates
        };
        let proposed_candidate_id = if cutoff_best {
            best_id.clone()
        } else {
            None
        };
        proposals.insert(
            proposal_id.clone(),
            MatchingProposal {
                proposal_id,
                session_id: session_id.to_string(),
                map_key,
                affected_source_rows: group.source.occurrences as u32,
                proposed_candidate_id,
                alternative_candidate_ids: alts,
                state,
                provenance: MatchingProvenance::Fuzzy,
                semantic_plan_revision: plan.semantic_revision,
                evidence_revision,
                search_incomplete: incomplete,
            },
        );
    }
    (registry, proposals)
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatchingBasicAutoEligibleArgs {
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
    #[serde(default = "default_score_cutoff")]
    pub score_cutoff: f64,
    #[serde(default)]
    pub user_touched_proposal_ids: Vec<String>,
}

pub fn matching_basic_auto_eligible(
    cache: &mut crate::matching_run_cache::MatchingRunCache,
    args: MatchingBasicAutoEligibleArgs,
) -> Result<MatchingAutoEligibleResult, RpcError> {
    use crate::matching_run_cache::MatchingRunCache;
    use dwh_engine::MatchingProposalState;
    let pk = MatchingRunCache::project_key(args.project_uid.as_deref(), args.project_file.as_deref());
    let report = cache
        .get_basic(&pk, &args.session_id, &args.run_id, args.evidence_revision)
        .map_err(|e| RpcError::from(e.into_host_error()))?;
    let (_registry, proposals) = basic_evidence_from_report(
        &report,
        &args.session_id,
        &args.run_id,
        args.evidence_revision,
        &args.plan,
        args.score_cutoff,
    );
    let touched: HashSet<_> = args.user_touched_proposal_ids.into_iter().collect();
    let mut proposal_ids: Vec<_> = proposals
        .values()
        .filter(|p| {
            p.state == MatchingProposalState::Proposed
                && !p.search_incomplete
                && p.proposed_candidate_id.is_some()
                && !touched.contains(&p.proposal_id)
        })
        .map(|p| p.proposal_id.clone())
        .collect();
    proposal_ids.sort();
    Ok(MatchingAutoEligibleResult { proposal_ids })
}

pub fn matching_authorize_basic_save(
    cache: &mut crate::matching_run_cache::MatchingRunCache,
    args: MatchingAuthorizeBasicSaveArgs,
) -> Result<MatchingAuthorizeJoinSaveResult, RpcError> {
    use crate::matching_run_cache::MatchingRunCache;
    use dwh_engine::{
        accept_draft_decision, build_final_diff, bulk_saveable, commit_blocked_reason, map_key_token,
        plan_bulk_confirm, summarize_final_diff, MatchingDecision,
    };
    if args.decisions.is_empty() {
        return Err(HostError::validation("Authorize requires at least one decision").into());
    }
    let pk = MatchingRunCache::project_key(args.project_uid.as_deref(), args.project_file.as_deref());
    let report = cache
        .get_basic(&pk, &args.session_id, &args.run_id, args.evidence_revision)
        .map_err(|e| RpcError::from(e.into_host_error()))?;
    let (registry, proposals) = basic_evidence_from_report(
        &report,
        &args.session_id,
        &args.run_id,
        args.evidence_revision,
        &args.plan,
        args.score_cutoff,
    );
    let mut authorized = Vec::new();
    for d in &args.decisions {
        let proposal = proposals
            .get(&d.proposal_id)
            .ok_or_else(|| HostError::validation("unknown_proposal: basic authorize"))?;
        let decision = MatchingDecision {
            map_key: proposal.map_key.clone(),
            kind: d.kind,
            candidate_id: d.candidate_id.clone(),
            proposal_id: d.proposal_id.clone(),
            expected_semantic_revision: args.plan.semantic_revision,
        };
        if let Some(mat) = accept_draft_decision(
            &args.plan,
            &args.session_id,
            &proposals,
            &registry,
            &decision,
            d.confirm_mode,
        )
        .map_err(map_err)?
        {
            authorized.push(mat);
        }
    }
    if authorized.is_empty() {
        return Err(HostError::validation("No confirmable decisions after Basic authorize").into());
    }
    let baseline: HashMap<_, _> = args
        .map_baseline
        .iter()
        .cloned()
        .map(|r| (r.key_token(), r))
        .collect();
    let live: HashMap<_, _> = args
        .map_live
        .iter()
        .cloned()
        .map(|r| (r.key_token(), r))
        .collect();
    let explicit: HashSet<_> = args
        .explicit_replace_keys
        .iter()
        .map(|k| map_key_token(k))
        .collect();
    let merge_items = plan_bulk_confirm(&authorized, &baseline, &live, &explicit);
    let blocked = commit_blocked_reason(&merge_items).map(|s| s.to_string());
    let decided: HashSet<_> = authorized.iter().map(|m| map_key_token(&m.map_key)).collect();
    let unresolved = proposals
        .values()
        .filter(|p| !decided.contains(&map_key_token(&p.map_key)))
        .map(|p| (p.map_key.clone(), "undecided".to_string(), p.affected_source_rows))
        .collect::<Vec<_>>();
    let final_diff = build_final_diff(&authorized, &unresolved, &args.map_live);
    let final_diff_summary = summarize_final_diff(&final_diff);
    let saveable_keys: HashSet<_> = bulk_saveable(&merge_items)
        .into_iter()
        .map(|i| map_key_token(&i.map_key))
        .collect();
    let materialized = if blocked.is_none() {
        authorized
            .into_iter()
            .filter(|m| saveable_keys.contains(&map_key_token(&m.map_key)))
            .map(|m| MatchingJoinMaterialized {
                source_parts: m.map_key,
                output_values: m.output_values,
                candidate_id: m.candidate_id,
            })
            .collect()
    } else {
        Vec::new()
    };
    Ok(MatchingAuthorizeJoinSaveResult {
        ok: blocked.is_none(),
        blocked_reason: blocked,
        session_id: args.session_id,
        run_id: args.run_id,
        evidence_revision: args.evidence_revision,
        materialized,
        merge_items,
        final_diff,
        final_diff_summary,
    })
}

/// f64::is_finite without pulling extra traits in host code.
mod Number {
    pub fn is_finite_basic(v: f64) -> bool {
        v.is_finite()
    }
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

    fn soft_plan() -> MatchingPlan {
        MatchingPlan {
            source_ref: "L".into(),
            target_ref: "R".into(),
            map_key_fields: vec!["a".into()],
            target_identity_fields: vec!["id".into()],
            comparisons: vec![MatchingPlanComparison {
                source_field: "a".into(),
                target_field: "name".into(),
                role: MatchingFieldRole::SoftSignal,
            }],
            normalization: vec!["trim".into(), "casefold".into()],
            outputs: vec!["id".into()],
            ambiguity: MatchingAmbiguityPolicy::LeaveForManual,
            scope: MatchingScopeKind::Selected,
            semantic_revision: 1,
            ui_revision: 0,
        }
    }

    fn basic_report_clear() -> dwh_engine::JoinTupleReport {
        use dwh_engine::{JoinTupleCandidate, JoinTupleReport, JoinTupleSource, JoinTupleValue};
        JoinTupleReport {
            left_on: vec!["a".into()],
            right_on: vec!["id".into()],
            sources: vec![JoinTupleSource {
                source: JoinTupleValue {
                    parts: vec![Some("Acme".into())],
                    occurrences: 1,
                },
                candidates: vec![
                    JoinTupleCandidate {
                        right_index: 0,
                        score: Some(0.95),
                        field_scores: vec![Some(0.95)],
                    },
                    JoinTupleCandidate {
                        right_index: 1,
                        score: Some(0.50),
                        field_scores: vec![Some(0.50)],
                    },
                ],
            }],
            right_universe: vec![
                JoinTupleValue {
                    parts: vec![Some("Acme Inc".into())],
                    occurrences: 1,
                },
                JoinTupleValue {
                    parts: vec![Some("Other".into())],
                    occurrences: 1,
                },
            ],
            left_distinct_total: 1,
            left_occurrences_total: 1,
            right_distinct_total: 2,
            right_occurrences_total: 2,
            left_truncated: false,
            right_truncated: false,
            tuple_cap: 200,
        }
    }

    fn basic_report_ambiguous_gap() -> dwh_engine::JoinTupleReport {
        let mut r = basic_report_clear();
        r.sources[0].candidates[0].score = Some(0.90);
        r.sources[0].candidates[0].field_scores = vec![Some(0.90)];
        r.sources[0].candidates[1].score = Some(0.89);
        r.sources[0].candidates[1].field_scores = vec![Some(0.89)];
        r
    }

    #[test]
    fn basic_authorize_allows_automatic_when_clear_and_blocks_merge_without_replace() {
        let mut cache = crate::matching_run_cache::MatchingRunCache::default();
        let pk = crate::matching_run_cache::MatchingRunCache::project_key(Some("p"), None);
        let sid = "basic-s";
        let run_id = "basic-s:1";
        cache
            .try_install_basic(&pk, sid, run_id, 1, basic_report_clear())
            .unwrap();
        let proposal_id = serde_json::to_string(&vec![Some("Acme")]).unwrap();
        let cand_id = serde_json::to_string(&serde_json::json!(["basic-s:1", ["Acme Inc"]])).unwrap();
        let plan = soft_plan();
        let out = matching_authorize_basic_save(
            &mut cache,
            MatchingAuthorizeBasicSaveArgs {
                project_uid: Some("p".into()),
                project_file: None,
                session_id: sid.into(),
                run_id: run_id.into(),
                evidence_revision: 1,
                plan: plan.clone(),
                score_cutoff: 0.88,
                decisions: vec![MatchingAuthorizeDecision {
                    proposal_id: proposal_id.clone(),
                    kind: MatchingDecisionKind::ConfirmProposed,
                    candidate_id: Some(cand_id.clone()),
                    confirm_mode: MatchingConfirmMode::Automatic,
                    manual_lookup: None,
                }],
                map_baseline: vec![MatchingMapRowSnapshot {
                    from_parts: vec!["Acme".into()],
                    output_values: vec!["old".into()],
                }],
                map_live: vec![MatchingMapRowSnapshot {
                    from_parts: vec!["Acme".into()],
                    output_values: vec!["old".into()],
                }],
                explicit_replace_keys: vec![],
            },
        )
        .expect("authorize rpc");
        assert!(!out.ok, "needs_explicit_replace must block Save");
        assert_eq!(out.blocked_reason.as_deref(), Some("needs_explicit_replace"));
        assert!(out.materialized.is_empty());

        let replaced = matching_authorize_basic_save(
            &mut cache,
            MatchingAuthorizeBasicSaveArgs {
                project_uid: Some("p".into()),
                project_file: None,
                session_id: sid.into(),
                run_id: run_id.into(),
                evidence_revision: 1,
                plan,
                score_cutoff: 0.88,
                decisions: vec![MatchingAuthorizeDecision {
                    proposal_id,
                    kind: MatchingDecisionKind::ConfirmProposed,
                    candidate_id: Some(cand_id.clone()),
                    confirm_mode: MatchingConfirmMode::Automatic,
                    manual_lookup: None,
                }],
                map_baseline: vec![MatchingMapRowSnapshot {
                    from_parts: vec!["Acme".into()],
                    output_values: vec!["old".into()],
                }],
                map_live: vec![MatchingMapRowSnapshot {
                    from_parts: vec!["Acme".into()],
                    output_values: vec!["old".into()],
                }],
                explicit_replace_keys: vec![vec!["Acme".into()]],
            },
        )
        .expect("authorize with replace");
        assert!(replaced.ok);
        assert_eq!(replaced.materialized.len(), 1);
        assert_eq!(replaced.materialized[0].candidate_id, cand_id);
        assert_eq!(replaced.materialized[0].output_values, vec!["Acme Inc".to_string()]);
    }

    #[test]
    fn basic_authorize_refuses_automatic_when_gap_insufficient() {
        let mut cache = crate::matching_run_cache::MatchingRunCache::default();
        let pk = crate::matching_run_cache::MatchingRunCache::project_key(Some("p"), None);
        let sid = "basic-gap";
        let run_id = "basic-gap:1";
        cache
            .try_install_basic(&pk, sid, run_id, 1, basic_report_ambiguous_gap())
            .unwrap();
        let proposal_id = serde_json::to_string(&vec![Some("Acme")]).unwrap();
        let cand_id = serde_json::to_string(&serde_json::json!(["basic-gap:1", ["Acme Inc"]])).unwrap();
        let err = matching_authorize_basic_save(
            &mut cache,
            MatchingAuthorizeBasicSaveArgs {
                project_uid: Some("p".into()),
                project_file: None,
                session_id: sid.into(),
                run_id: run_id.into(),
                evidence_revision: 1,
                plan: soft_plan(),
                score_cutoff: 0.88,
                decisions: vec![MatchingAuthorizeDecision {
                    proposal_id: proposal_id.clone(),
                    kind: MatchingDecisionKind::ConfirmProposed,
                    candidate_id: Some(cand_id.clone()),
                    confirm_mode: MatchingConfirmMode::Automatic,
                    manual_lookup: None,
                }],
                map_baseline: vec![],
                map_live: vec![],
                explicit_replace_keys: vec![],
            },
        )
        .expect_err("automatic must refuse ambiguous gap");
        assert!(
            err.message().contains("automatic_ambiguous")
                || err.message().contains("AutomaticAmbiguous")
                || err.message().to_lowercase().contains("ambiguous"),
            "{}",
            err.message()
        );

        // Manual confirm of the same candidate remains eligible.
        let manual = matching_authorize_basic_save(
            &mut cache,
            MatchingAuthorizeBasicSaveArgs {
                project_uid: Some("p".into()),
                project_file: None,
                session_id: sid.into(),
                run_id: run_id.into(),
                evidence_revision: 1,
                plan: soft_plan(),
                score_cutoff: 0.88,
                decisions: vec![MatchingAuthorizeDecision {
                    proposal_id,
                    kind: MatchingDecisionKind::ChooseAlternative,
                    candidate_id: Some(cand_id),
                    confirm_mode: MatchingConfirmMode::Manual,
                    manual_lookup: None,
                }],
                map_baseline: vec![],
                map_live: vec![],
                explicit_replace_keys: vec![],
            },
        )
        .expect("manual ok");
        assert!(manual.ok);
        assert_eq!(manual.materialized.len(), 1);
    }

    fn adv_snap(session: &str, run_id: &str, evidence: u64) -> MatchingJoinSnapshot {
        use dwh_engine::{
            MatchingJoinAcquisition, MatchingJoinScope, MatchingJoinTarget, MatchingRetrieveResult,
            MatchingRunMetrics, MatchingRunMode, MatchingSourceRow,
        };
        let plan = soft_plan();
        MatchingJoinSnapshot {
            session_id: session.into(),
            run_id: run_id.into(),
            evidence_revision: evidence,
            plan: plan.clone(),
            acquisition: MatchingJoinAcquisition {
                query_id: "q".into(),
                join_index: 0,
                right_query_id: "r".into(),
                scope: MatchingJoinScope::Unmatched,
                source_fields: vec!["a".into()],
                target_fields: vec!["name".into(), "id".into()],
                source_rows: vec![MatchingSourceRow {
                    map_key: vec!["Acme".into()],
                    fields: HashMap::from([("a".into(), "Acme".into())]),
                    affected_source_rows: 1,
                }],
                target_rows: vec![
                    MatchingJoinTarget {
                        target_id: "t-short".into(),
                        identity_values: vec!["t-short".into()],
                        fields: HashMap::from([("name".into(), "Acme".into())]),
                        output_values: vec!["t-short".into()],
                        occurrences: 1,
                    },
                    MatchingJoinTarget {
                        target_id: "t-lookup".into(),
                        identity_values: vec!["t-lookup".into()],
                        fields: HashMap::from([("name".into(), "Acme Lookup Corp".into())]),
                        output_values: vec!["t-lookup".into()],
                        occurrences: 1,
                    },
                ],
                source_key_cap: 200,
                target_row_cap: 10_000,
                target_occurrences: 2,
                complete: true,
            },
            retrieval: MatchingRetrieveResult {
                candidates: vec![MatchingCandidate {
                    candidate_id: "cand:t-short".into(),
                    session_id: session.into(),
                    target_id: "t-short".into(),
                    output_values: vec!["t-short".into()],
                    evidence_revision: evidence,
                }],
                proposals: vec![MatchingProposal {
                    proposal_id: "prop:0".into(),
                    session_id: session.into(),
                    map_key: vec!["Acme".into()],
                    affected_source_rows: 1,
                    proposed_candidate_id: Some("cand:t-short".into()),
                    alternative_candidate_ids: vec!["cand:t-short".into()],
                    state: MatchingProposalState::Proposed,
                    provenance: MatchingProvenance::Fuzzy,
                    semantic_plan_revision: 1,
                    evidence_revision: evidence,
                    search_incomplete: false,
                }],
                metrics: MatchingRunMetrics {
                    mode: MatchingRunMode::Trial,
                    keys_requested: 1,
                    keys_processed: 1,
                    keys_unprocessed: 0,
                    candidates_scored: 1,
                    llm_calls: 0,
                    llm_retries: 0,
                    duration_ms: 0,
                    stop_reason: Some("complete".into()),
                    key_cap: 20,
                    shortlist_per_key: 40,
                    llm_per_key: 10,
                    max_llm_calls: 220,
                    local_universe: 10000,
                },
                llm_candidate_ids_by_proposal: Default::default(),
                candidate_scores_by_proposal: Default::default(),
            },
        }
    }

    #[test]
    fn register_installs_into_cache_and_bumps_evidence_for_authorize() {
        let mut cache = crate::matching_run_cache::MatchingRunCache::default();
        let pk = crate::matching_run_cache::MatchingRunCache::project_key(Some("p"), None);
        let sid = "reg-s";
        let minted = cache.begin_acquire(&pk, sid);
        let snap = adv_snap(sid, &minted.run_id, minted.evidence_revision);
        cache
            .try_install(&pk, minted.install_generation, snap)
            .unwrap();

        let registered = matching_register_run_candidates(
            &mut cache,
            MatchingRegisterRunCandidatesArgs {
                project_uid: Some("p".into()),
                project_file: None,
                session_id: sid.into(),
                run_id: minted.run_id.clone(),
                evidence_revision: minted.evidence_revision,
                plan: soft_plan(),
                target_ids: vec!["t-lookup".into()],
                bindings: vec![MatchingRegisterBinding {
                    proposal_id: "prop:0".into(),
                    target_ids: vec!["t-lookup".into()],
                }],
            },
        )
        .expect("register");
        assert_eq!(registered.candidates.len(), 1);
        assert!(registered.evidence_revision > minted.evidence_revision);
        assert!(registered.refused_target_ids.is_empty());
        let cid = registered.candidates[0].candidate_id.clone();

        // Stale evidence revision must not authorize against post-register cache.
        let stale = matching_authorize_join_save(
            &mut cache,
            MatchingAuthorizeJoinSaveArgs {
                project_uid: Some("p".into()),
                project_file: None,
                session_id: sid.into(),
                run_id: minted.run_id.clone(),
                evidence_revision: minted.evidence_revision,
                decisions: vec![MatchingAuthorizeDecision {
                    proposal_id: "prop:0".into(),
                    kind: MatchingDecisionKind::ChooseAlternative,
                    candidate_id: Some(cid.clone()),
                    confirm_mode: MatchingConfirmMode::Manual,
                    manual_lookup: None,
                }],
                map_baseline: vec![],
                map_live: vec![],
                explicit_replace_keys: vec![],
            },
        );
        assert!(stale.is_err(), "pre-register evidence must be stale after install");

        let auth = matching_authorize_join_save(
            &mut cache,
            MatchingAuthorizeJoinSaveArgs {
                project_uid: Some("p".into()),
                project_file: None,
                session_id: sid.into(),
                run_id: minted.run_id.clone(),
                evidence_revision: registered.evidence_revision,
                decisions: vec![MatchingAuthorizeDecision {
                    proposal_id: "prop:0".into(),
                    kind: MatchingDecisionKind::ChooseAlternative,
                    candidate_id: Some(cid.clone()),
                    confirm_mode: MatchingConfirmMode::Manual,
                    manual_lookup: None,
                }],
                map_baseline: vec![],
                map_live: vec![],
                explicit_replace_keys: vec![],
            },
        )
        .expect("authorize registered");
        assert!(auth.ok);
        assert_eq!(auth.materialized[0].candidate_id, cid);
        assert_eq!(auth.materialized[0].output_values, vec!["t-lookup".to_string()]);
    }

    #[test]
    fn manual_lookup_authorize_installs_into_allowlist_not_page_check_alone() {
        let mut cache = crate::matching_run_cache::MatchingRunCache::default();
        let pk = crate::matching_run_cache::MatchingRunCache::project_key(Some("p"), None);
        let sid = "lookup-s";
        let minted = cache.begin_acquire(&pk, sid);
        cache
            .try_install(
                &pk,
                minted.install_generation,
                adv_snap(sid, &minted.run_id, minted.evidence_revision),
            )
            .unwrap();

        // Without allowlist install, choose_alternative of cand:t-lookup fails.
        let missing = matching_authorize_join_save(
            &mut cache,
            MatchingAuthorizeJoinSaveArgs {
                project_uid: Some("p".into()),
                project_file: None,
                session_id: sid.into(),
                run_id: minted.run_id.clone(),
                evidence_revision: minted.evidence_revision,
                decisions: vec![MatchingAuthorizeDecision {
                    proposal_id: "prop:0".into(),
                    kind: MatchingDecisionKind::ChooseAlternative,
                    candidate_id: Some("cand:t-lookup".into()),
                    confirm_mode: MatchingConfirmMode::Manual,
                    manual_lookup: None,
                }],
                map_baseline: vec![],
                map_live: vec![],
                explicit_replace_keys: vec![],
            },
        );
        assert!(missing.is_err(), "lookup candidate not on allowlist");

        let page = MatchingLookupPage {
            text: "Lookup".into(),
            offset: 0,
        };
        let auth = matching_authorize_join_save(
            &mut cache,
            MatchingAuthorizeJoinSaveArgs {
                project_uid: Some("p".into()),
                project_file: None,
                session_id: sid.into(),
                run_id: minted.run_id.clone(),
                evidence_revision: minted.evidence_revision,
                decisions: vec![MatchingAuthorizeDecision {
                    proposal_id: "prop:0".into(),
                    kind: MatchingDecisionKind::ChooseAlternative,
                    candidate_id: Some("cand:t-lookup".into()),
                    confirm_mode: MatchingConfirmMode::Manual,
                    manual_lookup: Some(page),
                }],
                map_baseline: vec![],
                map_live: vec![],
                explicit_replace_keys: vec![],
            },
        )
        .expect("manual lookup authorize");
        assert!(auth.ok);
        assert_eq!(auth.materialized[0].candidate_id, "cand:t-lookup");

        // Subsequent authorize without re-sending page succeeds via installed registry.
        let again = matching_authorize_join_save(
            &mut cache,
            MatchingAuthorizeJoinSaveArgs {
                project_uid: Some("p".into()),
                project_file: None,
                session_id: sid.into(),
                run_id: minted.run_id.clone(),
                evidence_revision: minted.evidence_revision,
                decisions: vec![MatchingAuthorizeDecision {
                    proposal_id: "prop:0".into(),
                    kind: MatchingDecisionKind::ChooseAlternative,
                    candidate_id: Some("cand:t-lookup".into()),
                    confirm_mode: MatchingConfirmMode::Manual,
                    manual_lookup: None,
                }],
                map_baseline: vec![],
                map_live: vec![],
                explicit_replace_keys: vec![],
            },
        )
        .expect("installed allowlist");
        assert!(again.ok);
    }

    #[test]
    fn authorize_register_verify_survives_supplementary_registry_divergence() {
        // Workflow: acquire cache → register expand → authorize → verify against
        // fresh acquisition with deterministic-only retrieval (no identical registries).
        let mut cache = crate::matching_run_cache::MatchingRunCache::default();
        let pk = crate::matching_run_cache::MatchingRunCache::project_key(Some("p"), None);
        let sid = "flow-s";
        let minted = cache.begin_acquire(&pk, sid);
        cache
            .try_install(
                &pk,
                minted.install_generation,
                adv_snap(sid, &minted.run_id, minted.evidence_revision),
            )
            .unwrap();
        let registered = matching_register_run_candidates(
            &mut cache,
            MatchingRegisterRunCandidatesArgs {
                project_uid: Some("p".into()),
                project_file: None,
                session_id: sid.into(),
                run_id: minted.run_id.clone(),
                evidence_revision: minted.evidence_revision,
                plan: soft_plan(),
                target_ids: vec!["t-lookup".into()],
                bindings: vec![MatchingRegisterBinding {
                    proposal_id: "prop:0".into(),
                    target_ids: vec!["t-lookup".into()],
                }],
            },
        )
        .unwrap();
        let cid = registered.candidates[0].candidate_id.clone();
        let auth = matching_authorize_join_save(
            &mut cache,
            MatchingAuthorizeJoinSaveArgs {
                project_uid: Some("p".into()),
                project_file: None,
                session_id: sid.into(),
                run_id: minted.run_id.clone(),
                evidence_revision: registered.evidence_revision,
                decisions: vec![MatchingAuthorizeDecision {
                    proposal_id: "prop:0".into(),
                    kind: MatchingDecisionKind::ChooseAlternative,
                    candidate_id: Some(cid.clone()),
                    confirm_mode: MatchingConfirmMode::Manual,
                    manual_lookup: None,
                }],
                map_baseline: vec![],
                map_live: vec![],
                explicit_replace_keys: vec![],
            },
        )
        .unwrap();
        assert!(auth.ok);
        let expected = cache
            .get(
                &pk,
                sid,
                &minted.run_id,
                registered.evidence_revision,
                None,
            )
            .unwrap();
        // Fresh reacquire: same acquisition, deterministic retrieval WITHOUT supplementary cand.
        let mut fresh = adv_snap(sid, &minted.run_id, registered.evidence_revision);
        fresh.retrieval = expected.retrieval.clone();
        // Strip supplementary candidate from "fresh deterministic" retrieve body.
        fresh.retrieval.candidates.retain(|c| c.target_id != "t-lookup");
        fresh.retrieval.proposals[0]
            .alternative_candidate_ids
            .retain(|id| id != &cid);
        let verified = matching_verify_join_candidates(
            fresh,
            &expected,
            MatchingJoinVerification {
                expected_semantic_revision: 1,
                run_id: minted.run_id.clone(),
                evidence_revision: registered.evidence_revision,
                decisions: vec![MatchingJoinVerifyDecision {
                    manual_lookup: None,
                    confirm_mode: MatchingConfirmMode::Manual,
                    candidate_id: cid.clone(),
                    source_parts: vec!["Acme".into()],
                    output_values: vec!["t-lookup".into()],
                    run_id: minted.run_id.clone(),
                    evidence_revision: registered.evidence_revision,
                }],
            },
        )
        .expect("supplementary verify");
        assert_eq!(verified.materialized.len(), 1);
        assert_eq!(verified.materialized[0].candidate_id, cid);
    }

    #[test]
    fn automatic_verify_refuses_when_shortlist_lost() {
        let mut cache = crate::matching_run_cache::MatchingRunCache::default();
        let pk = crate::matching_run_cache::MatchingRunCache::project_key(Some("p"), None);
        let sid = "auto-fresh";
        let minted = cache.begin_acquire(&pk, sid);
        let snap = adv_snap(sid, &minted.run_id, minted.evidence_revision);
        cache
            .try_install(&pk, minted.install_generation, snap.clone())
            .unwrap();
        let expected = snap.clone();
        let mut fresh = snap;
        // Source data unchanged, but deterministic shortlist no longer includes the pick.
        fresh.retrieval.candidates.clear();
        fresh.retrieval.candidate_scores_by_proposal.clear();
        fresh.retrieval.proposals[0].proposed_candidate_id = None;
        let err = matching_verify_join_candidates(
            fresh,
            &expected,
            MatchingJoinVerification {
                expected_semantic_revision: 1,
                run_id: minted.run_id.clone(),
                evidence_revision: minted.evidence_revision,
                decisions: vec![MatchingJoinVerifyDecision {
                    manual_lookup: None,
                    confirm_mode: MatchingConfirmMode::Automatic,
                    candidate_id: "cand:t-short".into(),
                    source_parts: vec!["Acme".into()],
                    output_values: vec!["t-short".into()],
                    run_id: minted.run_id.clone(),
                    evidence_revision: minted.evidence_revision,
                }],
            },
        )
        .expect_err("automatic requires shortlist freshness");
        assert!(err.message().to_lowercase().contains("stale"), "{}", err.message());
    }

    #[test]
    fn join_authorize_merge_requires_explicit_replace() {
        let mut cache = crate::matching_run_cache::MatchingRunCache::default();
        let pk = crate::matching_run_cache::MatchingRunCache::project_key(Some("p"), None);
        let sid = "merge-s";
        let minted = cache.begin_acquire(&pk, sid);
        cache
            .try_install(
                &pk,
                minted.install_generation,
                adv_snap(sid, &minted.run_id, minted.evidence_revision),
            )
            .unwrap();
        let blocked = matching_authorize_join_save(
            &mut cache,
            MatchingAuthorizeJoinSaveArgs {
                project_uid: Some("p".into()),
                project_file: None,
                session_id: sid.into(),
                run_id: minted.run_id.clone(),
                evidence_revision: minted.evidence_revision,
                decisions: vec![MatchingAuthorizeDecision {
                    proposal_id: "prop:0".into(),
                    kind: MatchingDecisionKind::ConfirmProposed,
                    candidate_id: Some("cand:t-short".into()),
                    confirm_mode: MatchingConfirmMode::Manual,
                    manual_lookup: None,
                }],
                map_baseline: vec![MatchingMapRowSnapshot {
                    from_parts: vec!["Acme".into()],
                    output_values: vec!["old".into()],
                }],
                map_live: vec![MatchingMapRowSnapshot {
                    from_parts: vec!["Acme".into()],
                    output_values: vec!["old".into()],
                }],
                explicit_replace_keys: vec![],
            },
        )
        .expect("rpc");
        assert!(!blocked.ok);
        assert_eq!(blocked.blocked_reason.as_deref(), Some("needs_explicit_replace"));
        assert!(blocked.materialized.is_empty());
    }
}
