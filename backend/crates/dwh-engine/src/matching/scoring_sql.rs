//! Pure SQL lowering of the current DWHQuery comparison strategy.
//! Data acquisition, batching, UI and review never depend on this algorithm.
//! The SQL strategy is one replaceable Matching implementation; no database
//! access or project state is permitted in this module.
use super::types::{MatchingFieldRole, MatchingPlan};
use dwh_pipeline::quote_ident;

pub(crate) fn norm(alias: &str, field: &str, plan: &MatchingPlan) -> String {
    let mut sql = format!("CAST({alias}.{} AS VARCHAR)", quote_ident(field));
    for op in &plan.normalization {
        sql = match op.as_str() {
            "trim" => format!("trim({sql})"),
            "lower" | "casefold" => format!("lower({sql})"),
            "upper" => format!("upper({sql})"),
            "collapse_space" => format!("regexp_replace({sql}, '\\s+', ' ', 'g')"),
            "ltrim_zeros" => format!("ltrim({sql}, '0')"),
            _ => unreachable!("validated normalization"),
        }
    }
    sql
}

pub(crate) fn hard_predicate(plan: &MatchingPlan) -> String {
    let hard = plan.comparisons.iter().filter(|c| c.role == MatchingFieldRole::HardConstraint)
        .map(|c| format!("({} = {} AND {} <> '')", norm("l", &c.source_field, plan), norm("r", &c.target_field, plan), norm("l", &c.source_field, plan)))
        .collect::<Vec<_>>();
    if hard.is_empty() { "TRUE".into() } else { hard.join(" AND ") }
}

/// Score and hard constraints are shared by bulk matching, candidate browsing
/// and explicit verification. A replacement engine must implement all three;
/// no DWHQuery caller may substitute an unrelated fuzzy function.
pub(crate) fn score_expression(plan: &MatchingPlan) -> String {
    let soft = plan.comparisons.iter().filter(|c| c.role == MatchingFieldRole::SoftSignal)
        .map(|c| {
            let l = norm("l", &c.source_field, plan);
            let r = norm("r", &c.target_field, plan);
            format!("CASE WHEN {l} IS NULL OR {r} IS NULL OR trim({l}) = '' OR trim({r}) = '' THEN 0.0 ELSE jaro_winkler_similarity({l}, {r}) END")
        })
        .collect::<Vec<_>>();
    if soft.is_empty() { "1.0".into() } else { format!("({}) / {}", soft.join(" + "), soft.len()) }
}
