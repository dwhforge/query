//! Bounded processing over already-acquired complete DuckDB snapshots.
//!
//! A future `dwhforge-matching` adapter replaces this comparison executor,
//! not the SQL source acquisition, review/publication, or UI progress protocol.
use crate::DbSession;
use super::types::MatchingPlan;
use super::scoring_sql::{hard_predicate, score_expression, norm};
use dwh_pipeline::quote_ident;

const TOP_K: u64 = 30;

/// Algorithm boundary. Acquisition, scheduling, decisions and persistence stay
/// outside the executor. A future crate adapter must implement this entire
/// computational surface, including on-demand candidate verification.
pub(crate) trait MatchingExecutor {
    fn evaluate_batch(
        &self, db: &DbSession, run_id: &str, plan: &MatchingPlan,
        threshold: f64, first: u64, last: u64,
    ) -> Result<(), String>;
    fn candidates_query(&self, run_id: &str, plan: &MatchingPlan, left_id: i64) -> String;
    fn verify_candidate_query(&self, run_id: &str, plan: &MatchingPlan, left_id: i64) -> String {
        self.candidates_query(run_id, plan, left_id)
    }
    fn hard_predicate(&self, plan: &MatchingPlan) -> String;
    fn score_expression(&self, plan: &MatchingPlan) -> String;
    fn normalize_expression(&self, alias: &str, field: &str, plan: &MatchingPlan) -> String;
}

pub(crate) struct SqlMatchingExecutor;

/// Single engine-selection point. Future dwhforge-matching adapter replaces
/// this factory implementation without changing Dataset acquisition or Review.
static SQL_EXECUTOR: SqlMatchingExecutor = SqlMatchingExecutor;
pub(crate) fn matching_executor() -> &'static dyn MatchingExecutor {
    &SQL_EXECUTOR
}

impl MatchingExecutor for SqlMatchingExecutor {
    fn evaluate_batch(&self, db: &DbSession, run_id: &str, plan: &MatchingPlan,
                      threshold: f64, first: u64, last: u64) -> Result<(), String> {
        score_left_batch(db, run_id, plan, threshold, first, last)
    }
    fn candidates_query(&self, run_id: &str, plan: &MatchingPlan, left_id: i64) -> String {
        candidate_scan_sql(run_id, plan, left_id)
    }
    fn hard_predicate(&self, plan: &MatchingPlan) -> String {
        hard_predicate(plan)
    }
    fn score_expression(&self, plan: &MatchingPlan) -> String {
        score_expression(plan)
    }
    fn normalize_expression(&self, alias: &str, field: &str, plan: &MatchingPlan) -> String {
        norm(alias, field, plan)
    }
}


/// Shared SQL implementation of candidate enumeration. This is the only
/// executable scoring contract for the current Dataset Matching strategy.
/// Exact RIGHT coverage is defined by the persisted snapshot, not UI pages.
/// The query is also used to authorize tail candidates outside retained Top-K.
pub(crate) fn candidate_scan_sql(run_id: &str, plan: &MatchingPlan, left_id: i64) -> String {
    let hard = hard_predicate(plan);
    let score = score_expression(plan);
    let targets = json_values("r", &plan.target_identity_fields);
    let outputs = json_values("r", &plan.outputs);
    let lt = format!("__dwh_match_l_{run_id}");
    let rt = format!("__dwh_match_r_{run_id}");
    let results = format!("__dwh_match_s_{run_id}");
    format!("SELECT l.__matching_row_id AS left_id, s.map_key, s.source_rows, \
             r.__matching_row_id AS right_id, {targets} AS target_identity, {outputs} AS outputs, \
             CAST({score} AS DOUBLE) AS score, s.alternatives, s.state \
             FROM {lt} l JOIN {rt} r ON {hard} \
             JOIN {results} s ON s.left_id=l.__matching_row_id \
             WHERE l.__matching_row_id={left_id} AND NOT l.__source_conflict")
}

