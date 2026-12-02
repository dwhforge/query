//! The only native scoring/retrieval implementation in DWHQuery.
//!
//! `MatchingExecutor` selects this implementation for native KeyMap, Join Lens
//! and Advanced Matching; the Dataset SQL strategy is a separate backend of
//! that same executor. Explicit policies preserve existing domain guards.
//! No DB access, Host, frontend, or persistence dependency belongs here.
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use crate::key_match::{CandidateSearch, FuzzyPair, KeyMatchOptions, MatchPolicy, MatchRecord};
use super::types::{MatchingFieldRole, MatchingPlan};
use super::retrieve::{MatchingCandidateScore, MatchingSourceRow, MatchingTargetRow};

const MAX_TOKEN_FREQUENCY: usize = 32;
const MAX_TOKEN_CANDIDATES: usize = 16;

pub(crate) fn normalize_label(label: &str) -> String {
    label
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn normalized(label: &str, policy: MatchPolicy) -> String {
    match policy {
        MatchPolicy::JoinKeyTypos => label.trim().to_lowercase(),
        MatchPolicy::Labels => normalize_label(label),
    }
}

/// Retains at most 32 row indices per token/name. Overflowed buckets are kept
/// marked as unusable, so a common label never expands into an all-pairs join.
#[derive(Default)]
struct Bucket {
    rows: Vec<usize>,
    overflow: bool,
}

impl Bucket {
    fn insert(&mut self, row: usize) {
        if self.overflow {
            return;
        }
        if self.rows.len() == MAX_TOKEN_FREQUENCY {
            self.rows.clear();
            self.overflow = true;
        } else {
            self.rows.push(row);
        }
    }

    fn rows(&self) -> &[usize] {
        &self.rows
    }
}

struct CandidateIndex<'a> {
    tokens: HashMap<&'a str, Bucket>,
    exact: HashMap<&'a str, Bucket>,
}

impl<'a> CandidateIndex<'a> {
    fn new(labels: &'a [String]) -> Self {
        let mut index = Self {
            tokens: HashMap::new(),
            exact: HashMap::new(),
        };
        for (row, label) in labels.iter().enumerate() {
            index.exact.entry(label).or_default().insert(row);
            for token in label.split_whitespace().collect::<HashSet<_>>() {
                if token.chars().count() >= 2 {
                    index.tokens.entry(token).or_default().insert(row);
                }
            }
        }
        index
    }

    fn candidates(&self, label: &str) -> Vec<usize> {
        let mut hits = HashMap::<usize, usize>::new();
        for token in label.split_whitespace().collect::<HashSet<_>>() {
            if let Some(bucket) = self.tokens.get(token) {
                for row in bucket.rows() {
                    *hits.entry(*row).or_default() += 1;
                }
            }
        }
        let mut ranked: Vec<_> = hits.into_iter().collect();
        ranked.sort_unstable_by(|(a, ah), (b, bh)| bh.cmp(ah).then(a.cmp(b)));
        let mut rows: Vec<_> = ranked
            .into_iter()
            .take(MAX_TOKEN_CANDIDATES)
            .map(|(row, _)| row)
            .collect();
        if let Some(bucket) = self.exact.get(label) {
            rows.extend_from_slice(bucket.rows());
        }
        rows.sort_unstable();
        rows.dedup();
        rows
    }
}

#[derive(Clone, Copy)]
struct ScoredCandidate {
    row: usize,
    score: f64,
    // Join-key typo guards need distance during ranking. Label matching only
    // needs it for the winning proposal, so defer that quadratic work.
    edits: Option<u32>,
}

fn score_candidate(
    left: &str,
    right: &str,
    row: usize,
    options: KeyMatchOptions,
    policy: MatchPolicy,
) -> Option<ScoredCandidate> {
    let score = strsim::jaro_winkler(left, right);
    if score < options.score_cutoff {
        return None;
    }
    let edits = if let MatchPolicy::JoinKeyTypos = policy {
        let edits = strsim::levenshtein(left, right) as u32;
        let min_len = left.chars().count().min(right.chars().count());
        let max_len = left.chars().count().max(right.chars().count());
        if left == right
            || min_len < 3
            || max_len >= 200
            || (min_len <= 5 && (score < 0.92 || edits > 2))
            || (min_len <= 8 && max_len > min_len * 22 / 10 && score < 0.96)
        {
            return None;
        }
        Some(edits)
    } else {
        None
    };
    Some(ScoredCandidate { row, score, edits })
}

