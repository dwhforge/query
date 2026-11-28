//! Fuzzy join-key suggestions for Join Lens Auto.
//!
//! Shared Rust matching scores unmatched left keys against right keys.
//! Suggestions are explicit From→To
//! candidates for a KeyMap — Join ON is never rewritten.
//!
//! Keys that fail the cutoff stay in `leftover_*` so the user can discuss them
//! with an LLM. Case/trim-only differences are excluded (that is NormalizeKey).

use crate::arrow_json::{array_value_to_json, map_arrow_type};
use crate::compile::compile_ctes_for_execution;
use crate::key_match::{
    match_keys, score_key_tuple, CandidateSearch, FuzzyPair, KeyMatchOptions, MatchPolicy, MatchRecord,
};
use crate::preview::ColumnMetadata;
use crate::session::DbSession;
use duckdb::params;
use dwh_pipeline::{
    cte_name, escape_sql_string, quote_ident, CompiledCtes, ConnectionDef, TransformationStep,
    Workspace,
};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::HashSet;
use ts_rs::TS;

const SCORE_CUTOFF: f64 = 0.88;
const KEY_SCAN_CAP: usize = 200;
const MAX_SUGGESTIONS: usize = 40;
const MAX_KEY_CHARS: usize = 200;
const CONTEXT_SAMPLE_KEYS: usize = 25;
const CONTEXT_SIDE_COLS: usize = 6;
const CONTEXT_MAP_ENTRIES: usize = 40;
const CONTEXT_VALUE_CHARS: usize = 80;

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
pub struct FuzzyFieldSample {
    pub name: String,
    pub value: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
pub struct FuzzyKeySample {
    pub key: String,
    pub fields: Vec<FuzzyFieldSample>,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
pub struct FuzzyAliasExample {
    pub map_id: String,
    pub map_name: String,
    pub from: String,
    pub to: String,
}

/// Domain context packed for the leftover LLM chat (not used by fuzzy scoring).
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
pub struct FuzzyChatContext {
    pub left_query_id: String,
    pub left_query_name: String,
    pub right_query_id: String,
    pub right_query_name: String,
    /// Short step summary of the left join input (loads / filters / …).
    pub left_lineage: String,
    pub right_lineage: String,
    pub left_columns: Vec<ColumnMetadata>,
    pub right_columns: Vec<ColumnMetadata>,
    /// One sample row (key + neighbor cols) per leftover key, capped.
    pub leftover_left_samples: Vec<FuzzyKeySample>,
    pub leftover_right_samples: Vec<FuzzyKeySample>,
    /// Existing KeyMap From→To rows the model may treat as domain examples.
    pub existing_aliases: Vec<FuzzyAliasExample>,
    /// Distinct right-side key values Auto/LLM may use as To (incl. already-matched).
    #[serde(default)]
    pub right_to_universe: Vec<String>,
    /// True when prompt-side lists were truncated for size.
    #[serde(default)]
    pub context_truncated: bool,
    /// Sibling name/label per Join key (same maps used for fuzzy-by-name).
    /// Lets LLM-queued pairs keep `from_name` / `to_name` attrs on Write (ADR-0028/0042).
    #[serde(default)]
    #[ts(type = "Record<string, string>")]
    pub left_key_labels: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    #[ts(type = "Record<string, string>")]
    pub right_key_labels: std::collections::BTreeMap<String, String>,
}

impl Default for FuzzyChatContext {
    fn default() -> Self {
        Self {
            left_query_id: String::new(),
            left_query_name: String::new(),
            right_query_id: String::new(),
            right_query_name: String::new(),
            left_lineage: String::new(),
            right_lineage: String::new(),
            left_columns: vec![],
            right_columns: vec![],
            leftover_left_samples: vec![],
            leftover_right_samples: vec![],
            existing_aliases: vec![],
            right_to_universe: vec![],
            context_truncated: false,
            left_key_labels: Default::default(),
            right_key_labels: Default::default(),
        }
    }
}

/// Presence on the existing Suggest command opts into read-only full-tuple
/// retrieval, not legacy Auto's per-column/composite-slot remapping policy.
#[derive(Serialize, Deserialize, Debug, Clone, Default, TS)]
#[serde(deny_unknown_fields)]
pub struct JoinTupleRequest {
    /// Exact left tuple in Join ON order. None searches bounded unmatched left
    /// tuples; Some (including NULL parts) restricts SQL before sampling.
    #[serde(default)]
    #[ts(optional)]
    pub source_parts: Option<Vec<Option<String>>>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
pub struct JoinTupleValue {
    pub parts: Vec<Option<String>>,
    #[ts(type = "number")]
    pub occurrences: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
pub struct JoinTupleCandidate {
    /// Index into tuple_report.right_universe, never a display-string identity.
    #[ts(type = "number")]
    pub right_index: usize,
    /// Equal-weight mean of ALL aligned fields. None means at least one field
    /// exceeds the shared matcher's length bound; candidate is still pickable.
    #[ts(type = "number | null")]
    pub score: Option<f64>,
    pub field_scores: Vec<Option<f64>>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
pub struct JoinTupleSource {
    pub source: JoinTupleValue,
    /// Every bounded right candidate, score-descending, then tuple-ascending.
    /// Includes low-scoring alternatives and already-matched right tuples.
    pub candidates: Vec<JoinTupleCandidate>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
pub struct JoinTupleReport {
    pub left_on: Vec<String>,
    pub right_on: Vec<String>,
    pub sources: Vec<JoinTupleSource>,
    /// Distinct real right tuples in deterministic NULL-first tuple order.
    /// Parts are never joined/split; NULL, empty, and literal ∅ stay distinct.
    pub right_universe: Vec<JoinTupleValue>,
    /// Left totals are scoped to source_parts when supplied, unmatched otherwise.
    #[ts(type = "number")]
    pub left_distinct_total: u64,
    #[ts(type = "number")]
    pub left_occurrences_total: u64,
    #[ts(type = "number")]
    pub right_distinct_total: u64,
    #[ts(type = "number")]
    pub right_occurrences_total: u64,
    pub left_truncated: bool,
    pub right_truncated: bool,
    #[ts(type = "number")]
    pub tuple_cap: usize,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
pub struct JoinKeyFuzzySuggest {
    pub host_query_id: String,
    #[ts(type = "number")]
    pub join_step_index: usize,
    pub left_on: Vec<String>,
    pub right_on: Vec<String>,
    /// Similarity metric; implemented by the shared Rust matcher.
    pub metric: String,
    pub score_cutoff: f64,
    pub suggestions: Vec<FuzzyPair>,
    /// Unmatched left keys with no accepted suggestion (chat input).
    pub leftover_left: Vec<String>,
    pub leftover_right: Vec<String>,
    #[ts(type = "number")]
    pub scanned_left: u64,
    #[ts(type = "number")]
    pub scanned_right: u64,
    #[ts(type = "number")]
    pub unmatched_left_total: u64,
    #[ts(type = "number")]
    pub unmatched_right_total: u64,
    /// Distinct unmatched keys exceeded the scan cap.
    pub truncated: bool,
    /// When set, Auto did not score (e.g. composite join keys).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub disabled_reason: Option<String>,
    pub chat_context: FuzzyChatContext,
    /// Authoritative retrieval result in tuple mode. Legacy scalar suggestion /
    /// leftover/count fields are not populated in this mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tuple_report: Option<JoinTupleReport>,
}

/// Load a bounded, counted tuple universe without encoding parts into a string.
/// Window totals are evaluated after grouping but before LIMIT, so duplicates
/// never consume candidate slots or hide truncation.
fn load_tuple_universe(
    db: &DbSession,
    compiled: &CompiledCtes,
    cte: &str,
    columns: &[String],
    predicate: &str,
) -> Result<(Vec<JoinTupleValue>, u64, u64), String> {
    let fields = columns
        .iter()
        .map(|column| format!("CAST(t.{} AS VARCHAR)", quote_ident(column)))
        .collect::<Vec<_>>()
        .join(", ");
    let positions = (1..=columns.len())
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let order = (1..=columns.len())
        .map(|i| format!("{i} ASC NULLS FIRST"))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = compiled.wrap_select(&format!(
        "SELECT {fields}, count(*)::BIGINT AS occurrences,\n\
         count(*) OVER ()::BIGINT AS distinct_total,\n\
         sum(count(*)) OVER ()::BIGINT AS occurrences_total\n\
         FROM {cte} t WHERE {predicate}\n\
         GROUP BY {positions} ORDER BY {order} LIMIT {KEY_SCAN_CAP}"
    ));
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let mut rows = stmt.query(params![]).map_err(|e| e.to_string())?;
        let mut tuples = Vec::new();
        let mut distinct_total = 0;
        let mut occurrences_total = 0;
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let parts = (0..columns.len())
                .map(|i| row.get::<_, Option<String>>(i))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            let occurrences: i64 = row.get(columns.len()).map_err(|e| e.to_string())?;
            distinct_total = row
                .get::<_, i64>(columns.len() + 1)
                .map_err(|e| e.to_string())? as u64;
            occurrences_total = row
                .get::<_, i64>(columns.len() + 2)
                .map_err(|e| e.to_string())? as u64;
            tuples.push(JoinTupleValue {
                parts,
                occurrences: occurrences as u64,
            });
        }
        Ok((tuples, distinct_total, occurrences_total))
    })
}

fn join_key_fuzzy_suggest_tuple(
    db: &DbSession,
    compiled: &CompiledCtes,
    left_cte: &str,
    right_cte: &str,
    host_query_id: &str,
    join_step_index: usize,
    left_on: &[String],
    right_on: &[String],
    request: JoinTupleRequest,
) -> Result<JoinKeyFuzzySuggest, String> {
    let predicate = if let Some(parts) = request.source_parts {
        if parts.len() != left_on.len() {
            return Err(format!(
                "tuple.source_parts must have {} parts in Join ON order",
                left_on.len()
            ));
        }
        left_on
            .iter()
            .zip(parts)
            .map(|(column, part)| {
                let value = part
                    .map(|value| format!("'{}'", escape_sql_string(&value)))
                    .unwrap_or_else(|| "NULL".into());
                format!(
                    "CAST(t.{} AS VARCHAR) IS NOT DISTINCT FROM {value}",
                    quote_ident(column)
                )
            })
            .collect::<Vec<_>>()
            .join(" AND ")
    } else {
        // Standard equality mirrors Join NULL behavior: NULL-bearing left
        // tuples remain unmatched, even if a right tuple has the same NULLs.
        let equal = left_on
            .iter()
            .zip(right_on)
            .map(|(left, right)| {
                format!(
                    "t.{} = r.{}",
                    quote_ident(left),
                    quote_ident(right)
                )
            })
            .collect::<Vec<_>>()
            .join(" AND ");
        format!("NOT EXISTS (SELECT 1 FROM {right_cte} r WHERE {equal})")
    };
    let (left, left_distinct_total, left_occurrences_total) =
        load_tuple_universe(db, compiled, left_cte, left_on, &predicate)?;
    let (right_universe, right_distinct_total, right_occurrences_total) =
        load_tuple_universe(db, compiled, right_cte, right_on, "TRUE")?;
    let sources = left
        .into_iter()
        .map(|source| {
            let mut candidates: Vec<_> = right_universe
                .iter()
                .enumerate()
                .map(|(right_index, target)| {
                    let (score, field_scores) = score_key_tuple(&source.parts, &target.parts);
                    JoinTupleCandidate {
                        right_index,
                        score,
                        field_scores,
                    }
                })
                .collect();
            candidates.sort_by(|a, b| {
                b.score
                    .partial_cmp(&a.score)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(a.right_index.cmp(&b.right_index))
            });
            JoinTupleSource { source, candidates }
        })
        .collect::<Vec<_>>();
    let left_truncated = left_distinct_total > sources.len() as u64;
    let right_truncated = right_distinct_total > right_universe.len() as u64;
    Ok(JoinKeyFuzzySuggest {
        host_query_id: host_query_id.into(),
        join_step_index,
        left_on: left_on.to_vec(),
        right_on: right_on.to_vec(),
        metric: "mean_field_jaro_winkler_similarity".into(),
        score_cutoff: SCORE_CUTOFF,
        suggestions: vec![],
        leftover_left: vec![],
        leftover_right: vec![],
        scanned_left: 0,
        scanned_right: 0,
        unmatched_left_total: 0,
        unmatched_right_total: 0,
        truncated: left_truncated || right_truncated,
        disabled_reason: None,
        chat_context: FuzzyChatContext::default(),
        tuple_report: Some(JoinTupleReport {
            left_on: left_on.to_vec(),
            right_on: right_on.to_vec(),
            sources,
            right_universe,
            left_distinct_total,
            left_occurrences_total,
            right_distinct_total,
            right_occurrences_total,
            left_truncated,
            right_truncated,
            tuple_cap: KEY_SCAN_CAP,
        }),
    })
}

/// Suggest left→right alias pairs for keys that do not already match exactly.
///
/// `key_index`: which Join ON column to score when `left_on.len() > 1`
/// ([ADR-0024](../../../docs/adr/0024-keymap-composite.md) per-column mode).
/// `None` / `Some(0)` for single-key Joins. Out of range → error.
pub fn join_key_fuzzy_suggest(
    db: &DbSession,
    workspace: &Workspace,
    connections: &[ConnectionDef],
    sources: &[dwh_pipeline::SourceDef],
    host_query_id: &str,
    join_step_index: usize,
) -> Result<JoinKeyFuzzySuggest, String> {
    join_key_fuzzy_suggest_on(
        db,
        workspace,
        connections,
        sources,
        host_query_id,
        join_step_index,
        None,
        None,
        None,
    )
}

/// Like [`join_key_fuzzy_suggest`] with explicit Join key index (per-column) or composite-map mode.
pub fn join_key_fuzzy_suggest_on(
    db: &DbSession,
    workspace: &Workspace,
    connections: &[ConnectionDef],
    sources: &[dwh_pipeline::SourceDef],
    host_query_id: &str,
    join_step_index: usize,
    key_index: Option<usize>,
    composite_indices: Option<Vec<usize>>,
    composite_fuzzy_slot: Option<usize>,
) -> Result<JoinKeyFuzzySuggest, String> {
    join_key_fuzzy_suggest_with_tuple(
        db,
        workspace,
        connections,
        sources,
        host_query_id,
        join_step_index,
        key_index,
        composite_indices,
        composite_fuzzy_slot,
        None,
    )
}

/// Existing Auto API plus optional full-tuple retrieval. Modes are mutually
/// exclusive so old callers cannot accidentally change remapping semantics.
pub fn join_key_fuzzy_suggest_with_tuple(
    db: &DbSession,
    workspace: &Workspace,
    connections: &[ConnectionDef],
    sources: &[dwh_pipeline::SourceDef],
    host_query_id: &str,
    join_step_index: usize,
    key_index: Option<usize>,
    composite_indices: Option<Vec<usize>>,
    composite_fuzzy_slot: Option<usize>,
    tuple: Option<JoinTupleRequest>,
) -> Result<JoinKeyFuzzySuggest, String> {
    if tuple.is_some()
        && (key_index.is_some() || composite_indices.is_some() || composite_fuzzy_slot.is_some())
    {
        return Err("tuple mode cannot be combined with legacy key_index/composite options".into());
    }
    let resolved = db.prepare_workspace(workspace, connections)?;
    let host = resolved
        .query(host_query_id)
        .ok_or_else(|| format!("missing host query '{host_query_id}'"))?;
    if join_step_index >= host.steps.len() {
        return Err(format!(
            "join_step_index {join_step_index} out of range for query '{host_query_id}'"
        ));
    }
    let TransformationStep::Join {
        right_query_id,
        left_on,
        right_on,
        ..
    } = &host.steps[join_step_index]
    else {
        return Err(format!(
            "step {join_step_index} of '{host_query_id}' is not a Join"
        ));
    };
    if left_on.is_empty() || left_on.len() != right_on.len() {
        return Err("Join: left_on/right_on must be non-empty and same length".into());
    }
    if join_step_index == 0 {
        return Err("Join cannot be the first step (no left input)".into());
    }
    let right_query_id = right_query_id.compiler_id()?;
    let rq = resolved
        .query(right_query_id)
        .ok_or_else(|| format!("missing right query '{right_query_id}'"))?;
    if rq.steps.is_empty() {
        return Err(format!("right query '{right_query_id}' has no steps"));
    }
    let left_cte = cte_name(host_query_id, join_step_index - 1);
    let right_cte = cte_name(right_query_id, rq.steps.len() - 1);
    let compiled = compile_ctes_for_execution(db, &resolved, connections, sources, host_query_id)?;
    if let Some(request) = tuple {
        return join_key_fuzzy_suggest_tuple(
            db,
            &compiled,
            &left_cte,
            &right_cte,
            host_query_id,
            join_step_index,
            left_on,
            right_on,
            request,
        );
    }
    let left_query_name = host.name.clone();
    let right_query_name = rq.name.clone();
    let right_query_id = right_query_id.to_string();
    let left_on = left_on.clone();
    let right_on = right_on.clone();
    let left_lineage = summarize_lineage(&host.steps[..join_step_index]);
    let right_lineage = summarize_lineage(&rq.steps);
    let left_columns = describe_cte(db, &compiled, &left_cte).unwrap_or_default();
    let right_columns = describe_cte(db, &compiled, &right_cte).unwrap_or_default();
    let existing_aliases = collect_alias_examples(workspace);

    // Composite-map mode ([ADR-0024]): exact on non-fuzzy cols + fuzzy on primary slot.
    if let Some(indices) = composite_indices.as_ref() {
        if indices.len() >= 2 {
            return join_key_fuzzy_suggest_composite(
                db,
                workspace,
                host_query_id,
                join_step_index,
                &compiled,
                &left_cte,
                &right_cte,
                &left_on,
                &right_on,
                left_query_name,
                right_query_name,
                right_query_id,
                left_lineage,
                right_lineage,
                left_columns,
                right_columns,
                existing_aliases,
                indices,
                composite_fuzzy_slot.unwrap_or(0),
            );
        }
    }

    // Per-column mode on composite Join ([ADR-0024]). No glued " · " From values.
    let key_i = if left_on.len() == 1 {
        0usize
    } else {
        match key_index {
            Some(i) if i < left_on.len() => i,
            Some(i) => {
                return Err(format!(
                    "key_index {i} out of range for Join with {} keys",
                    left_on.len()
                ));
            }
            None => {
                return Ok(JoinKeyFuzzySuggest {
                    tuple_report: None,
                    host_query_id: host_query_id.to_string(),
                    join_step_index,
                    left_on: left_on.clone(),
                    right_on: right_on.clone(),
                    metric: "jaro_winkler_similarity".into(),
                    score_cutoff: SCORE_CUTOFF,
                    suggestions: vec![],
                    leftover_left: vec![],
                    leftover_right: vec![],
                    scanned_left: 0,
                    scanned_right: 0,
                    unmatched_left_total: 0,
                    unmatched_right_total: 0,
                    truncated: false,
                    disabled_reason: Some(format!(
                        "This Join has {} keys ({}). Choose per-column Suggest (which key to remap) or composite-map mode — do not glue columns into one From.",
                        left_on.len(),
                        left_on.join(", ")
                    )),
                    chat_context: FuzzyChatContext {
                        left_query_id: host_query_id.to_string(),
                        left_query_name,
                        right_query_id,
                        right_query_name,
                        left_lineage,
                        right_lineage,
                        left_columns,
                        right_columns,
                        leftover_left_samples: vec![],
                        leftover_right_samples: vec![],
                        existing_aliases,
                        right_to_universe: vec![],
                        context_truncated: false,
                        left_key_labels: Default::default(),
                        right_key_labels: Default::default(),
                    },
                });
            }
        }
    };
    let left_key_cols = vec![left_on[key_i].clone()];
    let right_key_cols = vec![right_on[key_i].clone()];

    let lkey = key_expr("l", &left_key_cols);
    let rkey = key_expr("r", &right_key_cols);

    let left_keys_sql = format!(
        "SELECT DISTINCT {lkey} AS k FROM {left_cte} l\n\
         WHERE {lkey} IS NOT NULL AND length(trim({lkey})) > 0"
    );
    let right_keys_sql = format!(
        "SELECT DISTINCT {rkey} AS k FROM {right_cte} r\n\
         WHERE {rkey} IS NOT NULL AND length(trim({rkey})) > 0"
    );
    let counts_sql = compiled.wrap_select(&format!(
        "SELECT\n\
           (SELECT count(*) FROM ({left_keys_sql}) lk ANTI JOIN ({right_keys_sql}) rk USING (k))::BIGINT,\n\
           (SELECT count(*) FROM ({right_keys_sql}) rk ANTI JOIN ({left_keys_sql}) lk USING (k))::BIGINT"
    ));
    let (unmatched_left_total, unmatched_right_total) = query_pair_counts(db, &counts_sql)?;

    // From = unmatched left. To candidates = ALL distinct right keys (incl. ones that
    // already match other left rows) — alias maps are many-to-one.
    let keys_sql = compiled.wrap_select(&format!(
        "SELECT side, k FROM (\n\
           SELECT 'left' AS side, k FROM ({left_keys_sql}) lk\n\
           ANTI JOIN ({right_keys_sql}) rk USING (k)\n\
           ORDER BY k LIMIT {cap}\n\
         ) only_left\n\
         UNION ALL\n\
         SELECT side, k FROM (\n\
           SELECT 'right' AS side, k FROM ({right_keys_sql}) rk\n\
           ORDER BY k LIMIT {cap}\n\
         ) all_right\n\
         UNION ALL\n\
         SELECT side, k FROM (\n\
           SELECT 'unmatched_right' AS side, k FROM ({right_keys_sql}) rk\n\
           ANTI JOIN ({left_keys_sql}) lk USING (k)\n\
           ORDER BY k LIMIT {cap}\n\
         ) only_right",
        cap = KEY_SCAN_CAP
    ));
    let (mut left_keys, mut right_to_candidates, mut unmatched_right_keys) =
        query_three_side_keys(db, &keys_sql)?;
    let truncated = unmatched_left_total > left_keys.len() as u64
        || unmatched_right_total > unmatched_right_keys.len() as u64;

    // Fuzzy JoinKeyTypos already refuses pairs with min_len < 3 (noise). Still keep
    // short right keys (tickers like KO, GE) in the To universe / leftover for LLM
    // and manual pick — only drop overlong keys.
    let mut leftover_left = Vec::new();
    left_keys.retain(|k| {
        let n = k.trim().chars().count();
        if (3..MAX_KEY_CHARS).contains(&n) {
            true
        } else {
            leftover_left.push(k.clone());
            false
        }
    });
    right_to_candidates.retain(|k| k.trim().chars().count() < MAX_KEY_CHARS);
    unmatched_right_keys.retain(|k| k.trim().chars().count() < MAX_KEY_CHARS);

    let scanned_left = left_keys.len() as u64;
    let scanned_right = right_to_candidates.len() as u64;
    // When both sides carry a sibling name/label column, compare those labels
    // but keep Join keys (ids) in the returned pairs — id→id seed, match by name.
    let left_label_col = sibling_label_column(&left_columns, &left_on[key_i]);
    let right_label_col = sibling_label_column(&right_columns, &right_on[key_i]);
    let mut left_labs: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    let mut right_labs: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    let (left_records, right_records) =
        match (left_label_col.as_deref(), right_label_col.as_deref()) {
            (Some(ll), Some(rl)) => {
                left_labs = load_labels_for_keys(
                    db,
                    &compiled,
                    &left_cte,
                    &left_key_cols,
                    ll,
                    &left_keys,
                )?;
                right_labs = load_labels_for_keys(
                    db,
                    &compiled,
                    &right_cte,
                    &right_key_cols,
                    rl,
                    &right_to_candidates,
                )?;
                (
                    records_with_labels(&left_keys, &left_labs),
                    records_with_labels(&right_to_candidates, &right_labs),
                )
            }
            _ => (
                records_key_as_label(&left_keys),
                records_key_as_label(&right_to_candidates),
            ),
        };
    let mut suggestions = match_keys(
        &left_records,
        &right_records,
        KeyMatchOptions::default(),
        MatchPolicy::JoinKeyTypos,
        CandidateSearch::Exhaustive,
    );
    if !left_labs.is_empty() {
        for s in &mut suggestions {
            s.from_label = left_labs.get(&s.from_key).cloned();
            s.to_label = right_labs.get(&s.to_key).cloned();
        }
    }
    // Preserve Join Lens's existing cap and score-first display order.
    suggestions.truncate(MAX_SUGGESTIONS);
    suggestions.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then(a.from_key.cmp(&b.from_key))
    });
    let used_from: HashSet<&str> = suggestions.iter().map(|p| p.from_key.as_str()).collect();
    for k in left_keys {
        if !used_from.contains(k.as_str()) {
            leftover_left.push(k);
        }
    }
    // Unmatched right stays available for LLM even if some To values are reused.
    let mut leftover_right = unmatched_right_keys;
    leftover_left.sort();
    leftover_right.sort();
    leftover_left.dedup();
    leftover_right.dedup();

