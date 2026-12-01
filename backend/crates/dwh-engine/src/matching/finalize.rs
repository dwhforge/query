//! Authoritative FinalDiff + producer auto-eligibility (Phase 1b / ADR-0056).
//!
//! UI may preview; Host is SoT for Save validation and automatic inclusion.

use super::retrieve::{MatchingCandidateScore, MatchingRetrieveResult};
use super::types::{
    map_key_token, MatchingCandidate, MatchingDecision, MatchingDecisionKind, MatchingMapRowSnapshot,
    MatchingProposal, MatchingProposalState, MatchingProvenance,
};
use super::validate::{accept_draft_decision, MaterializedDecision, MatchingValidateError};
use super::types::{MatchingConfirmMode, MatchingPlan};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use ts_rs::TS;

/// Default Advanced/Basic bulk confidence cutoff (shared with historical TS policy).
pub const MATCHING_HIGH_CONFIDENCE_SCORE: f64 = 0.88;
/// Minimum gap between top and second score for automatic eligibility.
pub const MATCHING_AMBIGUITY_GAP: f64 = 0.03;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
pub enum MatchingFinalDiffKind {
    Add,
    Change,
    Noop,
    Unresolved,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingFinalDiffRow {
    pub map_key: Vec<String>,
    pub kind: MatchingFinalDiffKind,
    #[serde(default)]
    #[ts(optional)]
    pub old_outputs: Option<Vec<String>>,
    #[serde(default)]
    #[ts(optional)]
    pub new_outputs: Option<Vec<String>>,
    pub origin: String,
    #[ts(type = "number")]
    pub affected_source_rows: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingFinalDiffSummary {
    #[ts(type = "number")]
    pub adds: u32,
    #[ts(type = "number")]
    pub changes: u32,
    #[ts(type = "number")]
    pub unresolved: u32,
    #[ts(type = "number")]
    pub affected_source_rows: u32,
}

/// Build FinalDiff from Host-validated decisions against live map snapshot (display/planning only).
pub fn build_final_diff(
    decisions: &[MaterializedDecision],
    unresolved: &[(Vec<String>, String, u32)],
    live: &[MatchingMapRowSnapshot],
) -> Vec<MatchingFinalDiffRow> {
    let live_map: HashMap<String, &MatchingMapRowSnapshot> =
        live.iter().map(|r| (r.key_token(), r)).collect();
    let mut rows = Vec::new();
    let mut decided = HashSet::new();
    for d in decisions {
        let token = map_key_token(&d.map_key);
        decided.insert(token.clone());
        let old = live_map.get(&token).map(|r| r.output_values.clone());
        let kind = match &old {
            Some(o) if o == &d.output_values => MatchingFinalDiffKind::Noop,
            Some(_) => MatchingFinalDiffKind::Change,
            None => MatchingFinalDiffKind::Add,
        };
        rows.push(MatchingFinalDiffRow {
            map_key: d.map_key.clone(),
            kind,
            old_outputs: old,
            new_outputs: Some(d.output_values.clone()),
            origin: "confirm".into(),
            affected_source_rows: d.affected_source_rows,
        });
    }
    for (map_key, origin, affected) in unresolved {
        let token = map_key_token(map_key);
        if decided.contains(&token) {
            continue;
        }
        rows.push(MatchingFinalDiffRow {
            map_key: map_key.clone(),
            kind: MatchingFinalDiffKind::Unresolved,
            old_outputs: live_map.get(&token).map(|r| r.output_values.clone()),
            new_outputs: None,
            origin: origin.clone(),
            affected_source_rows: *affected,
        });
    }
    rows
}

pub fn summarize_final_diff(rows: &[MatchingFinalDiffRow]) -> MatchingFinalDiffSummary {
    let mut adds = 0u32;
    let mut changes = 0u32;
    let mut unresolved = 0u32;
    let mut affected = 0u32;
    for r in rows {
        match r.kind {
            MatchingFinalDiffKind::Add => {
                adds += 1;
                affected = affected.saturating_add(r.affected_source_rows);
            }
            MatchingFinalDiffKind::Change | MatchingFinalDiffKind::Noop => {
                if r.kind == MatchingFinalDiffKind::Change {
                    changes += 1;
                }
                affected = affected.saturating_add(r.affected_source_rows);
            }
            MatchingFinalDiffKind::Unresolved => unresolved += 1,
        }
    }
    MatchingFinalDiffSummary {
        adds,
        changes,
        unresolved,
        affected_source_rows: affected,
    }
}

/// Advanced automatic eligibility: score cutoff + gap with complete scored competitors.
/// Incomplete search, truncated universe, unknown competitors, manual/LLM edges → excluded.
pub fn advanced_auto_eligible_proposal_ids(
    retrieval: &MatchingRetrieveResult,
    score_cutoff: f64,
    gap_threshold: f64,
    user_touched: &HashSet<String>,
) -> Vec<String> {
    let mut out = Vec::new();
    for p in &retrieval.proposals {
        if p.search_incomplete || user_touched.contains(&p.proposal_id) {
            continue;
        }
        if matches!(
            p.state,
            MatchingProposalState::IncompleteSearch
                | MatchingProposalState::BelowThreshold
                | MatchingProposalState::NoCandidates
                | MatchingProposalState::Ambiguous
        ) {
            continue;
        }
        let Some(proposed) = p.proposed_candidate_id.as_deref() else {
            continue;
        };
        let Some(scores) = retrieval.candidate_scores_by_proposal.get(&p.proposal_id) else {
            continue;
        };
        if scores.is_empty() {
            continue;
        }
        // Shortlist evidence that does not cover the full candidate registry
        // leaves competitors unknown — refuse automatic eligibility.
        if scores.len() < retrieval.candidates.len() {
            continue;
        }
        if !auto_eligible_scores(scores, proposed, score_cutoff, gap_threshold) {
            continue;
        }
        out.push(p.proposal_id.clone());
    }
    out
}

fn auto_eligible_scores(
    scores: &[MatchingCandidateScore],
    proposed: &str,
    score_cutoff: f64,
    gap_threshold: f64,
) -> bool {
    if scores.iter().any(|s| s.score.is_none()) {
        return false;
    }
    let mut ranked: Vec<_> = scores.iter().collect();
    ranked.sort_by(|a, b| {
        b.score
            .unwrap_or(-1.0)
            .partial_cmp(&a.score.unwrap_or(-1.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let best = ranked[0];
    if best.candidate_id != proposed {
        return false;
    }
    let top = best.score.unwrap_or(-1.0);
    if top < score_cutoff {
        return false;
    }
    let second = ranked.get(1).and_then(|s| s.score);
    let gap = match second {
        Some(s) => top - s,
        None => gap_threshold,
    };
    gap >= gap_threshold
}

/// Authorize draft decisions against Host evidence (cache snapshot contents).
/// Returns Host-materialized decisions; refuses client-invented outputs.
pub fn authorize_decisions_against_evidence(
    plan: &MatchingPlan,
    session_id: &str,
    proposals: &HashMap<String, MatchingProposal>,
    registry: &HashMap<String, MatchingCandidate>,
    drafts: &[(MatchingDecision, MatchingConfirmMode)],
) -> Result<Vec<MaterializedDecision>, MatchingValidateError> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for (decision, mode) in drafts {
        let mat = accept_draft_decision(plan, session_id, proposals, registry, decision, *mode)?;
        if let Some(m) = mat {
            if !seen.insert(map_key_token(&m.map_key)) {
                return Err(MatchingValidateError::IncompleteMapKey);
            }
            out.push(m);
        }
    }
    Ok(out)
}

/// Convenience: unresolved FinalDiff rows from proposals without a confirm decision.
pub fn unresolved_from_proposals(
    proposals: &[MatchingProposal],
    decided_keys: &HashSet<String>,
) -> Vec<(Vec<String>, String, u32)> {
    let mut out = Vec::new();
    for p in proposals {
        let token = map_key_token(&p.map_key);
        if decided_keys.contains(&token) {
            continue;
        }
        if matches!(
            p.state,
            MatchingProposalState::Proposed
                | MatchingProposalState::Ambiguous
                | MatchingProposalState::BelowThreshold
                | MatchingProposalState::IncompleteSearch
                | MatchingProposalState::NoCandidates
        ) {
            out.push((p.map_key.clone(), "undecided".into(), p.affected_source_rows));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matching::types::{
        MatchingAmbiguityPolicy, MatchingFieldRole, MatchingPlanComparison, MatchingProvenance,
        MatchingScopeKind,
    };
    use crate::matching::retrieve::{MatchingRunMetrics, MatchingRunMode};

    fn plan() -> MatchingPlan {
        MatchingPlan {
            source_ref: "f".into(),
            target_ref: "d".into(),
            map_key_fields: vec!["k".into()],
            target_identity_fields: vec!["id".into()],
            comparisons: vec![MatchingPlanComparison {
                source_field: "k".into(),
                target_field: "k".into(),
                role: MatchingFieldRole::SoftSignal,
            }],
            normalization: vec![],
            outputs: vec!["out".into()],
            ambiguity: MatchingAmbiguityPolicy::LeaveForManual,
            scope: MatchingScopeKind::Full,
            semantic_revision: 2,
            ui_revision: 0,
        }
    }

    #[test]
    fn final_diff_add_change_unresolved() {
        let decisions = vec![MaterializedDecision {
            map_key: vec!["a".into()],
            candidate_id: "c1".into(),
            target_id: "t1".into(),
            output_values: vec!["1".into()],
            proposal_id: "p1".into(),
            affected_source_rows: 2,
        }];
        let live = vec![MatchingMapRowSnapshot {
            from_parts: vec!["b".into()],
            output_values: vec!["old".into()],
        }];
        let unresolved = vec![(vec!["c".into()], "undecided".into(), 1u32)];
        let rows = build_final_diff(&decisions, &unresolved, &live);
        assert_eq!(rows[0].kind, MatchingFinalDiffKind::Add);
        assert_eq!(rows[1].kind, MatchingFinalDiffKind::Unresolved);
        let sum = summarize_final_diff(&rows);
        assert_eq!(sum.adds, 1);
        assert_eq!(sum.unresolved, 1);
        assert_eq!(sum.affected_source_rows, 2);
        let _ = plan();
        let _ = MatchingProvenance::Fuzzy;
    }

    #[test]
    fn auto_eligible_requires_gap_and_cutoff() {
        let retrieval = MatchingRetrieveResult {
            candidates: vec![
                MatchingCandidate {
                    candidate_id: "c1".into(),
                    session_id: "s".into(),
                    target_id: "t1".into(),
                    output_values: vec!["o1".into()],
                    evidence_revision: 1,
                },
                MatchingCandidate {
                    candidate_id: "c2".into(),
                    session_id: "s".into(),
                    target_id: "t2".into(),
                    output_values: vec!["o2".into()],
                    evidence_revision: 1,
                },
            ],
            proposals: vec![MatchingProposal {
                proposal_id: "p1".into(),
                session_id: "s".into(),
                map_key: vec!["k".into()],
                affected_source_rows: 1,
                proposed_candidate_id: Some("c1".into()),
                alternative_candidate_ids: vec!["c2".into()],
                state: MatchingProposalState::Proposed,
                provenance: MatchingProvenance::Fuzzy,
                semantic_plan_revision: 2,
                evidence_revision: 1,
                search_incomplete: false,
            }],
            metrics: MatchingRunMetrics {
                mode: MatchingRunMode::Trial,
                keys_requested: 1,
                keys_processed: 1,
                keys_unprocessed: 0,
                candidates_scored: 2,
                llm_calls: 0,
                llm_retries: 0,
                duration_ms: 1,
                stop_reason: Some("complete".into()),
                key_cap: 20,
                shortlist_per_key: 40,
                llm_per_key: 10,
                max_llm_calls: 220,
                local_universe: 10000,
            },
            llm_candidate_ids_by_proposal: Default::default(),
            candidate_scores_by_proposal: [(
                "p1".into(),
                vec![
                    MatchingCandidateScore {
                        candidate_id: "c1".into(),
                        score: Some(0.95),
                        field_scores: vec![Some(0.95)],
                    },
                    MatchingCandidateScore {
                        candidate_id: "c2".into(),
                        score: Some(0.40),
                        field_scores: vec![Some(0.40)],
                    },
                ],
            )]
            .into_iter()
            .collect(),
        };
        let ids = advanced_auto_eligible_proposal_ids(
            &retrieval,
            MATCHING_HIGH_CONFIDENCE_SCORE,
            MATCHING_AMBIGUITY_GAP,
            &HashSet::new(),
        );
        assert_eq!(ids, vec!["p1".to_string()]);
        let incomplete = {
            let mut r = retrieval.clone();
            r.proposals[0].search_incomplete = true;
            r
        };
        assert!(advanced_auto_eligible_proposal_ids(
            &incomplete,
            MATCHING_HIGH_CONFIDENCE_SCORE,
            MATCHING_AMBIGUITY_GAP,
            &HashSet::new(),
        )
        .is_empty());
        let subset = {
            let mut r = retrieval.clone();
            r.candidate_scores_by_proposal.get_mut("p1").unwrap().pop();
            r
        };
        assert!(
            advanced_auto_eligible_proposal_ids(
                &subset,
                MATCHING_HIGH_CONFIDENCE_SCORE,
                MATCHING_AMBIGUITY_GAP,
                &HashSet::new(),
            )
            .is_empty(),
            "shortlist subset of the registry must not auto-qualify"
        );
    }
}