/// Full-tuple retrieval uses the same metric as the scalar matcher, independently
/// on every aligned field. Equal NULLs score 1; NULL versus any string scores 0.
/// Long values remain available for manual/LLM review but are not fuzzy-scored.
/// No concatenated display label participates in scoring or identity.
pub(crate) fn native_score_key_tuple(
    left: &[Option<String>],
    right: &[Option<String>],
) -> (Option<f64>, Vec<Option<f64>>) {
    assert!(!left.is_empty() && left.len() == right.len());
    let fields: Vec<_> = left
        .iter()
        .zip(right)
        .map(|(left, right)| match (left, right) {
            (None, None) => Some(1.0),
            (None, Some(_)) | (Some(_), None) => Some(0.0),
            (Some(left), Some(right)) => {
                if left == right {
                    return Some(1.0);
                }
                if left.chars().count() >= 200 || right.chars().count() >= 200 {
                    return None;
                }
                let left = normalized(left, MatchPolicy::JoinKeyTypos);
                let right = normalized(right, MatchPolicy::JoinKeyTypos);
                score_candidate(
                    &left,
                    &right,
                    0,
                    KeyMatchOptions {
                        score_cutoff: 0.0,
                        ..Default::default()
                    },
                    MatchPolicy::Labels,
                )
                .map(|candidate| candidate.score)
            }
        })
        .collect();
    let score = fields
        .iter()
        .copied()
        .sum::<Option<f64>>()
        .map(|sum| sum / fields.len() as f64);
    (score, fields)
}

fn best_first(a: &ScoredCandidate, b: &ScoredCandidate, right: &[&MatchRecord]) -> Ordering {
    b.score
        .total_cmp(&a.score)
        .then(a.edits.cmp(&b.edits))
        .then_with(|| right[a.row].key.cmp(&right[b.row].key))
}

/// Score one source at a time and retain only its best two eligible targets.
/// Input order does not affect results: indexed candidates use key-sorted rows.
pub(crate) fn native_match_keys(
    left: &[MatchRecord],
    right: &[MatchRecord],
    options: KeyMatchOptions,
    policy: MatchPolicy,
    search: CandidateSearch,
) -> Vec<FuzzyPair> {
    let mut right: Vec<_> = right.iter().collect();
    right.sort_unstable_by(|a, b| a.key.cmp(&b.key));
    let right_labels: Vec<_> = right.iter().map(|r| normalized(&r.label, policy)).collect();
    let index = match search {
        CandidateSearch::Indexed => Some(CandidateIndex::new(&right_labels)),
        CandidateSearch::Exhaustive => None,
    };
    let mut out = Vec::new();
    for from in left {
        let label = normalized(&from.label, policy);
        if label.is_empty() {
            continue;
        }
        let candidates = match &index {
            Some(index) => index.candidates(&label),
            None => (0..right.len()).collect(),
        };
        let mut best = None;
        let mut runner = None;
        for row in candidates {
            let Some(candidate) = score_candidate(&label, &right_labels[row], row, options, policy)
            else {
                continue;
            };
            if best
                .as_ref()
                .is_none_or(|b| best_first(&candidate, b, &right).is_lt())
            {
                runner = best;
                best = Some(candidate);
            } else if runner
                .as_ref()
                .is_none_or(|b| best_first(&candidate, b, &right).is_lt())
            {
                runner = Some(candidate);
            }
        }
        let Some(best) = best else {
            continue;
        };
        let alternative = runner
            .filter(|r| best.score == r.score || best.score - r.score < options.ambiguity_gap);
        out.push(FuzzyPair {
            from_key: from.key.clone(),
            to_key: right[best.row].key.clone(),
            score: best.score,
            edits: best
                .edits
                .unwrap_or_else(|| strsim::levenshtein(&label, &right_labels[best.row]) as u32),
            ambiguous: alternative.is_some(),
            alt_to_key: alternative.map(|r| right[r.row].key.clone()),
            alt_score: alternative.map(|r| r.score),
            // Filled by Join Lens when a sibling name column was scored.
            from_label: None,
            to_label: None,
            from_parts: vec![],
        });
    }
    out.sort_unstable_by(|a, b| a.from_key.cmp(&b.from_key));
    out
}