    const UNIVERSE_CAP: usize = 60;
    let context_truncated = right_to_candidates.len() > UNIVERSE_CAP
        || leftover_left.len() > CONTEXT_SAMPLE_KEYS
        || leftover_right.len() > CONTEXT_SAMPLE_KEYS;
    let right_to_universe: Vec<String> = right_to_candidates
        .iter()
        .take(UNIVERSE_CAP)
        .cloned()
        .collect();

    let leftover_left_samples = sample_key_rows(
        db,
        &compiled,
        &left_cte,
        &left_on,
        &leftover_left,
        &left_columns,
    )
    .unwrap_or_default();
    let leftover_right_samples = sample_key_rows(
        db,
        &compiled,
        &right_cte,
        &right_on,
        &leftover_right,
        &right_columns,
    )
    .unwrap_or_default();

    Ok(JoinKeyFuzzySuggest {
        tuple_report: None,
        host_query_id: host_query_id.to_string(),
        join_step_index,
        left_on,
        right_on,
        metric: "jaro_winkler_similarity".into(),
        score_cutoff: SCORE_CUTOFF,
        suggestions,
        leftover_left,
        leftover_right,
        scanned_left,
        scanned_right,
        unmatched_left_total,
        unmatched_right_total,
        truncated,
        disabled_reason: None,
        chat_context: FuzzyChatContext {
            left_query_id: host_query_id.to_string(),
            left_query_name,
            right_query_id,
            right_query_name,
            left_lineage,
            right_lineage,
            left_columns,
            right_columns,
            leftover_left_samples,
            leftover_right_samples,
            existing_aliases,
            right_to_universe,
            context_truncated,
            left_key_labels: left_labs.into_iter().collect(),
            right_key_labels: right_labs.into_iter().collect(),
        },
    })
}

/// Prefer a human label column for fuzzy compare when Join ON is an id.
fn sibling_label_column(columns: &[ColumnMetadata], key_col: &str) -> Option<String> {
    const CANDIDATES: &[&str] = &[
        "name",
        "label",
        "title",
        "product_name",
        "display_name",
    ];
    let key_l = key_col.trim().to_ascii_lowercase();
    for want in CANDIDATES {
        if *want == key_l {
            continue;
        }
        if let Some(c) = columns
            .iter()
            .find(|c| c.name.trim().eq_ignore_ascii_case(want))
        {
            return Some(c.name.clone());
        }
    }
    None
}

fn records_key_as_label(keys: &[String]) -> Vec<MatchRecord> {
    keys.iter()
        .map(|key| MatchRecord {
            key: key.clone(),
            label: key.clone(),
        })
        .collect()
}

fn records_with_labels(
    keys: &[String],
    labels: &std::collections::HashMap<String, String>,
) -> Vec<MatchRecord> {
    keys.iter()
        .map(|key| MatchRecord {
            key: key.clone(),
            label: labels
                .get(key)
                .cloned()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| key.clone()),
        })
        .collect()
}

/// One label per key from the CTE (first non-null label wins).
fn load_labels_for_keys(
    db: &DbSession,
    compiled: &CompiledCtes,
    cte: &str,
    key_cols: &[String],
    label_col: &str,
    keys: &[String],
) -> Result<std::collections::HashMap<String, String>, String> {
    let mut out = std::collections::HashMap::new();
    if keys.is_empty() || key_cols.is_empty() {
        return Ok(out);
    }
    let key = key_expr("t", key_cols);
    let lab = format!("CAST(t.{} AS VARCHAR)", quote_ident(label_col));
    // Chunk IN lists to keep SQL bounded.
    for chunk in keys.chunks(80) {
        let vals = values_list(&chunk.to_vec());
        let sql = compiled.wrap_select(&format!(
            "SELECT k, lab FROM (\n\
               SELECT {key} AS k, {lab} AS lab,\n\
                 row_number() OVER (PARTITION BY {key} ORDER BY 1) AS __rn\n\
               FROM {cte} t\n\
               WHERE {key} IN (SELECT * FROM (VALUES {vals}) v(k))\n\
                 AND {lab} IS NOT NULL AND length(trim({lab})) > 0\n\
             ) s\n\
             WHERE s.__rn = 1"
        ));
        db.with_conn(|conn| {
            let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
            let mut rows = stmt.query(params![]).map_err(|e| e.to_string())?;
            while let Some(row) = rows.next().map_err(|e| e.to_string())? {
                let k: String = row.get(0).map_err(|e| e.to_string())?;
                let lab: String = row.get(1).map_err(|e| e.to_string())?;
                out.entry(k).or_insert(lab);
            }
            Ok(())
        })?;
    }
    Ok(out)
}

fn key_expr(alias: &str, cols: &[String]) -> String {
    let parts: Vec<String> = cols
        .iter()
        .map(|c| format!("CAST({alias}.{} AS VARCHAR)", quote_ident(c)))
        .collect();
    if parts.len() == 1 {
        return parts[0].clone();
    }
    let null_guard = cols
        .iter()
        .map(|c| format!("{alias}.{} IS NULL", quote_ident(c)))
        .collect::<Vec<_>>()
        .join(" OR ");
    format!(
        "CASE WHEN {null_guard} THEN NULL ELSE {} END",
        parts.join(" || ' · ' || ")
    )
}

fn summarize_lineage(steps: &[TransformationStep]) -> String {
    if steps.is_empty() {
        return "(empty)".into();
    }
    let parts: Vec<String> = steps
        .iter()
        .map(|s| match s {
            TransformationStep::LoadCsv { path, path_kind: _ } => {
                format!("LoadCsv({})", short_path(path))
            }
            TransformationStep::LoadParquet { path, path_kind: _, .. } => {
                format!("LoadParquet({})", short_path(path))
            }
            TransformationStep::LoadPostgres {
                schema, table_name, .. } => format!("LoadPostgres({schema}.{table_name})"),
            TransformationStep::LoadDuckdb {
                schema, table_name, ..
            } => format!("LoadDuckdb({schema}.{table_name})"),
            TransformationStep::FromQuery { query_id } => format!("FromQuery({query_id})"),
            TransformationStep::SqlModel { .. } => "SqlModel".into(),
            TransformationStep::Filter { condition } => {
                format!("Filter({})", truncate_chars(condition, 48))
            }
            TransformationStep::SelectColumns { columns } => {
                format!("SelectColumns({})", columns.join(","))
            }
            TransformationStep::RenameColumn { from, to } => format!("Rename({from}→{to})"),
            TransformationStep::DeriveColumn { name, .. } => format!("Derive({name})"),
            TransformationStep::GroupBy { dimensions, .. } => {
                format!("GroupBy({})", dimensions.join(","))
            }
            TransformationStep::SortBy { column, .. } => format!("SortBy({column})"),
            TransformationStep::Limit { n } => format!("Limit({n})"),
            TransformationStep::Join {
                right_query_id,
                left_on,
                right_on,
                ..
            } => format!(
                "Join({right_query_id} on {}={})",
                left_on.join("+"),
                right_on.join("+")
            ),
            TransformationStep::Append { other_query_ids } => {
                format!(
                    "Append({})",
                    other_query_ids
                        .iter()
                        .map(|id| id.to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                )
            }
            TransformationStep::CustomSql { .. } => "CustomSql".into(),
            TransformationStep::NormalizeKey { columns, ops } => {
                format!("NormalizeKey({} {:?})", columns.join(","), ops)
            }
            TransformationStep::ApplyKeyMap { columns, map_id, .. } => {
                format!("ApplyKeyMap({}←{map_id})", columns.join(","))
            }
        })
        .collect();
    parts.join(" → ")
}

fn short_path(path: &str) -> String {
    let name = std::path::Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path);
    truncate_chars(name, 64)
}

fn truncate_chars(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn describe_cte(
    db: &DbSession,
    compiled: &CompiledCtes,
    cte: &str,
) -> Result<Vec<ColumnMetadata>, String> {
    let sql = compiled.wrap_select(&format!("SELECT * FROM {cte} LIMIT 0"));
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let arrow = stmt.query_arrow([]).map_err(|e| e.to_string())?;
        let schema = arrow.get_schema();
        let _batches: Vec<_> = arrow.collect();
        Ok(schema
            .fields()
            .iter()
            .map(|f| ColumnMetadata {
                name: f.name().clone(),
                col_type: map_arrow_type(f.data_type()),
            })
            .collect())
    })
}

