//! Shared, database-independent key matching. Both entry points return proposals;
//! neither changes a KeyMap or a Join. Memory is bounded by inputs and the index,
//! not by the number of possible pairs.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
pub struct FuzzyPair {
    pub from_key: String,
    pub to_key: String,
    pub score: f64,
    pub edits: u32,
    pub ambiguous: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub alt_to_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub alt_score: Option<f64>,
    /// Comparison label when fuzzy scored a sibling name column (id Join).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub from_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub to_label: Option<String>,
    /// Composite From tuple ([ADR-0024](../../../docs/adr/0024-keymap-composite.md)). Empty → `[from_key]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub from_parts: Vec<String>,
}

/// The stored key is never normalized. Only the comparison label is normalized.
#[derive(Debug, Clone)]
pub(crate) struct MatchRecord {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, TS)]
#[serde(default, deny_unknown_fields)]
pub struct KeyMatchOptions {
    pub score_cutoff: f64,
    pub ambiguity_gap: f64,
}

impl Default for KeyMatchOptions {
    fn default() -> Self {
        Self {
            score_cutoff: 0.88,
            ambiguity_gap: 0.03,
        }
    }
}

impl KeyMatchOptions {
    pub fn validate(self) -> Result<(), String> {
        for (name, value) in [
            ("score_cutoff", self.score_cutoff),
            ("ambiguity_gap", self.ambiguity_gap),
        ] {
            if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                return Err(format!("{name} must be finite and between 0 and 1"));
            }
        }
        Ok(())
    }
}

/// Join Lens retains its conservative typo guards. Label matching permits equal
/// names with unrelated codes, which is the point of a cross-system KeyMap.
#[derive(Clone, Copy)]
pub(crate) enum MatchPolicy {
    JoinKeyTypos,
    Labels,
}

#[derive(Clone, Copy)]
pub(crate) enum CandidateSearch {
    /// Only used by Join Lens for its already capped 200 × 200 sample.
    Exhaustive,
    /// Rare tokens + bounded exact labels. Recall is not exhaustive.
    Indexed,
}

/// Adapter used by Join Lens and KeyMap: one engine-selection point.
pub(crate) fn normalize_label(label: &str) -> String {
    crate::matching::processor::matching_executor().normalize_native_label(label)
}

pub(crate) fn score_key_tuple(left: &[Option<String>], right: &[Option<String>])
    -> (Option<f64>, Vec<Option<f64>>) {
    crate::matching::processor::matching_executor().score_join_tuple(left, right)
}

pub(crate) fn match_keys(left: &[MatchRecord], right: &[MatchRecord], options: KeyMatchOptions,
                         policy: MatchPolicy, search: CandidateSearch) -> Vec<FuzzyPair> {
    crate::matching::processor::matching_executor().match_native_keys(left,right,options,policy,search)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn records(rows: &[(&str, &str)]) -> Vec<MatchRecord> {
        rows.iter()
            .map(|(key, label)| MatchRecord {
                key: (*key).into(),
                label: (*label).into(),
            })
            .collect()
    }

    #[test]
    fn labels_return_codes_allow_many_to_one_and_report_alternative() {
        let left = records(&[
            ("C1", "Кофе Арабика 1001"),
            ("C2", "кофе-арабика 1001"),
            ("C3", "чай 1002"),
            ("C4", "unrelated"),
        ]);
        let right = records(&[
            ("P3", "чай 1002"),
            ("P1", "Кофе Арабика 1001"),
            ("P2", "чай 1002"),
        ]);
        let got = match_keys(
            &left,
            &right,
            KeyMatchOptions::default(),
            MatchPolicy::Labels,
            CandidateSearch::Indexed,
        );
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].to_key, "P1");
        assert_eq!(got[1].to_key, "P1");
        assert!(got[2].ambiguous);
        assert_eq!(got[2].to_key, "P2");
        assert_eq!(got[2].alt_to_key.as_deref(), Some("P3"));
        let mut reversed = right;
        reversed.reverse();
        assert_eq!(
            got,
            match_keys(
                &left,
                &reversed,
                KeyMatchOptions::default(),
                MatchPolicy::Labels,
                CandidateSearch::Indexed
            )
        );
    }

    #[test]
    fn join_policy_rejects_normalization_only_and_short_abbreviations() {
        for (left, right, expected) in [
            ("Widget", "widget", false),
            ("acme", "acme corp", false),
            ("Acme Corporation", "Acme Corp", true),
        ] {
            let got = match_keys(
                &records(&[(left, left)]),
                &records(&[(right, right)]),
                KeyMatchOptions::default(),
                MatchPolicy::JoinKeyTypos,
                CandidateSearch::Exhaustive,
            );
            assert_eq!(!got.is_empty(), expected, "{left} → {right}");
        }
    }

    #[test]
    fn options_and_empty_inputs() {
        for value in [f64::NAN, f64::INFINITY, -0.1, 1.1] {
            assert!(KeyMatchOptions {
                score_cutoff: value,
                ..Default::default()
            }
            .validate()
            .is_err());
            assert!(KeyMatchOptions {
                ambiguity_gap: value,
                ..Default::default()
            }
            .validate()
            .is_err());
        }
        assert!(match_keys(
            &[],
            &[],
            KeyMatchOptions::default(),
            MatchPolicy::Labels,
            CandidateSearch::Indexed
        )
        .is_empty());
    }

    #[test]
    fn common_labels_do_not_expand_into_an_unbounded_candidate_set() {
        let labels = vec!["common label".to_string(); 1000];
        assert!(CandidateIndex::new(&labels)
            .candidates("common label")
            .is_empty());
        let labels: Vec<_> = (0..1000)
            .map(|i| format!("recipe {i:06} common label"))
            .collect();
        assert_eq!(
            CandidateIndex::new(&labels).candidates("receipe 000042 common label"),
            vec![42]
        );
    }

    #[test]
    fn equal_best_scores_stay_ambiguous_even_with_zero_gap() {
        let result = match_keys(
            &records(&[("sale", "recipe 1001")]),
            &records(&[("a", "recipe 1001"), ("b", "recipe 1001")]),
            KeyMatchOptions {
                score_cutoff: 1.0,
                ambiguity_gap: 0.0,
            },
            MatchPolicy::Labels,
            CandidateSearch::Indexed,
        );
        assert_eq!(result.len(), 1);
        assert!(result[0].ambiguous);
        assert_eq!(result[0].alt_to_key.as_deref(), Some("b"));
    }

    #[test]
    fn cutoff_and_gap_control_proposals_without_changing_codes() {
        let left = records(&[("sku", "Arabica series 1001")]);
        let right = records(&[
            ("technical-a", "Arabica serie 1001"),
            ("technical-b", "Arabica series 1002"),
        ]);
        let strict = match_keys(
            &left,
            &right,
            KeyMatchOptions {
                score_cutoff: 1.0,
                ..Default::default()
            },
            MatchPolicy::Labels,
            CandidateSearch::Exhaustive,
        );
        assert!(strict.is_empty());
        let loose = match_keys(
            &left,
            &right,
            KeyMatchOptions {
                ambiguity_gap: 1.0,
                ..Default::default()
            },
            MatchPolicy::Labels,
            CandidateSearch::Exhaustive,
        );
        assert_eq!(loose[0].from_key, "sku");
        assert!(loose[0].ambiguous);
    }
}