fn json_values(alias: &str, cols: &[String]) -> String {
    let cols = cols.iter().map(|c| format!("CAST({alias}.{} AS VARCHAR)", quote_ident(c))).collect::<Vec<_>>().join(", ");
    format!("CAST(to_json(list_value({cols})) AS VARCHAR)")
}

/// Each call ranks against the ENTIRE acquired RIGHT universe, not a sampled
/// prefix. Store only the first K per completed LEFT, plus exact population
/// counts. The full candidate page can be computed lazily for one LEFT key.
pub(crate) fn score_left_batch(db: &DbSession, run_id: &str, plan: &MatchingPlan, threshold: f64, first: u64, last: u64) -> Result<(), String> {
    let lt = format!("__dwh_match_l_{run_id}");
    let rt = format!("__dwh_match_r_{run_id}");
    let pairs = format!("__dwh_match_p_{run_id}");
    let results = format!("__dwh_match_s_{run_id}");
    let hard = hard_predicate(plan);
    let score = score_expression(plan);
    let targets = json_values("r", &plan.target_identity_fields);
    let outputs = json_values("r", &plan.outputs);
    let map_key = json_values("l", &plan.map_key_fields);
    let scored = format!(
        "SELECT l.__matching_row_id AS left_id, r.__matching_row_id AS right_id, {targets} AS target_identity, {outputs} AS outputs, CAST({score} AS DOUBLE) AS score \
         FROM {lt} l JOIN {rt} r ON {hard} WHERE NOT l.__source_conflict AND l.__matching_row_id BETWEEN {first} AND {last}"
    );
    let work = format!(
        "INSERT INTO {pairs} SELECT left_id, right_id, target_identity, outputs, score, candidate_count, above_count FROM ( \
         SELECT *, row_number() OVER (PARTITION BY left_id ORDER BY score DESC, right_id ASC) rn, \
         count(*) OVER (PARTITION BY left_id) candidate_count, \
         sum(CASE WHEN score >= {threshold} THEN 1 ELSE 0 END) OVER (PARTITION BY left_id) above_count \
         FROM ({scored}) candidates) ranked WHERE rn <= {TOP_K}; \
         INSERT INTO {results} WITH ranked AS ( \
         SELECT *, row_number() OVER (PARTITION BY left_id ORDER BY score DESC, right_id ASC) rn, \
         lead(score) OVER (PARTITION BY left_id ORDER BY score DESC, right_id ASC) second_score FROM {pairs} WHERE left_id BETWEEN {first} AND {last} \
         ), winners AS (SELECT * FROM ranked WHERE rn=1) \
         SELECT l.__matching_row_id, {map_key}, l.__source_rows, w.right_id, w.target_identity, w.outputs, w.score, \
         coalesce(w.candidate_count,0), CASE WHEN l.__source_conflict THEN 'source_conflict' WHEN w.right_id IS NULL THEN 'unmatched' \
         WHEN w.score < {threshold} THEN 'below_threshold' WHEN w.second_score >= {threshold} AND w.score-w.second_score < 0.03 THEN 'ambiguous' ELSE 'proposed' END \
         FROM {lt} l LEFT JOIN winners w ON l.__matching_row_id=w.left_id WHERE l.__matching_row_id BETWEEN {first} AND {last};          UPDATE __dwh_match_m_{run_id} SET left_processed={last} WHERE left_processed={first}-1;"
    );
    // Commit both evidence and LEFT result rows atomically. Errors roll back,
    // so a caller can retry the same batch without duplicate row identities.
    db.with_conn(|conn| {
        conn.execute_batch("BEGIN TRANSACTION;").map_err(|e| e.to_string())?;
        if let Err(e) = conn.execute_batch(&work) {
            let _ = conn.execute_batch("ROLLBACK;");
            return Err(e.to_string());
        }
        conn.execute_batch("COMMIT;").map_err(|e| e.to_string())
    })
}