fn pick_context_columns(all: &[ColumnMetadata], key_cols: &[String]) -> Vec<String> {
    let key_fold: HashSet<String> = key_cols.iter().map(|c| c.to_ascii_lowercase()).collect();
    let mut out: Vec<String> = key_cols.to_vec();
    for col in all {
        if out.len() >= CONTEXT_SIDE_COLS {
            break;
        }
        if key_fold.contains(&col.name.to_ascii_lowercase()) {
            continue;
        }
        out.push(col.name.clone());
    }
    if out.is_empty() {
        out.extend(all.iter().take(CONTEXT_SIDE_COLS).map(|c| c.name.clone()));
    }
    out
}

fn sample_key_rows(
    db: &DbSession,
    compiled: &CompiledCtes,
    cte: &str,
    key_cols: &[String],
    leftovers: &[String],
    columns: &[ColumnMetadata],
) -> Result<Vec<FuzzyKeySample>, String> {
    let keys: Vec<&String> = leftovers.iter().take(CONTEXT_SAMPLE_KEYS).collect();
    if keys.is_empty() || key_cols.is_empty() {
        return Ok(Vec::new());
    }
    let proj = pick_context_columns(columns, key_cols);
    if proj.is_empty() {
        return Ok(Vec::new());
    }
    let key = key_expr("t", key_cols);
    let vals = values_list(&keys.iter().map(|s| (*s).clone()).collect::<Vec<_>>());
    let inner_proj = proj
        .iter()
        .map(|c| format!("t.{} AS {}", quote_ident(c), quote_ident(c)))
        .collect::<Vec<_>>()
        .join(", ");
    let outer_proj = proj
        .iter()
        .map(|c| quote_ident(c))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = compiled.wrap_select(&format!(
        "SELECT __join_key, {outer_proj}\n\
         FROM (\n\
           SELECT {key} AS __join_key, {inner_proj},\n\
             row_number() OVER (PARTITION BY {key} ORDER BY 1) AS __rn\n\
           FROM {cte} t\n\
           WHERE {key} IN (SELECT * FROM (VALUES {vals}) v(k))\n\
         ) s\n\
         WHERE s.__rn = 1\n\
         LIMIT {CONTEXT_SAMPLE_KEYS}"
    ));
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let arrow = stmt.query_arrow([]).map_err(|e| e.to_string())?;
        let schema = arrow.get_schema();
        let batches: Vec<_> = arrow.collect();
        let names: Vec<String> = schema.fields().iter().map(|f| f.name().clone()).collect();
        let mut out = Vec::new();
        for batch in &batches {
            for row_i in 0..batch.num_rows() {
                let mut key_s = String::new();
                let mut fields = Vec::new();
                for (col_i, name) in names.iter().enumerate() {
                    let cell = array_value_to_json(batch.column(col_i).as_ref(), row_i);
                    let text = json_cell_str(&cell);
                    if name == "__join_key" {
                        key_s = text;
                    } else {
                        fields.push(FuzzyFieldSample {
                            name: name.clone(),
                            value: truncate_chars(&text, CONTEXT_VALUE_CHARS),
                        });
                    }
                }
                if !key_s.is_empty() {
                    out.push(FuzzyKeySample { key: key_s, fields });
                }
            }
        }
        Ok(out)
    })
}

