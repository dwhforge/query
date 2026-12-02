//! Bounded processing over already-acquired complete DuckDB snapshots.
//!
//! A future `dwhforge-matching` adapter replaces this comparison executor,
//! not the SQL source acquisition, review/publication, or UI progress protocol.
use crate::DbSession;
use std::sync::Arc;
use crate::key_match::{CandidateSearch, FuzzyPair, KeyMatchOptions, MatchPolicy, MatchRecord};
use super::retrieve::{MatchingCandidateScore, MatchingSourceRow, MatchingTargetRow};
use super::types::MatchingPlan;
use super::scoring_sql::{hard_predicate, score_expression, norm};
use crate::matching_dataset::{DatasetMatchingRequest, DatasetMatchingPage, DatasetMatchRow};
use dwh_pipeline::quote_ident;

const TOP_K: u64 = 30;

/// Algorithm boundary. Only typed results cross this interface; SQL belongs
/// exclusively to the current DwhMatchingExecutor implementation. In particular
/// non-SQL matchers may prepare indexes and run models without expressing them
/// as DuckDB predicates. The Host owns data acquisition and Review decisions.
#[derive(Clone, Debug)]
pub(crate) struct VerifiedCandidate {
    pub target_identity: String,
    pub outputs: String,
    pub score: f64,
}

/// Run-bound prepared compute handle. A future implementation can retain
/// RIGHT indexes, projections and model state behind this object; nothing in
/// this contract requires SQL generation or a global stateless singleton.
pub(crate) trait PreparedMatchingRun: Send + Sync {
    fn evaluate_batch(&self, db: &DbSession, threshold: f64,
                      first: u64, last: u64) -> Result<(),String>;
    fn candidates(&self, db: &DbSession, left_id: i64,
                  page: u64, page_size: u64) -> Result<DatasetMatchingPage,String>;
    fn verify_candidate(&self, db: &DbSession, left_id: i64,
                        right_id: i64) -> Result<Option<VerifiedCandidate>,String>;
}

pub(crate) trait MatchingExecutor: Send + Sync {
    /// Native (non-SQL) entry points; all callers select the same executor.
    /// Policies are explicit, so Join typo guards and dictionary label scoring
    /// do not silently change when the engine implementation changes.
    fn normalize_native_label(&self, label: &str) -> String;
    fn match_native_keys(&self, left: &[MatchRecord], right: &[MatchRecord],
                         options: KeyMatchOptions, policy: MatchPolicy, search: CandidateSearch)
        -> Vec<FuzzyPair>;
    fn score_join_tuple(&self, left: &[Option<String>], right: &[Option<String>])
        -> (Option<f64>, Vec<Option<f64>>);
    fn score_advanced_pair(&self, plan: &MatchingPlan, src: &MatchingSourceRow,
                           target: &MatchingTargetRow)
        -> Result<Option<MatchingCandidateScore>, String>;
    /// Prepare one run over full, already-acquired LEFT/RIGHT datasets.
    fn prepare(&self, db: &DbSession, run_id: &str, req: &DatasetMatchingRequest,
               lt: &str, rt: &str) -> Result<(), String>;
    /// Materialize one authoritative grouped LEFT input from acquired raw rows.
    fn prepare_left(&self, db: &DbSession, raw: &str, lt: &str,
                    plan: &MatchingPlan, left_fields: &[String]) -> Result<(), String>;
    fn estimate(&self, db: &DbSession, lt: &str, rt: &str,
                req: &DatasetMatchingRequest, sample_sizes: (u64,u64)) -> Result<u64,String>;
    fn open_run(&self, run_id: &str, plan: &MatchingPlan)
        -> Result<Box<dyn PreparedMatchingRun>,String>;
}

pub(crate) const PREPARED_LIMIT:usize=16;
pub(crate) fn prepared_run(db:&DbSession,run_id:&str,plan:&MatchingPlan)->Result<Arc<dyn PreparedMatchingRun>,String>{
    let mut cache=db.prepared_matching.lock().map_err(|_|"prepared Matching registry poisoned")?;
    if let Some((saved,handle))=cache.get(run_id){
        if saved!=plan {return Err("Matching plan changed within prepared run".into());}
        return Ok(Arc::clone(handle));
    }
    if cache.len()>=PREPARED_LIMIT {return Err("prepared Matching limit exceeded: discard unused runs".into());}
    let handle:Arc<dyn PreparedMatchingRun>=Arc::from(matching_executor().open_run(run_id,plan)?);
    cache.insert(run_id.into(),(plan.clone(),Arc::clone(&handle)));
    Ok(handle)
}
pub(crate) fn release_prepared_run(db:&DbSession,run_id:&str){
    if let Ok(mut cache)=db.prepared_matching.lock(){cache.remove(run_id);}
}

pub(crate) struct DwhMatchingExecutor;
static SQL_EXECUTOR: DwhMatchingExecutor = DwhMatchingExecutor;
pub(crate) fn matching_executor() -> &'static dyn MatchingExecutor { &SQL_EXECUTOR }