/// Apply only explicitly supported plan operations, in the declared order.
pub(crate) fn normalize(value: &str, operations: &[String]) -> String {
    operations
        .iter()
        .fold(value.to_owned(), |value, op| match op.as_str() {
            "trim" => value.trim().to_owned(),
            "lower" => value.to_lowercase(),
            "upper" => value.to_uppercase(),
            "collapse_space" => value.split_whitespace().collect::<Vec<_>>().join(" "),
            "ltrim_zeros" => value.trim_start_matches('0').to_owned(),
            // The canonical plan normalization token is `casefold` (trim + case
            // fold). Accept it as a case fold so the shared Basic/Advanced plan
            // vocabulary is honored instead of refused. Identity/outputs are never
            // normalized, so this only affects comparison values.
            "casefold" => value.trim().to_lowercase(),
            _ => unreachable!("normalization validated before retrieval"),
        })
}

/// Strip common English legal / noise tokens for soft business-name compare.
/// Tier‑1 only — no thesaurus. Semantic aliases are cascade Tier‑2 (LLM expand).
fn business_core(s: &str) -> String {
    let mut t = s.to_owned();
    for noise in [
        " limited",
        " ltd.",
        " ltd",
        " llc.",
        " llc",
        " inc.",
        " inc",
        " corp.",
        " corp",
        " co.",
        " company",
        " international",
        " division",
        " div.",
        " the ",
    ] {
        t = t.replace(noise, " ");
    }
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (n, m) = (a.len(), b.len());
    if n == 0 {
        return m;
    }
    if m == 0 {
        return n;
    }
    if n > 48 || m > 48 {
        return n.max(m);
    }
    let mut prev: Vec<usize> = (0..=m).collect();
    let mut cur = vec![0; m + 1];
    for i in 1..=n {
        cur[0] = i;
        for j in 1..=m {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[m]
}

pub(crate) fn field_score(src: &str, tgt: &str) -> f64 {
    let a = src;
    let b = tgt;
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let ca = business_core(&a);
    let cb = business_core(&b);
    if !ca.is_empty() && ca == cb {
        return 0.95;
    }
    // Containment / shared prefix — typos and truncated labels.
    if a.contains(b) || b.contains(a) || ca.contains(&cb) || cb.contains(&ca) {
        return 0.85;
    }
    let min_l = ca.len().min(cb.len()).max(1);
    let dist = levenshtein(&ca, &cb);
    if dist * 100 / min_l <= 25 && min_l >= 4 {
        return 0.8;
    }
    let min_raw = a.len().min(b.len());
    let mut pref = 0;
    for (x, y) in a.chars().zip(b.chars()) {
        if x == y {
            pref += 1;
        } else {
            break;
        }
    }
    if min_raw > 0 && pref * 100 / min_raw >= 70 {
        return 0.7;
    }
    0.0
}


/// The same comparison contract for shortlist ranking and explicit human lookup.
/// Soft cutoff is a retrieval policy, never an admissibility constraint.
pub(crate) fn native_matching_pair_evidence(plan: &MatchingPlan, src: &MatchingSourceRow, target: &MatchingTargetRow)
    -> Result<Option<MatchingCandidateScore>, String> {
    for op in &plan.normalization {
        if !matches!(op.as_str(), "trim" | "lower" | "upper" | "collapse_space" | "ltrim_zeros" | "casefold") {
            return Err(format!("refused: unsupported normalization operation {op:?}"));
        }
    }
    let mut total = 0.0;
    let mut n = 0;
    let mut field_scores = Vec::new();
    for c in &plan.comparisons {
        let sv = src.fields.get(&c.source_field).ok_or("Missing source comparison field")?;
        let tv = target.fields.get(&c.target_field).ok_or("Missing target comparison field")?;
        let sv = normalize(sv, &plan.normalization);
        let tv = normalize(tv, &plan.normalization);
        if c.role == MatchingFieldRole::HardConstraint && (sv.trim().is_empty() || tv.trim().is_empty() || sv != tv) {
            return Ok(None);
        }
        field_scores.push(if c.role == MatchingFieldRole::SoftSignal {
            let value = field_score(&sv, &tv); total += value; n += 1; Some(value)
        } else { None });
    }
    Ok(Some(MatchingCandidateScore { candidate_id: format!("cand:{}", target.target_id),
        score: (n > 0).then(|| total / n as f64), field_scores }))
}