fn json_cell_str(v: &JsonValue) -> String {
    match v {
        JsonValue::Null => "∅".into(),
        JsonValue::String(s) => s.clone(),
        JsonValue::Bool(b) => b.to_string(),
        JsonValue::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

fn collect_alias_examples(workspace: &Workspace) -> Vec<FuzzyAliasExample> {
    let mut out = Vec::new();
    for map in &workspace.key_maps {
        for entry in &map.entries {
            let from = entry.from_parts.join("\0");
            let to = entry.primary_to();
            if from.trim().is_empty() || to.trim().is_empty() {
                continue;
            }
            out.push(FuzzyAliasExample {
                map_id: map.id.clone().into(),
                map_name: map.name.clone(),
                from: truncate_chars(&from, CONTEXT_VALUE_CHARS),
                to: truncate_chars(&to, CONTEXT_VALUE_CHARS),
            });
            if out.len() >= CONTEXT_MAP_ENTRIES {
                return out;
            }
        }
    }
    out
}

fn values_list(keys: &[String]) -> String {
    keys.iter()
        .map(|k| format!("('{}')", escape_sql_string(k)))
        .collect::<Vec<_>>()
        .join(", ")
}

fn query_pair_counts(db: &DbSession, sql: &str) -> Result<(u64, u64), String> {
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
        let mut rows = stmt.query(params![]).map_err(|e| e.to_string())?;
        let row = rows
            .next()
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "fuzzy key counts: empty".to_string())?;
        let l: i64 = row.get(0).map_err(|e| e.to_string())?;
        let r: i64 = row.get(1).map_err(|e| e.to_string())?;
        Ok((l.max(0) as u64, r.max(0) as u64))
    })
}