impl MatchingExecutor for DwhMatchingExecutor {
    fn normalize_native_label(&self, label: &str) -> String { super::native::normalize_label(label) }
    fn match_native_keys(&self, left: &[MatchRecord], right: &[MatchRecord],
                         options: KeyMatchOptions, policy: MatchPolicy, search: CandidateSearch)
        -> Vec<FuzzyPair> {
        super::native::native_match_keys(left, right, options, policy, search)
    }
    fn score_join_tuple(&self, left: &[Option<String>], right: &[Option<String>])
        -> (Option<f64>, Vec<Option<f64>>) {
        super::native::native_score_key_tuple(left, right)
    }
    fn score_advanced_pair(&self, plan: &MatchingPlan, src: &MatchingSourceRow,
                           target: &MatchingTargetRow)
        -> Result<Option<MatchingCandidateScore>, String> {
        super::native::native_matching_pair_evidence(plan, src, target)
    }

    fn prepare_left(&self, db: &DbSession, raw: &str, lt: &str,
                    plan: &MatchingPlan, left_fields: &[String]) -> Result<(), String> {
        let key_json = json_values("l", &plan.map_key_fields);
        let evidence_fields = plan.comparisons.iter()
            .filter(|c| c.role != super::types::MatchingFieldRole::ReferenceContext)
            .map(|c| norm("l", &c.source_field, plan)).collect::<Vec<_>>().join(", ");
        let evidence_json = format!("CAST(to_json(list_value({evidence_fields})) AS VARCHAR)");
        let select = left_fields.iter().map(|s| quote_ident(s)).collect::<Vec<_>>().join(", ");
        db.with_conn(|conn| conn.execute_batch(&format!(
            "CREATE TEMP TABLE {lt} AS WITH keyed AS (
                SELECT l.*, row_number() OVER (PARTITION BY {key_json} ORDER BY {key_json}) AS __key_rank,
                  count(*) OVER (PARTITION BY {key_json}) AS __source_rows,
                  min({evidence_json}) OVER (PARTITION BY {key_json}) AS __evidence_min,
                  max({evidence_json}) OVER (PARTITION BY {key_json}) AS __evidence_max
                FROM {raw} l
             ) SELECT row_number() OVER () AS __matching_row_id, {select}, __source_rows,
                 (__evidence_min IS DISTINCT FROM __evidence_max) AS __source_conflict
                 FROM keyed WHERE __key_rank=1"
        )).map_err(|e| e.to_string()))
    }
    fn prepare(&self, db: &DbSession, run_id: &str, req: &DatasetMatchingRequest,
               lt: &str, rt: &str) -> Result<(), String> {
        let right_total: i64 = db.with_conn(|c| c.query_row(
            &format!("SELECT count(*) FROM {rt}"), [], |r| r.get(0)).map_err(|e| e.to_string()))?;
        let score = score_expression(&req.plan);
        let hard = hard_predicate(&req.plan);
        let target = json_values("r", &req.plan.target_identity_fields);
        let output = json_values("r", &req.plan.outputs);
        let source_key = json_values("l", &req.plan.map_key_fields);
        let plan_json = serde_json::to_string(&req.plan).map_err(|e| e.to_string())?.replace("'", "''");
        let pairs = format!("__dwh_match_p_{run_id}");
        let results = format!("__dwh_match_s_{run_id}");
        let meta = format!("__dwh_match_m_{run_id}");
        db.with_conn(|conn| conn.execute_batch(&format!(
            "CREATE TEMP TABLE {pairs} AS SELECT l.__matching_row_id AS left_id, r.__matching_row_id AS right_id, {target} AS target_identity, {output} AS outputs, CAST({score} AS DOUBLE) AS score, 0::BIGINT AS candidate_count, 0::BIGINT AS above_count FROM {lt} l JOIN {rt} r ON {hard} WHERE FALSE; \
             CREATE TEMP TABLE {results} AS SELECT l.__matching_row_id AS left_id, {source_key} AS map_key, l.__source_rows AS source_rows, NULL::BIGINT AS right_id, NULL::VARCHAR AS target_identity, NULL::VARCHAR AS outputs, NULL::DOUBLE AS score, 0::BIGINT AS alternatives, 'unmatched'::VARCHAR AS state FROM {lt} l WHERE FALSE; \
             CREATE TEMP TABLE {meta} (plan_json VARCHAR, minimum_score DOUBLE, batch_budget BIGINT, left_processed BIGINT, right_total BIGINT); \
             INSERT INTO {meta} VALUES ('{plan_json}', {}, {}, 0, {right_total}); \
             CREATE TEMP TABLE __dwh_match_d_{run_id} (left_id BIGINT PRIMARY KEY, right_id BIGINT, action VARCHAR NOT NULL);",
            req.minimum_score, req.max_candidate_pairs
        )).map_err(|e| e.to_string()))
    }
    fn estimate(&self, db: &DbSession, lt: &str, rt: &str,
                req: &DatasetMatchingRequest, sample_sizes: (u64,u64)) -> Result<u64,String> {
        let (left_n,right_n) = sample_sizes;
        let left = if req.sample_percent == 100 { format!("{lt} l") } else {
            let key = json_values("l", &req.plan.map_key_fields);
            format!("(SELECT * FROM {lt} l ORDER BY hash({key}), l.__matching_row_id LIMIT {left_n}) l")
        };
        let right = if req.right_sample_percent == 100 { format!("{rt} r") } else {
            let key = json_values("r", &req.plan.target_identity_fields);
            format!("(SELECT * FROM {rt} r ORDER BY hash({key}), r.__matching_row_id LIMIT {right_n}) r")
        };
        let hard = hard_predicate(&req.plan);
        let sql = format!("SELECT count(*) FROM (SELECT 1 FROM {left} JOIN {right} ON ({hard}) AND NOT l.__source_conflict LIMIT {}) counted", req.max_candidate_pairs + 1);
        let count: i64 = db.with_conn(|conn| conn.query_row(&sql, [], |row| row.get(0)).map_err(|e| e.to_string()))?;
        u64::try_from(count).map_err(|e| e.to_string())
    }
    fn open_run(&self, run_id: &str, plan: &MatchingPlan)
        -> Result<Box<dyn PreparedMatchingRun>,String> {
        Ok(Box::new(SqlPreparedRun { run_id: run_id.to_owned(), plan: plan.clone() }))
    }
}

