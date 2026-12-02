//! Server-side, paged DISTINCT JOIN-key navigation.
//! Source is the actual LEFT/RIGHT input of the JOIN, never a preview LIMIT.
use crate::arrow_json::batches_to_rows;
use crate::compile::compile_ctes_for_execution;
use crate::join_prepare::{prepared_cte_names, prepared_join_with};
use crate::session::DbSession;
use dwh_pipeline::{cte_name, escape_sql_string, quote_ident, ConnectionDef, TransformationStep, Workspace};
use duckdb::arrow::record_batch::RecordBatch;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

pub const JOIN_KEY_PAGE_MAX: u64 = 200;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct JoinKeyCount {
    #[ts(type = "Array<unknown>")]
    pub parts: Vec<Value>,
    #[ts(type = "number")]
    pub source_rows: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct JoinKeyPage {
    pub host_query_id: String,
    #[ts(type = "number")]
    pub join_step_index: usize,
    pub side: String,
    pub key_columns: Vec<String>,
    pub unmatched_only: bool,
    #[ts(type = "number")]
    pub offset: u64,
    #[ts(type = "number")]
    pub limit: u64,
    #[ts(type = "number")]
    pub total_keys: u64,
    pub has_more: bool,
    pub rows: Vec<JoinKeyCount>,
}

/// Stable paging of the *full* JOIN input's distinct tuples. A page is valid only
/// for its exact workspace revision (the caller must fence requests on a change).
/// `unmatched_only` uses SQL JOIN (`=`) semantics: NULL never equals NULL.
pub fn join_key_page(
    db: &DbSession,
    workspace: &Workspace,
    connections: &[ConnectionDef],
    sources: &[dwh_pipeline::SourceDef],
    host_query_id: &str,
    join_step_index: usize,
    side: &str,
    unmatched_only: bool,
    search: &str,
    offset: u64,
    limit: u64,
) -> Result<JoinKeyPage, String> {
    if !matches!(side, "left" | "right") { return Err("side must be left or right".into()); }
    if limit == 0 || limit > JOIN_KEY_PAGE_MAX { return Err(format!("limit must be 1..={JOIN_KEY_PAGE_MAX}")); }
    if search.len() > 256 { return Err("search too long".into()); }
    let resolved = db.prepare_workspace(workspace, connections)?;
    let host = resolved.query(host_query_id).ok_or_else(|| format!("missing host query {host_query_id}"))?;
    if join_step_index == 0 || join_step_index >= host.steps.len() { return Err("invalid JOIN step index".into()); }
    let TransformationStep::Join { right_query_id, left_on, right_on, .. } = &host.steps[join_step_index] else {
        return Err("target step is not a JOIN".into());
    };
    if left_on.is_empty() || left_on.len() != right_on.len() { return Err("JOIN keys must be aligned and nonempty".into()); }
    let right_query_id = right_query_id.compiler_id()?;
    let (left_cte, right_cte, wrap): (String, String, Box<dyn Fn(&str) -> String>) =
        if let Some((_h, definitions)) = prepared_join_with(db, workspace, sources, connections, host_query_id, join_step_index) {
            let (l, r, _) = prepared_cte_names();
            (l.into(), r.into(), Box::new(move |body| format!("WITH\n{definitions}\n{body}")))
        } else {
            let compiled = compile_ctes_for_execution(db, &resolved, connections, sources, host_query_id)?;
            let right = resolved.query(right_query_id).ok_or_else(|| format!("missing right query {right_query_id}"))?;
            if right.steps.is_empty() { return Err("right query has no steps".into()); }
            (cte_name(host_query_id, join_step_index - 1), cte_name(right_query_id, right.steps.len() - 1),
             Box::new(move |body| compiled.wrap_select(body)))
        };
    let (source, other, fields, other_fields) = if side == "left" {
        (&left_cte, &right_cte, left_on, right_on)
    } else { (&right_cte, &left_cte, right_on, left_on) };
    let key_select = fields.iter().enumerate().map(|(i,c)| format!("s.{} AS k{i}",quote_ident(c))).collect::<Vec<_>>().join(", ");
    let key_names = (0..fields.len()).map(|i| format!("k{i}")).collect::<Vec<_>>();
    let join_conditions = fields.iter().zip(other_fields).map(|(a,b)| format!("s.{} = o.{}",quote_ident(a),quote_ident(b))).collect::<Vec<_>>().join(" AND ");
    let unmatched = if unmatched_only { format!("WHERE NOT EXISTS (SELECT 1 FROM {other} o WHERE {join_conditions})") } else { String::new() };
    let grouped = format!("SELECT {key_select}, COUNT(*)::BIGINT AS source_rows FROM {source} s {unmatched} GROUP BY {}",fields.iter().map(|c| format!("s.{}",quote_ident(c))).collect::<Vec<_>>().join(", "));
    let escaped = escape_sql_string(search.trim());
    let search_expr = if escaped.is_empty() { String::new() } else {
        format!("WHERE ({})",key_names.iter().map(|k| format!("STRPOS(LOWER(CAST({k} AS VARCHAR)), LOWER('{escaped}')) > 0")).collect::<Vec<_>>().join(" OR "))
    };
    let prefix = format!("_keys AS ({grouped}), _filtered AS (SELECT * FROM _keys {search_expr})");
    let append = |body: &str| {
        let marker = "\n__DWH_KEY_PAGE_BODY__";
        let base = wrap(marker);
        if let Some(pos) = base.find(marker) {
            format!("{},\n{prefix}\n{body}",base[..pos].trim_end())
        } else { wrap(body) }
    };
    let total_sql = append("SELECT COUNT(*)::BIGINT FROM _filtered");
    let total_keys: u64 = db.with_conn(|conn| {
        let mut stmt = conn.prepare(&total_sql).map_err(|e| e.to_string())?;
        let count: i64 = stmt.query_row([], |row| row.get(0)).map_err(|e| e.to_string())?;
        Ok(count.max(0) as u64)
    })?;
    let order = key_names.iter().map(|k| format!("{k} ASC NULLS FIRST")).collect::<Vec<_>>().join(", ");
    let data_sql = append(&format!("SELECT * FROM _filtered ORDER BY {order} LIMIT {limit} OFFSET {offset}"));
    let rows = db.with_conn(|conn| {
        let mut stmt = conn.prepare(&data_sql).map_err(|e| e.to_string())?;
        let arrow = stmt.query_arrow([]).map_err(|e| e.to_string())?;
        let batches: Vec<RecordBatch> = arrow.collect();
        let data = batches_to_rows(&batches);
        data.into_iter().map(|row| {
            if row.len() != fields.len() + 1 { return Err("bad key-page projection".to_string()); }
            let n = row.last().and_then(Value::as_u64).ok_or("invalid occurrence count")?;
            Ok(JoinKeyCount { parts: row[..fields.len()].to_vec(), source_rows: n })
        }).collect::<Result<Vec<_>, String>>()
    })?;
    let has_more = offset.saturating_add(rows.len() as u64) < total_keys;
    Ok(JoinKeyPage { host_query_id: host_query_id.into(), join_step_index, side: side.into(),
        key_columns: fields.clone(), unmatched_only, offset, limit, total_keys, has_more, rows })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dwh_pipeline::{JoinType, QueryDef};

    fn fixture(width: usize) -> Workspace {
        let names = (0..width).map(|i| format!("k{i}")).collect::<Vec<_>>();
        let columns = names.join(", ");
        let t1 = (0..width).map(|i| format!("{}", 10 + i)).collect::<Vec<_>>().join(", ");
        let t2 = (0..width).map(|i| format!("{}", 20 + i)).collect::<Vec<_>>().join(", ");
        let tn = (0..width).map(|i| if i == 0 { "NULL".to_string() } else { format!("{}", 30 + i) }).collect::<Vec<_>>().join(", ");
        let right = format!("select * from (values ({t1}), ({t2})) t({columns})");
        let left = format!("select * from (values ({t1}), ({t1}), ({tn})) t({columns})");
        Workspace {
            queries: vec![
                QueryDef { id: "dim".into(), name: "dim".into(), steps: vec![TransformationStep::SqlModel { raw_sql: right }], execution: Default::default() },
                QueryDef { id: "fact".into(), name: "fact".into(), steps: vec![
                    TransformationStep::SqlModel { raw_sql: left },
                    TransformationStep::Join { right_query_id: "dim".into(), join_type: JoinType::Left, left_on: names.clone(), right_on: names },
                ], execution: Default::default() },
            ], focus_query_id: "fact".into(), key_maps: vec![],
        }
    }

    #[test]
    fn full_input_pagination_preserves_complete_tuples_for_one_to_five_fields() {
        for width in 1..=5 {
            let ws = fixture(width);
            let db = DbSession::new().unwrap();
            let a = join_key_page(&db, &ws, &[], &[], "fact", 1, "left", false, "", 0, 1).unwrap();
            assert_eq!(a.total_keys, 2, "arity {width}");
            assert_eq!(a.rows.len(), 1);
            assert_eq!(a.rows[0].parts.len(), width);
            assert!(a.has_more);
            let b = join_key_page(&db, &ws, &[], &[], "fact", 1, "left", false, "", 1, 1).unwrap();
            assert_eq!(b.total_keys, 2);
            assert!(!b.has_more);
            assert_ne!(a.rows[0].parts, b.rows[0].parts);
            assert_eq!(a.rows[0].source_rows + b.rows[0].source_rows, 3);
            let unmatched = join_key_page(&db, &ws, &[], &[], "fact", 1, "left", true, "", 0, 20).unwrap();
            assert_eq!(unmatched.total_keys, 1, "arity {width}");
            assert!(unmatched.rows[0].parts[0].is_null());
            let right = join_key_page(&db, &ws, &[], &[], "fact", 1, "right", false, "", 0, 20).unwrap();
            assert_eq!(right.total_keys, 2);
            assert!(right.rows.iter().all(|r| r.parts.len() == width));
        }
    }

    #[test]
    fn invalid_side_or_page_is_rejected() {
        let db = DbSession::new().unwrap();
        let ws = fixture(2);
        assert!(join_key_page(&db, &ws, &[], &[], "fact", 1, "other", false, "", 0, 10).is_err());
        assert!(join_key_page(&db, &ws, &[], &[], "fact", 1, "left", false, "", 0, 0).is_err());
        assert!(join_key_page(&db, &ws, &[], &[], "fact", 1, "left", false, "", 0, JOIN_KEY_PAGE_MAX+1).is_err());
    }
}