fn query_three_side_keys(
    db: &DbSession,
    sql: &str,
) -> Result<(Vec<String>, Vec<String>, Vec<String>), String> {
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
        let mut rows = stmt.query(params![]).map_err(|e| e.to_string())?;
        let mut left = Vec::new();
        let mut right_all = Vec::new();
        let mut unmatched_right = Vec::new();
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let side: String = row.get(0).map_err(|e| e.to_string())?;
            let k: String = row.get(1).map_err(|e| e.to_string())?;
            match side.as_str() {
                "left" => left.push(k),
                "right" => right_all.push(k),
                "unmatched_right" => unmatched_right.push(k),
                _ => {}
            }
        }
        Ok((left, right_all, unmatched_right))
    })
}

/// Composite-map Suggest: From = tuple of Join keys; To = right value of fuzzy column.
/// Non-fuzzy parts must match exactly; fuzzy part uses the shared key matcher.
fn join_key_fuzzy_suggest_composite(
    db: &DbSession,
    _workspace: &Workspace,
    host_query_id: &str,
    join_step_index: usize,
    compiled: &CompiledCtes,
    left_cte: &str,
    right_cte: &str,
    left_on: &[String],
    right_on: &[String],
    left_query_name: String,
    right_query_name: String,
    right_query_id: String,
    left_lineage: String,
    right_lineage: String,
    left_columns: Vec<ColumnMetadata>,
    right_columns: Vec<ColumnMetadata>,
    existing_aliases: Vec<FuzzyAliasExample>,
    indices: &[usize],
    fuzzy_slot: usize,
) -> Result<JoinKeyFuzzySuggest, String> {
    for &i in indices {
        if i >= left_on.len() {
            return Err(format!(
                "composite index {i} out of range for Join with {} keys",
                left_on.len()
            ));
        }
    }
    if fuzzy_slot >= indices.len() {
        return Err(format!(
            "composite_fuzzy_slot {fuzzy_slot} out of range for {} composite keys",
            indices.len()
        ));
    }
    let sep = '\u{1f}';
    let left_exprs: Vec<String> = indices
        .iter()
        .map(|&i| format!("CAST(l.{} AS VARCHAR)", quote_ident(&left_on[i])))
        .collect();
    let right_exprs: Vec<String> = indices
        .iter()
        .map(|&i| format!("CAST(r.{} AS VARCHAR)", quote_ident(&right_on[i])))
        .collect();
    let left_concat = left_exprs
        .iter()
        .map(|e| format!("coalesce({e}, '')"))
        .collect::<Vec<_>>()
        .join(&format!(" || chr({}) || ", sep as u32));
    let right_concat = right_exprs
        .iter()
        .map(|e| format!("coalesce({e}, '')"))
        .collect::<Vec<_>>()
        .join(&format!(" || chr({}) || ", sep as u32));

    let left_keys_sql = format!(
        "SELECT DISTINCT {left_concat} AS k FROM {left_cte} l\n\
         WHERE length(trim({})) > 0",
        left_exprs[fuzzy_slot]
    );
    let right_keys_sql = format!(
        "SELECT DISTINCT {right_concat} AS k FROM {right_cte} r\n\
         WHERE length(trim({})) > 0",
        right_exprs[fuzzy_slot]
    );
    let keys_sql = compiled.wrap_select(&format!(
        "SELECT side, k FROM (\n\
           SELECT 'left' AS side, k FROM ({left_keys_sql}) lk\n\
           ANTI JOIN ({right_keys_sql}) rk USING (k)\n\
           ORDER BY k LIMIT {cap}\n\
         ) only_left\n\
         UNION ALL\n\
         SELECT side, k FROM (\n\
           SELECT 'right' AS side, k FROM ({right_keys_sql}) rk\n\
           ORDER BY k LIMIT {cap}\n\
         ) all_right",
        cap = KEY_SCAN_CAP
    ));

    let (left_tuples, right_tuples) = query_two_side_tuple_keys(db, &keys_sql, sep)?;
    let scanned_left = left_tuples.len() as u64;
    let scanned_right = right_tuples.len() as u64;

    // Index right by exact non-fuzzy parts → candidates on fuzzy part.
    let mut right_by_exact: std::collections::HashMap<String, Vec<(String, Vec<String>)>> =
        std::collections::HashMap::new();
    for parts in &right_tuples {
        let exact_key: String = parts
            .iter()
            .enumerate()
            .filter(|(slot, _)| *slot != fuzzy_slot)
            .map(|(_, p)| p.as_str())
            .collect::<Vec<_>>()
            .join("\0");
        right_by_exact
            .entry(exact_key)
            .or_default()
            .push((parts[fuzzy_slot].clone(), parts.clone()));
    }

    let mut suggestions = Vec::new();
    let mut leftover_left = Vec::new();
    for left_parts in &left_tuples {
        let exact_key: String = left_parts
            .iter()
            .enumerate()
            .filter(|(slot, _)| *slot != fuzzy_slot)
            .map(|(_, p)| p.as_str())
            .collect::<Vec<_>>()
            .join("\0");
        let Some(cands) = right_by_exact.get(&exact_key) else {
            leftover_left.push(left_parts.join(" · "));
            continue;
        };
        let left_rec = [MatchRecord {
            key: left_parts[fuzzy_slot].clone(),
            label: left_parts[fuzzy_slot].clone(),
        }];
        let right_recs: Vec<MatchRecord> = cands
            .iter()
            .map(|(fk, _)| MatchRecord {
                key: fk.clone(),
                label: fk.clone(),
            })
            .collect();
        let mut pairs = match_keys(
            &left_rec,
            &right_recs,
            KeyMatchOptions::default(),
            MatchPolicy::JoinKeyTypos,
            CandidateSearch::Exhaustive,
        );
        if pairs.is_empty() {
            leftover_left.push(left_parts.join(" · "));
            continue;
        }
        pairs.sort_by(|a, b| b.score.total_cmp(&a.score));
        let mut best = pairs.remove(0);
        best.from_key = left_parts.join(" · ");
        best.from_parts = left_parts.clone();
        // To = right fuzzy-column value (canonical key for Apply overwrite).
        suggestions.push(best);
    }
    suggestions.truncate(MAX_SUGGESTIONS);
    suggestions.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then(a.from_key.cmp(&b.from_key))
    });

    let leftover_right: Vec<String> = Vec::new();
    let right_to_universe: Vec<String> = right_tuples
        .iter()
        .take(60)
        .map(|p| p[fuzzy_slot].clone())
        .collect();

    Ok(JoinKeyFuzzySuggest {
        tuple_report: None,
        host_query_id: host_query_id.to_string(),
        join_step_index,
        left_on: left_on.to_vec(),
        right_on: right_on.to_vec(),
        metric: "jaro_winkler_similarity".into(),
        score_cutoff: SCORE_CUTOFF,
        suggestions,
        leftover_left,
        leftover_right,
        scanned_left,
        scanned_right,
        unmatched_left_total: scanned_left,
        unmatched_right_total: 0,
        truncated: false,
        disabled_reason: None,
        chat_context: FuzzyChatContext {
            left_query_id: host_query_id.to_string(),
            left_query_name,
            right_query_id,
            right_query_name,
            left_lineage,
            right_lineage,
            left_columns,
            right_columns,
            leftover_left_samples: vec![],
            leftover_right_samples: vec![],
            existing_aliases,
            right_to_universe,
            context_truncated: false,
            left_key_labels: Default::default(),
            right_key_labels: Default::default(),
        },
    })
}