struct SqlPreparedRun { run_id: String, plan: MatchingPlan }
impl PreparedMatchingRun for SqlPreparedRun {
    fn evaluate_batch(&self, db: &DbSession, threshold: f64,
                      first: u64, last: u64) -> Result<(),String> {
        score_left_batch(db, &self.run_id, &self.plan, threshold, first, last)
    }
    fn candidates(&self, db: &DbSession, left_id: i64,
                  page: u64, page_size: u64) -> Result<DatasetMatchingPage,String> {
        let run_id = &self.run_id;
        let plan = &self.plan;
        let offset = page.checked_mul(page_size).ok_or("page overflow")?;
        let pairs = format!("__dwh_match_p_{run_id}");
        let total: i64 = db.with_conn(|conn| conn.query_row(
            &format!("SELECT coalesce(max(candidate_count),0) FROM {pairs} WHERE left_id={left_id}"),
            [], |r| r.get(0)).map_err(|e| e.to_string()))?;
        let sql = format!("{} ORDER BY score DESC, right_id LIMIT {page_size} OFFSET {offset}",
                          candidate_scan_sql(run_id, plan, left_id));
        let rows = db.with_conn(|conn| {
            let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
            let rows = stmt.query_map([], |r| Ok(DatasetMatchRow {
                left_id:r.get(0)?, map_key:r.get(1)?, source_rows:r.get::<_,i64>(2)? as u64,
                right_id:r.get(3)?, target_identity:r.get(4)?, outputs:r.get(5)?,
                score:r.get(6)?, alternatives:r.get::<_,i64>(7)? as u64, state:r.get(8)?
            })).map_err(|e| e.to_string())?;
            rows.collect::<Result<Vec<_>,_>>().map_err(|e| e.to_string())
        })?;
        Ok(DatasetMatchingPage { rows, page, page_size, total: u64::try_from(total).map_err(|e| e.to_string())? })
    }
    fn verify_candidate(&self, db: &DbSession, left_id: i64,
                        right_id: i64) -> Result<Option<VerifiedCandidate>,String> {
        let run_id = &self.run_id;
        let plan = &self.plan;
        let sql = format!("SELECT target_identity,outputs,score FROM ({}) evidence WHERE right_id={right_id}",
                          candidate_scan_sql(run_id, plan, left_id));
        db.with_conn(|conn| {
            let mut stmt=conn.prepare(&sql).map_err(|e|e.to_string())?;
            let rows=stmt.query_map([],|r| Ok(VerifiedCandidate {
                target_identity:r.get(0)?, outputs:r.get(1)?, score:r.get(2)?
            })).map_err(|e|e.to_string())?;
            let all=rows.collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?;
            if all.len()>1 { return Err("duplicate RIGHT identity in verified candidate evidence".into()); }
            Ok(all.into_iter().next())
        })
    }
}

/// Shared SQL implementation of candidate enumeration. This is the only
/// executable scoring contract for the current Dataset Matching strategy.
/// Exact RIGHT coverage is defined by the persisted snapshot, not UI pages.
/// The query is also used to authorize tail candidates outside retained Top-K.
fn candidate_scan_sql(run_id: &str, plan: &MatchingPlan, left_id: i64) -> String {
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
fn score_left_batch(db: &DbSession, run_id: &str, plan: &MatchingPlan, threshold: f64, first: u64, last: u64) -> Result<(), String> {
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
