//! Observational Matching DTOs (Phase 1b). Nullable display fields ≠ materializable SoT.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Host-authored observation for a registered candidate — scores/notes may be null.
/// Materializable outputs remain on [`super::types::MatchingCandidate`].
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingCandidateObservation {
    pub candidate_id: String,
    pub target_id: String,
    #[serde(default)]
    #[ts(type = "Record<string, string | null>")]
    pub fields: std::collections::HashMap<String, Option<String>>,
    #[serde(default)]
    #[ts(optional)]
    pub identity_parts: Option<Vec<String>>,
    #[serde(default)]
    #[ts(optional)]
    pub occurrences: Option<u32>,
    #[serde(default)]
    #[ts(type = "number | null", optional)]
    pub score: Option<f64>,
}

/// One scored edge for UI ranking display (observational only).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingScoreEdge {
    pub candidate_id: String,
    #[serde(default)]
    #[ts(type = "number | null", optional)]
    pub score: Option<f64>,
    #[serde(default)]
    pub field_scores: Vec<Option<f64>>,
    #[serde(default)]
    pub origins: Vec<String>,
}