fn query_two_side_tuple_keys(
    db: &DbSession,
    sql: &str,
    sep: char,
) -> Result<(Vec<Vec<String>>, Vec<Vec<String>>), String> {
    db.with_conn(|conn| {
        let mut stmt = conn
            .prepare(sql)
            .map_err(|e| format!("composite keys prepare: {e}"))?;
        let mut rows = stmt.query(params![]).map_err(|e| e.to_string())?;
        let mut left = Vec::new();
        let mut right = Vec::new();
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let side: String = row.get(0).map_err(|e| e.to_string())?;
            let k: String = row.get(1).map_err(|e| e.to_string())?;
            let parts: Vec<String> = k.split(sep).map(|s| s.to_string()).collect();
            if side == "left" {
                left.push(parts);
            } else {
                right.push(parts);
            }
        }
        Ok((left, right))
    })
}


#[cfg(test)]
#[path = "join_fuzzy_tuple_tests.rs"]
mod tuple_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use dwh_pipeline::{JoinType, QueryDef, TransformationStep, Workspace};
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn fuzzy_suggests_typos_and_leaves_the_rest() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("dwh-fuzzy-{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        let left_path = dir.join("left.csv");
        let right_path = dir.join("right.csv");
        fs::write(
            &left_path,
            "name\nAcme Corporation\nGlobex Inc\nWidget\nOnlyLeftZZZ\n",
        )
        .unwrap();
        fs::write(
            &right_path,
            "name\nAcme Corp\nGlobex Incorporated\nwidget\nOnlyRightQQQ\n",
        )
        .unwrap();
        let db = DbSession::new().unwrap();
        let ws = Workspace {
            queries: vec![
                QueryDef {
                    id: "fact".into(),
                    name: "fact".into(),
                    steps: vec![
                        TransformationStep::LoadCsv { path: left_path.to_string_lossy().into(), path_kind: Default::default() },
                        TransformationStep::Join {
                            right_query_id: "dim".into(),
                            join_type: JoinType::Left,
                            left_on: vec!["name".into()],
                            right_on: vec!["name".into()],
                        },
                    ],
                    execution: Default::default(),
                },
                QueryDef {
                    id: "dim".into(),
                    name: "dim".into(),
                    steps: vec![TransformationStep::LoadCsv { path: right_path.to_string_lossy().into(), path_kind: Default::default() }],
                    execution: Default::default(),
                },
            ],
            focus_query_id: "fact".into(),
            key_maps: vec![],
        };
        let out = join_key_fuzzy_suggest(&db, &ws, &[], &[], "fact", 1).unwrap();
        let froms: Vec<_> = out
            .suggestions
            .iter()
            .map(|p| p.from_key.as_str())
            .collect();
        assert!(
            froms.contains(&"Acme Corporation"),
            "suggestions: {froms:?} leftovers L {:?} R {:?}",
            out.leftover_left,
            out.leftover_right
        );
        assert!(froms.contains(&"Globex Inc"), "suggestions: {froms:?}");
        assert!(!froms.contains(&"Widget"));
        assert!(out.leftover_left.iter().any(|k| k == "OnlyLeftZZZ"));
        assert!(out.leftover_right.iter().any(|k| k == "OnlyRightQQQ"));
        assert!(out.leftover_left.iter().any(|k| k == "Widget"));
        assert!(out.leftover_right.iter().any(|k| k == "widget"));
        assert!(out.chat_context.left_lineage.contains("LoadCsv"));
        assert!(out.chat_context.right_lineage.contains("LoadCsv"));
        assert!(!out.chat_context.left_columns.is_empty());
        assert!(
            out.chat_context
                .leftover_left_samples
                .iter()
                .any(|s| s.key == "OnlyLeftZZZ" || s.key == "Widget"),
            "expected leftover samples: {:?}",
            out.chat_context.leftover_left_samples
        );
        assert!(
            out.chat_context
                .right_to_universe
                .iter()
                .any(|k| k == "Acme Corp" || k == "widget"),
            "right universe should include matched/all right keys: {:?}",
            out.chat_context.right_to_universe
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn short_right_tickers_stay_in_universe() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("dwh-fuzzy-short-{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        let left_path = dir.join("left.csv");
        let right_path = dir.join("right.csv");
        fs::write(&left_path, "name\nCoca Cola Co\nDanone Group\n").unwrap();
        fs::write(&right_path, "code\nKO\nDANO\nPEP\n").unwrap();
        let db = DbSession::new().unwrap();
        let ws = Workspace {
            queries: vec![
                QueryDef {
                    id: "fact".into(),
                    name: "fact".into(),
                    steps: vec![
                        TransformationStep::LoadCsv { path: left_path.to_string_lossy().into(), path_kind: Default::default() },
                        TransformationStep::Join {
                            right_query_id: "dim".into(),
                            join_type: JoinType::Full,
                            left_on: vec!["name".into()],
                            right_on: vec!["code".into()],
                        },
                    ],
                    execution: Default::default(),
                },
                QueryDef {
                    id: "dim".into(),
                    name: "dim".into(),
                    steps: vec![TransformationStep::LoadCsv { path: right_path.to_string_lossy().into(), path_kind: Default::default() }],
                    execution: Default::default(),
                },
            ],
            focus_query_id: "fact".into(),
            key_maps: vec![],
        };
        let out = join_key_fuzzy_suggest(&db, &ws, &[], &[], "fact", 1).unwrap();
        assert!(
            out.chat_context
                .right_to_universe
                .iter()
                .any(|k| k == "KO"),
            "2-char ticker must stay pickable: {:?}",
            out.chat_context.right_to_universe
        );
        assert!(
            out.leftover_right.iter().any(|k| k == "KO"),
            "unmatched short ticker in leftover_right: {:?}",
            out.leftover_right
        );
        assert!(
            !out.suggestions.iter().any(|p| p.to_key == "KO"),
            "JoinKeyTypos must not fuzzy-propose short abbreviations: {:?}",
            out.suggestions
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn composite_join_is_disabled_with_reason() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("dwh-fuzzy-comp-{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        let left_path = dir.join("left.csv");
        let right_path = dir.join("right.csv");
        fs::write(&left_path, "a,b\nx,1\n").unwrap();
        fs::write(&right_path, "a,b\nx,1\n").unwrap();
        let db = DbSession::new().unwrap();
        let ws = Workspace {
            queries: vec![
                QueryDef {
                    id: "fact".into(),
                    name: "fact".into(),
                    steps: vec![
                        TransformationStep::LoadCsv { path: left_path.to_string_lossy().into(), path_kind: Default::default() },
                        TransformationStep::Join {
                            right_query_id: "dim".into(),
                            join_type: JoinType::Left,
                            left_on: vec!["a".into(), "b".into()],
                            right_on: vec!["a".into(), "b".into()],
                        },
                    ],
                    execution: Default::default(),
                },
                QueryDef {
                    id: "dim".into(),
                    name: "dim".into(),
                    steps: vec![TransformationStep::LoadCsv { path: right_path.to_string_lossy().into(), path_kind: Default::default() }],
                    execution: Default::default(),
                },
            ],
            focus_query_id: "fact".into(),
            key_maps: vec![],
        };
        let out = join_key_fuzzy_suggest(&db, &ws, &[], &[], "fact", 1).unwrap();
        assert!(out.suggestions.is_empty());
        assert!(out
            .disabled_reason
            .as_deref()
            .unwrap_or("")
            .contains("per-column"));
        let scored =
            join_key_fuzzy_suggest_on(&db, &ws, &[], &[], "fact", 1, Some(0), None, None)
                .unwrap();
        assert!(scored.disabled_reason.is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fuzzy_on_id_scores_sibling_name_labels() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("dwh-fuzzy-name-{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        let left_path = dir.join("crm.csv");
        let right_path = dir.join("erp.csv");
        fs::write(
            &left_path,
            "crm_id,name\nC-200,NPK 16-16-16\nC-300,Ammonia anhydrous\n",
        )
        .unwrap();
        fs::write(
            &right_path,
            "erp_id,name\nE-NPK16,NPK 16:16:16\nE-NH3,Ammonia anh.\n",
        )
        .unwrap();
        let db = DbSession::new().unwrap();
        let ws = Workspace {
            queries: vec![
                QueryDef {
                    id: "crm".into(),
                    name: "crm".into(),
                    steps: vec![
                        TransformationStep::LoadCsv { path: left_path.to_string_lossy().into(), path_kind: Default::default() },
                        TransformationStep::Join {
                            right_query_id: "erp".into(),
                            join_type: JoinType::Left,
                            left_on: vec!["crm_id".into()],
                            right_on: vec!["erp_id".into()],
                        },
                    ],
                    execution: Default::default(),
                },
                QueryDef {
                    id: "erp".into(),
                    name: "erp".into(),
                    steps: vec![TransformationStep::LoadCsv { path: right_path.to_string_lossy().into(), path_kind: Default::default() }],
                    execution: Default::default(),
                },
            ],
            focus_query_id: "crm".into(),
            key_maps: vec![],
        };
        let out = join_key_fuzzy_suggest(&db, &ws, &[], &[], "crm", 1).unwrap();
        assert!(
            out.suggestions.iter().any(|p| p.from_key == "C-200"
                && p.to_key == "E-NPK16"
                && p.from_label.as_deref() == Some("NPK 16-16-16")),
            "expected id pair with name labels, got {:?}",
            out.suggestions
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
