//! Read/write KeyMap rows against a Postgres source table (ADR-0020 / ADR-0022).

use crate::key_map_delta::{validate_mapping_delta, ValidatedMappingDelta};
use crate::postgres_catalog::ensure_pg_attached;
use crate::session::DbSession;
use dwh_pipeline::DomainError;
use dwh_pipeline::{
    escape_sql_string, parse_scd_bound, quote_ident, KeyMapDef, KeyMapEntry, KeyMapRowId,
    KeyMapStorage,
};
use duckdb::params;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use ts_rs::TS;

pub use crate::key_map_delta::{KeyMapDirtyBaseline, KeyMapDirtyDelta};

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
pub struct KeyMapWriteResult {
    pub schema: String,
    pub table: String,
    #[ts(type = "number")]
    pub rows_written: u64,
    pub created_table: bool,
    /// SHA-256 of sorted typed field lines after write (optimistic concurrency token).
    pub content_hash: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, TS)]
#[serde(rename_all = "camelCase")]
pub struct KeyMapReadQuery {
    #[ts(optional, type = "number")]
    pub limit: Option<u64>,
    #[ts(optional, type = "number")]
    pub offset: Option<u64>,
    /// Case-insensitive prefix filter on From column (editor search).
    #[ts(optional)]
    pub from_prefix: Option<String>,
    /// Exact From-tuple matches (equality, not ILIKE). Mutually exclusive with
    /// `from_prefix`. Bounded by the key list — do not combine with a smaller LIMIT.
    #[ts(optional)]
    pub from_exact: Option<Vec<Vec<String>>>,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
pub struct KeyMapReadResult {
    pub entries: Vec<KeyMapEntry>,
    pub content_hash: String,
    /// Total matching rows (for paging UI). Absent when unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub total_count: Option<u64>,
}

/// Canonical, type-preserving serialization of one From→outputs (+ attrs) for hashing.
fn entry_hash_line(e: &KeyMapEntry) -> String {
    let parts = e.from_parts.clone();
    let from = serde_json::to_string(&parts).unwrap_or_else(|_| "[]".into());
    let outs = e.output_values.clone();
    let to = serde_json::to_string(&outs).unwrap_or_else(|_| "[]".into());
    let mut attrs: Vec<_> = e.attrs.iter().collect();
    attrs.sort_by(|a, b| a.0.cmp(b.0));
    let attr_part: String = attrs
        .iter()
        .map(|(k, v)| {
            format!(
                "\t{}={}",
                k,
                serde_json::to_string(v).unwrap_or_else(|_| "\"\"".into())
            )
        })
        .collect();
    format!("s:{from}\ts:{to}{attr_part}")
}

/// Hash of map rows for optimistic concurrency (order-independent, type-tagged).
pub fn key_map_content_hash(entries: &[KeyMapEntry]) -> String {
    let mut lines: Vec<String> = entries.iter().map(entry_hash_line).collect();
    lines.sort();
    let mut hasher = Sha256::new();
    for line in lines {
        hasher.update(line.as_bytes());
        hasher.update(b"\n");
    }
    hex::encode(hasher.finalize())
}

#[allow(dead_code)] // DuckDB postgres_execute retained for catalog/read helpers
fn pg_execute(conn: &duckdb::Connection, alias: &str, sql: &str) -> Result<(), DomainError> {
    let call = format!(
        "CALL postgres_execute('{alias}', '{}');",
        escape_sql_string(sql)
    );
    conn.execute_batch(&call)
        .map_err(|e| DomainError::internal(format!("postgres_execute: {e} — SQL: {sql}")))?;
    Ok(())
}

fn redact_pg_err(dsn: &str, e: impl std::fmt::Display) -> String {
    let msg = e.to_string();
    if !dsn.is_empty() && msg.contains(dsn) {
        msg.replace(dsn, "***")
    } else {
        msg
    }
}

/// Connect with the same DSN DuckDB ATTACH uses.
///
/// Supported: `sslmode=disable|allow|prefer|require` (and unset → Prefer) via
/// `native-tls`. Unix sockets (`host=/path`) and password/user/db URL forms.
/// Unsupported here: `verify-ca`/`verify-full` custom CA/client-cert wiring,
/// GSSAPI/SSPI, and `peer` auth — use a DSN DuckDB ATTACH already accepts for
/// this Host, or disable TLS for local lab clusters.
fn make_pg_tls() -> Result<postgres_native_tls::MakeTlsConnector, DomainError> {
    let connector = native_tls::TlsConnector::builder()
        .build()
        .map_err(|e| DomainError::internal(format!("TLS connector: {e}")))?;
    Ok(postgres_native_tls::MakeTlsConnector::new(connector))
}

fn connect_pg(dsn: &str) -> Result<postgres::Client, DomainError> {
    use postgres::config::SslMode;
    let parse = || {
        dsn.parse::<postgres::Config>()
            .map_err(|e| {
                DomainError::internal(format!(
                    "invalid PostgreSQL DSN: {}",
                    redact_pg_err(dsn, e)
                ))
            })
    };
    let config = parse()?;
    match config.get_ssl_mode() {
        SslMode::Disable => config
            .connect(postgres::NoTls)
            .map_err(|e| DomainError::internal(redact_pg_err(dsn, e))),
        SslMode::Require => {
            let tls = make_pg_tls()?;
            config
                .connect(tls)
                .map_err(|e| DomainError::internal(redact_pg_err(dsn, e)))
        }
        // Prefer / Allow: try TLS, fall back to cleartext (lab / non-TLS servers).
        _ => {
            let tls = make_pg_tls()?;
            match config.connect(tls) {
                Ok(c) => Ok(c),
                Err(_) => parse()?
                    .connect(postgres::NoTls)
                    .map_err(|e| DomainError::internal(redact_pg_err(dsn, e))),
            }
        }
    }
}

fn pg_batch(client: &mut postgres::Client, sql: &str) -> Result<(), DomainError> {
    client
        .batch_execute(sql)
        .map_err(|e| DomainError::internal(format!("postgres: {e} — SQL: {sql}")))
}

fn read_entries_on_pg(
    client: &mut postgres::Client,
    schema: &str,
    table: &str,
    from_columns: &[String],
    output_columns: &[String],
    editable: &[String],
) -> Result<Vec<KeyMapEntry>, DomainError> {
    let q_froms: Vec<String> = from_columns.iter().map(|c| quote_ident(c)).collect();
    let q_outs: Vec<String> = output_columns.iter().map(|c| quote_ident(c)).collect();
    let rel = format!("{}.{}", quote_ident(schema), quote_ident(table));
    let mut select_cols: Vec<String> = q_froms
        .iter()
        .map(|q| format!("CAST({q} AS VARCHAR)"))
        .collect();
    for q in &q_outs {
        select_cols.push(format!("CAST({q} AS VARCHAR)"));
    }
    for c in editable {
        select_cols.push(format!("CAST({} AS VARCHAR)", quote_ident(c)));
    }
    let sql = format!("SELECT {} FROM {rel}", select_cols.join(", "));
    let rows = client
        .query(&sql, &[])
        .map_err(|e| DomainError::internal(format!("read entries {schema}.{table}: {e}")))?;
    let n_from = from_columns.len();
    let n_out = output_columns.len();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let mut parts = Vec::with_capacity(n_from);
        for i in 0..n_from {
            parts.push(row.get::<_, Option<String>>(i).unwrap_or_default());
        }
        let mut outs = Vec::with_capacity(n_out);
        for i in 0..n_out {
            outs.push(
                row.get::<_, Option<String>>(n_from + i)
                    .unwrap_or_default(),
            );
        }
        let mut attrs = BTreeMap::new();
        for (i, c) in editable.iter().enumerate() {
            if let Some(val) = row.get::<_, Option<String>>(n_from + n_out + i) {
                attrs.insert(c.clone(), val);
            }
        }
        let mut entry = KeyMapEntry::parts_multi(parts, outs);
        entry.attrs = attrs;
        out.push(entry);
    }
    Ok(out)
}

fn read_baselines_batch_on_pg(
    client: &mut postgres::Client,
    schema: &str,
    table: &str,
    from_columns: &[String],
    output_columns: &[String],
    editable: &[String],
    valid_from_col: Option<&str>,
    tuples: &[Vec<String>],
) -> Result<HashMap<String, KeyMapEntry>, DomainError> {
    let mut out = HashMap::with_capacity(tuples.len());
    if tuples.is_empty() {
        return Ok(out);
    }
    let q_froms: Vec<String> = from_columns.iter().map(|c| quote_ident(c)).collect();
    let q_outs: Vec<String> = output_columns.iter().map(|c| quote_ident(c)).collect();
    let rel = format!("{}.{}", quote_ident(schema), quote_ident(table));
    let mut select_cols: Vec<String> = q_froms
        .iter()
        .map(|q| format!("CAST({q} AS VARCHAR)"))
        .collect();
    for q in &q_outs {
        select_cols.push(format!("CAST({q} AS VARCHAR)"));
    }
    for c in editable {
        select_cols.push(format!("CAST({} AS VARCHAR)", quote_ident(c)));
    }
    let n_from = from_columns.len();
    let n_out = output_columns.len();
    const CHUNK: usize = 2_000;
    for chunk in tuples.chunks(CHUNK) {
        let cast_tuple: String = q_froms
            .iter()
            .map(|q| format!("CAST({q} AS VARCHAR)"))
            .collect::<Vec<_>>()
            .join(", ");
        let pred = if n_from == 1 {
            let list = chunk
                .iter()
                .map(|p| {
                    format!(
                        "'{}'",
                        escape_sql_string(p.first().map(|s| s.as_str()).unwrap_or(""))
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("{cast_tuple} IN ({list})")
        } else {
            let values: String = chunk
                .iter()
                .map(|parts| {
                    let cells: String = parts
                        .iter()
                        .map(|p| format!("'{}'", escape_sql_string(p)))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("({cells})")
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("({cast_tuple}) IN ({values})")
        };
        let sql = format!(
            "SELECT {} FROM {rel} WHERE {pred}",
            select_cols.join(", ")
        );
        let rows = client
            .query(&sql, &[])
            .map_err(|e| DomainError::internal(format!("baseline batch read {schema}.{table}: {e}")))?;
        for row in rows {
            let mut parts = Vec::with_capacity(n_from);
            for i in 0..n_from {
                parts.push(row.get::<_, Option<String>>(i).unwrap_or_default());
            }
            let mut outs = Vec::with_capacity(n_out);
            for i in 0..n_out {
                outs.push(
                    row.get::<_, Option<String>>(n_from + i)
                        .unwrap_or_default(),
                );
            }
            let mut attrs = BTreeMap::new();
            for (i, c) in editable.iter().enumerate() {
                if let Some(val) = row.get::<_, Option<String>>(n_from + n_out + i) {
                    attrs.insert(c.clone(), val);
                }
            }
            let mut entry = KeyMapEntry::parts_multi(parts, outs);
            entry.attrs = attrs;
            let Ok(id) = KeyMapRowId::from_entry_with_col(&entry, valid_from_col) else {
                continue;
            };
            out.insert(id.token(), entry);
        }
    }
    Ok(out)
}

fn verify_baselines_on_pg(
    client: &mut postgres::Client,
    schema: &str,
    table: &str,
    from_columns: &[String],
    output_columns: &[String],
    editable: &[String],
    valid_from_col: Option<&str>,
    baselines: &[KeyMapDirtyBaseline],
) -> Result<(), DomainError> {
    let mut tuples: Vec<Vec<String>> = Vec::with_capacity(baselines.len());
    let mut seen_tuples: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut ids: Vec<KeyMapRowId> = Vec::with_capacity(baselines.len());
    for b in baselines {
        let parts: Vec<String> = b
            .from_parts
            .iter()
            .map(|p| p.trim().to_string())
            .collect();
        if parts.len() != from_columns.len() || parts.iter().any(|p| p.is_empty()) {
            return Err(DomainError::conflict(format!(
                "refused: invalid baseline from_parts {parts:?} (arity {})",
                from_columns.len()
            )));
        }
        let valid_from = match valid_from_col {
            None => None,
            Some(col) => Some(
                b.valid_from
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| DomainError::conflict(format!("refused: range SCD baseline requires {col} for from {parts:?}")))?
                    .to_string(),
            ),
        };
        if seen_tuples.insert(baseline_tuple_key(&parts)) {
            tuples.push(parts.clone());
        }
        ids.push(KeyMapRowId {
            from_parts: parts,
            valid_from,
        });
    }
    let found = read_baselines_batch_on_pg(
        client,
        schema,
        table,
        from_columns,
        output_columns,
        editable,
        valid_from_col,
        &tuples,
    )?;
    for (b, id) in baselines.iter().zip(ids.iter()) {
        let current = found.get(&id.token());
        match (b.existed, current) {
            (false, Some(_)) => {
                return Err(DomainError::conflict(format!(
                    "refused: KeyMap row {id:?} was created concurrently"
                )));
            }
            (false, None) => {}
            (true, None) => {
                return Err(DomainError::conflict(format!(
                    "refused: KeyMap row {id:?} was deleted concurrently"
                )));
            }
            (true, Some(row)) => {
                if !entry_to_matches(b, row, output_columns, editable) {
                    return Err(DomainError::conflict(format!(
                        "refused: KeyMap row {id:?} changed concurrently \
                         (expected outputs={:?}, got {:?})",
                        b.outputs,
                        row.output_values.clone()
                    )));
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn advisory_lock_key(schema: &str, table: &str) -> i64 {
    let mut h = DefaultHasher::new();
    schema.hash(&mut h);
    b".".hash(&mut h);
    table.hash(&mut h);
    h.finish() as i64
}

/// Parse upsert entries into proposed SCD intervals (production path).
fn proposed_scd_intervals(
    upserts: &[KeyMapEntry],
    arity: usize,
    valid_from_col: &str,
    valid_to_col: &str,
) -> Result<
    (
        BTreeMap<String, Vec<(i64, Option<i64>)>>,
        BTreeMap<String, Vec<i64>>,
        Vec<Vec<String>>,
    ),
    DomainError,
> {
    let mut proposed: BTreeMap<String, Vec<(i64, Option<i64>)>> = BTreeMap::new();
    let mut replace_vf: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    let mut keys: Vec<Vec<String>> = Vec::new();
    for e in upserts {
        let parts = e.from_parts.clone();
        if parts.len() != arity {
            continue;
        }
        let vf_raw = e
            .attrs
            .get(valid_from_col)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                DomainError::conflict(format!(
                    "refused: range SCD requires {valid_from_col} for from {parts:?}"
                ))
            })?;
        let vf = parse_scd_bound(&vf_raw).map_err(|err| {
            DomainError::conflict(format!(
                "refused: invalid {valid_from_col} '{vf_raw}' for from {parts:?}: {err}"
            ))
        })?;
        let vt_raw = e
            .attrs
            .get(valid_to_col)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let vt = match &vt_raw {
            None => None,
            Some(end) => Some(parse_scd_bound(end).map_err(|err| {
                DomainError::conflict(format!(
                    "refused: invalid {valid_to_col} '{end}' for from {parts:?}: {err}"
                ))
            })?),
        };
        if let Some(end) = vt {
            if end <= vf {
                return Err(DomainError::conflict(format!(
                    "refused: {valid_to_col} must be > {valid_from_col} for from {parts:?}"
                )));
            }
        }
        let key = baseline_tuple_key(&parts);
        proposed.entry(key.clone()).or_default().push((vf, vt));
        replace_vf.entry(key).or_default().push(vf);
        keys.push(parts);
    }
    Ok((proposed, replace_vf, keys))
}

/// Production resulting-state gate: merge live intervals with proposed upserts,
/// excluding live rows replaced by the same From + `valid_from`, then refuse
/// half-open overlaps.
pub(crate) fn refuse_scd_resulting_state(
    live: &HashMap<String, Vec<(i64, Option<i64>)>>,
    proposed: BTreeMap<String, Vec<(i64, Option<i64>)>>,
    replace_vf: &BTreeMap<String, Vec<i64>>,
) -> Result<(), DomainError> {
    for (key, mut next) in proposed {
        let replaced: std::collections::HashSet<i64> = replace_vf
            .get(&key)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        if let Some(existing) = live.get(&key) {
            for &(vf, vt) in existing {
                // Same From + valid_from → upsert replaces this version.
                if replaced.contains(&vf) {
                    continue;
                }
                next.push((vf, vt));
            }
        }
        next.sort_by(|a, b| a.0.cmp(&b.0));
        refuse_sorted_interval_overlap(&key, &next)?;
    }
    Ok(())
}

/// After deletes under advisory lock: refuse upserts whose **resulting** SCD
/// intervals overlap for the same From tuple (affected-key query only).
///
/// Row identity is From + `valid_from` ([ADR-0037](../../../../docs/adr/0037-keymap-multi-output.md)).
/// An upsert that replaces an existing version (same From + same `valid_from`)
/// does not conflict with the row it replaces — that live interval is excluded
/// from the resulting-state set before proposed intervals are added.
#[allow(dead_code)] // retained for unit-level resulting-state helpers / future delta path
fn refuse_scd_overlap_with_live_rows(
    conn: &duckdb::Connection,
    alias: &str,
    schema: &str,
    table: &str,
    from_columns: &[String],
    valid_from_col: &str,
    valid_to_col: &str,
    upserts: &[KeyMapEntry],
) -> Result<(), DomainError> {
    if upserts.is_empty() {
        return Ok(());
    }
    let arity = from_columns.len();
    let (proposed, replace_vf, keys) =
        proposed_scd_intervals(upserts, arity, valid_from_col, valid_to_col)?;
    if keys.is_empty() {
        return Ok(());
    }
    let live = read_scd_intervals_batch_on_conn(
        conn,
        alias,
        schema,
        table,
        from_columns,
        valid_from_col,
        valid_to_col,
        &keys,
    )?;
    refuse_scd_resulting_state(&live, proposed, &replace_vf)
}

fn refuse_sorted_interval_overlap(
    key: &str,
    ivals: &[(i64, Option<i64>)],
) -> Result<(), DomainError> {
    for w in ivals.windows(2) {
        let (a_from, a_to) = w[0];
        let (b_from, _) = w[1];
        let a_end = a_to.unwrap_or(i64::MAX);
        // Half-open [from,to): overlap if a_from < b_end && b_from < a_end
        if a_from < i64::MAX && b_from < a_end {
            return Err(DomainError::conflict(format!(
                "refused: overlapping SCD ranges for from key {key:?} (epochs {a_from}..{a_end} vs {b_from}..)"
            )));
        }
    }
    Ok(())
}

/// All SCD intervals for the given From keys (multi-version; not collapsed to one row).
fn read_scd_intervals_batch_on_conn(
    conn: &duckdb::Connection,
    alias: &str,
    schema: &str,
    table: &str,
    from_columns: &[String],
    valid_from_col: &str,
    valid_to_col: &str,
    tuples: &[Vec<String>],
) -> Result<HashMap<String, Vec<(i64, Option<i64>)>>, DomainError> {
    let mut out: HashMap<String, Vec<(i64, Option<i64>)>> = HashMap::new();
    if tuples.is_empty() {
        return Ok(out);
    }
    let q_froms: Vec<String> = from_columns.iter().map(|c| quote_ident(c)).collect();
    let rel = format!(
        "{alias}.{}.{}",
        quote_ident(schema),
        quote_ident(table)
    );
    let n_from = from_columns.len();
    let mut select_cols: Vec<String> = q_froms
        .iter()
        .map(|q| format!("CAST({q} AS VARCHAR)"))
        .collect();
    select_cols.push(format!("CAST({} AS VARCHAR)", quote_ident(valid_from_col)));
    select_cols.push(format!("CAST({} AS VARCHAR)", quote_ident(valid_to_col)));
    const CHUNK: usize = 2_000;
    for chunk in tuples.chunks(CHUNK) {
        let cast_tuple: String = q_froms
            .iter()
            .map(|q| format!("CAST({q} AS VARCHAR)"))
            .collect::<Vec<_>>()
            .join(", ");
        let pred = if n_from == 1 {
            let list = chunk
                .iter()
                .map(|p| {
                    format!(
                        "'{}'",
                        escape_sql_string(p.first().map(|s| s.as_str()).unwrap_or(""))
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("{cast_tuple} IN ({list})")
        } else {
            let values: String = chunk
                .iter()
                .map(|parts| {
                    let cells: String = parts
                        .iter()
                        .map(|p| format!("'{}'", escape_sql_string(p)))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("({cells})")
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("({cast_tuple}) IN ({values})")
        };
        let sql = format!(
            "SELECT {} FROM {rel} WHERE {pred}",
            select_cols.join(", ")
        );
        let mut stmt = conn
            .prepare(&sql)
            .map_err(|e| DomainError::internal(format!("SCD interval batch read {schema}.{table}: {e}")))?;
        let mut rows = stmt.query(params![]).map_err(|e| e.to_string())?;
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let mut parts = Vec::with_capacity(n_from);
            for i in 0..n_from {
                parts.push(row.get::<_, String>(i).map_err(|e| e.to_string())?);
            }
            let vf_raw = row
                .get::<_, String>(n_from)
                .map_err(|e| e.to_string())?;
            let vt_raw = row.get::<_, String>(n_from + 1).unwrap_or_default();
            if vf_raw.trim().is_empty() {
                continue;
            }
            let vf = parse_scd_bound(&vf_raw).map_err(|err| {
                format!(
                    "refused: live {valid_from_col} '{vf_raw}' for from {parts:?}: {err}"
                )
            })?;
            let vt = if vt_raw.trim().is_empty() {
                None
            } else {
                Some(parse_scd_bound(&vt_raw).map_err(|err| {
                    format!(
                        "refused: live {valid_to_col} '{vt_raw}' for from {parts:?}: {err}"
                    )
                })?)
            };
            out.entry(baseline_tuple_key(&parts))
                .or_default()
                .push((vf, vt));
        }
    }
    Ok(out)
}

/// Full-set entry validation. Duplicates are detected by canonical row identity
/// ([`KeyMapRowId`]): static = From; range SCD = From + `valid_from` (multi-version allowed).
fn validate_entries(
    entries: &[KeyMapEntry],
    output_arity: usize,
    valid_from_col: Option<&str>,
) -> Result<(), DomainError> {
    let mut seen = std::collections::HashSet::new();
    let out_n = output_arity.max(1);
    for e in entries {
        let parts: Vec<String> = e
            .from_parts.clone()
            .into_iter()
            .map(|p| p.trim().to_string())
            .collect();
        if parts.is_empty() || parts.iter().any(|p| p.is_empty()) {
            return Err("empty from part in KeyMap entries".into());
        }
        let outs = e.output_values.clone();
        if outs.len() != out_n || outs.iter().any(|v| v.is_empty()) {
            return Err(DomainError::validation(format!(
                "empty or incomplete outputs for from {parts:?} (need {out_n})"
            )));
        }
        let id = KeyMapRowId::from_entry_with_col(e, valid_from_col)?;
        if !seen.insert(id.token()) {
            return Err(DomainError::validation(format!("duplicate row {id:?}")));
        }
    }
    Ok(())
}

fn entry_output_by_name(
    row: &KeyMapEntry,
    output_columns: &[String],
    name: &str,
) -> Option<String> {
    if let Some(i) = output_columns
        .iter()
        .position(|c| c.eq_ignore_ascii_case(name))
    {
        return row.output_values.clone().get(i).cloned();
    }
    if name.eq_ignore_ascii_case("to") || output_columns.is_empty() {
        return Some(row.primary_to());
    }
    None
}

/// Compare frozen outputs + every editable attr.
/// Baseline `outputs` is name → value frozen at first local edit (required for
/// output concurrency; empty map skips output comparison).
fn entry_to_matches(
    baseline: &KeyMapDirtyBaseline,
    row: &KeyMapEntry,
    output_columns: &[String],
    editable: &[String],
) -> bool {
    for (name, expected) in &baseline.outputs {
        let got = entry_output_by_name(row, output_columns, name);
        if got.as_deref() != Some(expected.as_str()) {
            return false;
        }
    }
    for col in editable {
        let expected = match baseline.attrs.get(col) {
            None => None,
            Some(v) => v.as_deref(),
        };
        let got = row.attrs.get(col).map(String::as_str);
        if expected != got {
            return false;
        }
    }
    true
}

fn baseline_tuple_key(parts: &[String]) -> String {
    parts.join("\0")
}

fn read_entries_on_conn(
    conn: &duckdb::Connection,
    alias: &str,
    schema: &str,
    table: &str,
    from_columns: &[String],
    output_columns: &[String],
    editable: &[String],
    query: &KeyMapReadQuery,
) -> Result<(Vec<KeyMapEntry>, Option<u64>), DomainError> {
    let from_columns: Vec<String> = from_columns
        .iter()
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
        .collect();
    let output_columns: Vec<String> = output_columns
        .iter()
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
        .collect();
    if from_columns.is_empty() {
        return Err("from_columns required".into());
    }
    if output_columns.is_empty() {
        return Err("output_columns required".into());
    }
    let q_froms: Vec<String> = from_columns.iter().map(|c| quote_ident(c)).collect();
    let q_outs: Vec<String> = output_columns.iter().map(|c| quote_ident(c)).collect();
    let q_schema = quote_ident(schema);
    let q_table = quote_ident(table);
    let rel = format!("{alias}.{q_schema}.{q_table}");
    let n_from = from_columns.len();
    let n_out = output_columns.len();

    let mut select_cols: Vec<String> = q_froms
        .iter()
        .map(|q| format!("CAST({q} AS VARCHAR)"))
        .collect();
    for q in &q_outs {
        select_cols.push(format!("CAST({q} AS VARCHAR)"));
    }
    for c in editable {
        select_cols.push(format!("CAST({} AS VARCHAR)", quote_ident(c)));
    }
    let where_sql = read_where_sql(&q_froms, query)?;
    // Some(…) means exact mode (empty Some is rejected in read_where_sql).
    let exact_lookup = query.from_exact.is_some();

    let mut total_count = None;
    if query.limit.is_some() || query.offset.is_some() || !where_sql.is_empty() {
        let count_sql = format!("SELECT COUNT(*) FROM {rel}{where_sql}");
        let mut stmt = conn
            .prepare(&count_sql)
            .map_err(|e| DomainError::internal(format!("count {schema}.{table}: {e}")))?;
        let mut rows = stmt.query(params![]).map_err(|e| e.to_string())?;
        if let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let n: i64 = row.get(0).map_err(|e| e.to_string())?;
            total_count = Some(n.max(0) as u64);
        }
    }

    let order = q_froms.join(", ");
    let mut sql = format!(
        "SELECT {} FROM {rel}{where_sql} ORDER BY {order}",
        select_cols.join(", ")
    );
    // Exact key batch is already bounded by IN-list — never page-truncate it
    // (missing key must mean absent, not "fell off LIMIT").
    if !exact_lookup {
        if let Some(lim) = query.limit {
            sql.push_str(&format!(" LIMIT {lim}"));
        }
        if let Some(off) = query.offset {
            sql.push_str(&format!(" OFFSET {off}"));
        }
    }

    let mut stmt = conn.prepare(&sql).map_err(|e| {
        format!("read {schema}.{table}: {e} (check table exists and column names)")
    })?;
    let mut rows = stmt.query(params![]).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        let mut parts = Vec::with_capacity(n_from);
        for i in 0..n_from {
            let v: String = row.get(i).map_err(|e| e.to_string())?;
            parts.push(v);
        }
        let mut outs = Vec::with_capacity(n_out);
        for i in 0..n_out {
            outs.push(row.get::<_, String>(n_from + i).map_err(|e| e.to_string())?);
        }
        let mut attrs = BTreeMap::new();
        for (i, c) in editable.iter().enumerate() {
            let v: Option<String> = row.get(n_from + n_out + i).ok();
            if let Some(val) = v {
                attrs.insert(c.clone(), val);
            }
        }
        let mut entry = KeyMapEntry::parts_multi(parts, outs);
        entry.attrs = attrs;
        out.push(entry);
    }
    Ok((out, total_count))
}

/// Build WHERE for KeyMap reads. Prefix = editor search (ILIKE); exact = equality IN.
///
/// `from_exact` semantics:
/// - `None` — not an exact lookup (prefix / full page as usual)
/// - `Some([])` — validation error (must not become unbounded read)
/// - empty / blank parts — validation error (must not be silently dropped)
pub(crate) fn read_where_sql(
    q_froms: &[String],
    query: &KeyMapReadQuery,
) -> Result<String, DomainError> {
    if q_froms.is_empty() {
        return Err("from_columns required".into());
    }
    let prefix = query
        .from_prefix
        .as_ref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());

    if let Some(raw_keys) = query.from_exact.as_ref() {
        if prefix.is_some() {
            return Err(
                "read_key_map: from_prefix and from_exact are mutually exclusive".into(),
            );
        }
        if raw_keys.is_empty() {
            return Err(
                "read_key_map: from_exact is empty — refusing unbounded read".into(),
            );
        }
        const MAX_EXACT: usize = 512;
        if raw_keys.len() > MAX_EXACT {
            return Err(DomainError::validation(format!(
                "read_key_map: from_exact exceeds {MAX_EXACT} keys"
            )));
        }
        let arity = q_froms.len();
        let mut keys: Vec<Vec<String>> = Vec::with_capacity(raw_keys.len());
        for parts in raw_keys {
            if parts.is_empty() {
                return Err("read_key_map: from_exact key has no parts".into());
            }
            if parts.len() != arity {
                return Err(DomainError::validation(format!(
                    "read_key_map: from_exact arity mismatch (expected {arity}, got {})",
                    parts.len()
                )));
            }
            let trimmed: Vec<String> = parts.iter().map(|p| p.trim().to_string()).collect();
            if trimmed.iter().any(|p| p.is_empty()) {
                return Err(
                    "read_key_map: from_exact parts must be non-empty".into(),
                );
            }
            keys.push(trimmed);
        }
        if arity == 1 {
            let list: Vec<String> = keys
                .iter()
                .map(|p| format!("'{}'", escape_sql_string(&p[0])))
                .collect();
            return Ok(format!(
                " WHERE CAST({} AS VARCHAR) IN ({})",
                q_froms[0],
                list.join(", ")
            ));
        }
        let list: Vec<String> = keys
            .iter()
            .map(|parts| {
                let cells: Vec<String> = parts
                    .iter()
                    .map(|p| format!("'{}'", escape_sql_string(p)))
                    .collect();
                format!("({})", cells.join(", "))
            })
            .collect();
        let casts: Vec<String> = q_froms
            .iter()
            .map(|q| format!("CAST({q} AS VARCHAR)"))
            .collect();
        return Ok(format!(
            " WHERE ({}) IN ({})",
            casts.join(", "),
            list.join(", ")
        ));
    }

    if let Some(prefix) = prefix {
        // Prefix filter on the first From column (composite: primary key part).
        return Ok(format!(
            " WHERE CAST({} AS VARCHAR) ILIKE '{}%'",
            q_froms[0],
            escape_sql_string(prefix)
        ));
    }

    Ok(String::new())
}

/// Literal for a VALUES cell. Missing attr → SQL NULL (not `''`) so NULL round-trips
/// and an edit to one field does not blank other nullable columns.
fn sql_value_literal(v: Option<&str>) -> String {
    match v {
        None => "NULL".into(),
        Some(s) => format!("'{}'", escape_sql_string(s)),
    }
}

fn values_row(
    e: &KeyMapEntry,
    from_arity: usize,
    output_arity: usize,
    editable: &[String],
) -> String {
    let from_parts = e.from_parts.clone();
    let outs = e.output_values.clone();
    let mut parts = Vec::with_capacity(from_arity + output_arity + editable.len());
    for i in 0..from_arity {
        let v = from_parts.get(i).map(|s| s.trim()).unwrap_or("");
        parts.push(sql_value_literal(Some(v)));
    }
    for i in 0..output_arity {
        let v = outs.get(i).map(|s| s.as_str()).unwrap_or("");
        parts.push(sql_value_literal(Some(v)));
    }
    for c in editable {
        parts.push(sql_value_literal(e.attrs.get(c).map(|s| s.as_str())));
    }
    format!("({})", parts.join(", "))
}

fn values_alias_cols(from_arity: usize, output_arity: usize, editable: &[String]) -> String {
    let mut cols: Vec<String> = (0..from_arity).map(|i| format!("f{i}")).collect();
    for i in 0..output_arity {
        cols.push(format!("o{i}"));
    }
    for (i, _) in editable.iter().enumerate() {
        cols.push(format!("a{i}"));
    }
    cols.join(", ")
}

fn is_textual_pg_type(data_type: &str) -> bool {
    let dt = data_type.trim().to_ascii_lowercase();
    matches!(
        dt.as_str(),
        "text"
            | "character varying"
            | "character"
            | "citext"
            | "name"
            | "xml"
            | "json"
            | "jsonb"
            | "bytea"
            | "tsvector"
            | "tsquery"
    ) || dt.starts_with("character varying")
        || dt.starts_with("character(")
        || dt.starts_with("char(")
}

/// Normalize information_schema.data_type for use in `CAST(… AS …)`.
fn pg_cast_type(data_type: &str) -> String {
    let dt = data_type.trim().to_ascii_lowercase();
    match dt.as_str() {
        "" | "user-defined" | "array" => "text".into(),
        other => other.to_string(),
    }
}

/// Cast a VALUES text/NULL cell to the Postgres column type.
/// Non-text: empty string → NULL (UI may send `""` for cleared cells).
fn sql_cast_expr(value_ref: &str, data_type: &str) -> String {
    let ty = pg_cast_type(data_type);
    if is_textual_pg_type(&ty) {
        format!("CAST({value_ref} AS {ty})")
    } else {
        format!("CAST(NULLIF({value_ref}, '') AS {ty})")
    }
}

fn col_type_map(
    db: &DbSession,
    connection_string: &str,
    schema: &str,
    table: &str,
) -> Result<BTreeMap<String, String>, DomainError> {
    let cols = crate::postgres_catalog::describe_postgres_object(
        db,
        connection_string,
        schema,
        table,
    )?;
    Ok(cols
        .into_iter()
        .map(|c| (c.name, c.data_type))
        .collect())
}

/// Apply a dirty delta (ADR-0022 / ADR-0024 / ADR-0037): batched DELETE removed From tuples + UPDATE/INSERT upserts.
/// Preserves unselected / autogenerated columns on UPDATE.
pub fn write_key_map_delta_to_postgres(
    db: &DbSession,
    connection_string: &str,
    schema: &str,
    table: &str,
    from_columns: &[String],
    output_columns: &[String],
    editable: &[String],
    delta: &KeyMapDirtyDelta,
    expected_content_hash: Option<&str>,
) -> Result<KeyMapWriteResult, DomainError> {
    write_key_map_delta_to_postgres_ex(
        db,
        connection_string,
        schema,
        table,
        from_columns,
        output_columns,
        editable,
        delta,
        expected_content_hash,
        None,
    )
}

fn write_key_map_delta_to_postgres_ex(
    db: &DbSession,
    connection_string: &str,
    schema: &str,
    table: &str,
    from_columns: &[String],
    output_columns: &[String],
    editable: &[String],
    delta: &KeyMapDirtyDelta,
    expected_content_hash: Option<&str>,
    range_scd: Option<(String, String)>,
) -> Result<KeyMapWriteResult, DomainError> {
    write_key_map_delta_to_postgres_ex_mode(
        db,
        connection_string,
        schema,
        table,
        from_columns,
        output_columns,
        editable,
        delta,
        expected_content_hash,
        range_scd,
        false,
    )
}

fn write_key_map_delta_to_postgres_ex_mode(
    db: &DbSession,
    connection_string: &str,
    schema: &str,
    table: &str,
    from_columns: &[String],
    output_columns: &[String],
    editable: &[String],
    delta: &KeyMapDirtyDelta,
    expected_content_hash: Option<&str>,
    range_scd: Option<(String, String)>,
    // When true, ignore wire deletes and recompute the full-set deletion plan
    // from a live read after pg_advisory_xact_lock (no stale pre-TX plan).
    full_set_replace: bool,
) -> Result<KeyMapWriteResult, DomainError> {
    let schema = schema.trim();
    let table = table.trim();
    let from_columns: Vec<String> = from_columns
        .iter()
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
        .collect();
    let output_columns: Vec<String> = output_columns
        .iter()
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
        .collect();
    if schema.is_empty() || table.is_empty() {
        return Err("schema and table are required".into());
    }
    if from_columns.is_empty() || output_columns.is_empty() {
        return Err("from_columns and output_columns are required".into());
    }
    let from_set: std::collections::HashSet<&str> =
        from_columns.iter().map(|s| s.as_str()).collect();
    if output_columns.iter().any(|c| from_set.contains(c.as_str())) {
        return Err("from_columns and output_columns must be disjoint".into());
    }
    let arity = from_columns.len();
    let vf_col = range_scd.as_ref().map(|(vf, _)| vf.as_str());
    // Full-set: wire deletes are unused (replanned under lock). Validate upserts only.
    let probe = if full_set_replace {
        KeyMapDirtyDelta {
            upserts: delta.upserts.clone(),
            deleted: vec![],
            baselines: vec![],
        }
    } else {
        delta.clone()
    };
    let validated = validate_mapping_delta(&probe, arity, vf_col)?;
    apply_validated_delta_to_postgres(
        db,
        connection_string,
        schema,
        table,
        &from_columns,
        &output_columns,
        editable,
        &validated,
        expected_content_hash,
        range_scd,
        full_set_replace,
    )
}

/// Warehouse DELETE for validated row identities (single statement), or `None` when empty.
///
/// - Static: `WHERE (from…) IN (…)` (single column: plain `IN`).
/// - Range SCD: `WHERE (from…, valid_from) IN ((…, '…'), …)` — one version per identity;
///   other versions of the same business key stay.
fn delete_rows_sql(
    pg_rel: &str,
    q_froms: &[String],
    valid_from_col: Option<&str>,
    deletes: &[KeyMapRowId],
) -> Result<Option<String>, DomainError> {
    if deletes.is_empty() {
        return Ok(None);
    }
    let arity = q_froms.len();
    let mut cols: Vec<String> = q_froms.to_vec();
    if let Some(vf) = valid_from_col {
        cols.push(quote_ident(vf));
    }
    let mut tuples: Vec<String> = Vec::with_capacity(deletes.len());
    for id in deletes {
        if id.from_parts.len() != arity {
            return Err(DomainError::conflict(format!(
                "refused: delete from_parts len {} ≠ arity {arity}",
                id.from_parts.len()
            )));
        }
        let mut cells: Vec<String> = id
            .from_parts
            .iter()
            .map(|p| format!("'{}'", escape_sql_string(p)))
            .collect();
        match (valid_from_col, id.valid_from.as_deref()) {
            (None, None) => {}
            (Some(_), Some(vf)) => cells.push(format!("'{}'", escape_sql_string(vf))),
            (None, Some(_)) => {
                return Err(DomainError::conflict("refused: static map delete must not carry valid_from"))
            }
            (Some(col), None) => {
                return Err(DomainError::conflict(format!("refused: range SCD delete requires {col}")))
            }
        }
        tuples.push(if cells.len() == 1 {
            cells.remove(0)
        } else {
            format!("({})", cells.join(", "))
        });
    }
    let lhs = if cols.len() == 1 {
        cols[0].clone()
    } else {
        format!("({})", cols.join(", "))
    };
    Ok(Some(format!(
        "DELETE FROM {pg_rel} WHERE {lhs} IN ({})",
        tuples.join(", ")
    )))
}

/// Full-set write: live row identities that are absent from the submitted set.
///
/// Version-scoped for range SCD — dropping one version deletes only that row; a whole
/// business key is wiped only when none of its versions remain in `entries`.
#[allow(dead_code)] // unit tests + documentation of identity planning; runtime uses SQL anti-join
pub(crate) fn plan_full_set_deletes(
    live: &[KeyMapEntry],
    entries: &[KeyMapEntry],
    valid_from_col: Option<&str>,
) -> Result<Vec<KeyMapRowId>, DomainError> {
    let mut keep: std::collections::HashSet<String> = std::collections::HashSet::new();
    for e in entries {
        keep.insert(KeyMapRowId::from_entry_with_col(e, valid_from_col)?.token());
    }
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut out = Vec::new();
    for e in live {
        let id = KeyMapRowId::from_entry_with_col(e, valid_from_col)?;
        let token = id.token();
        if !keep.contains(&token) && seen.insert(token) {
            out.push(id);
        }
    }
    Ok(out)
}

/// SQL DELETE for full-set replace: drop every live row whose identity is absent from
/// `entries`. Evaluated inside the writer transaction (no Rust-side stale plan).
fn full_set_delete_sql(
    pg_rel: &str,
    q_froms: &[String],
    valid_from_col: Option<&str>,
    entries: &[KeyMapEntry],
) -> Result<String, DomainError> {
    if entries.is_empty() {
        return Ok(format!("DELETE FROM {pg_rel}"));
    }
    let arity = q_froms.len();
    let mut tuples = Vec::with_capacity(entries.len());
    for e in entries {
        let id = KeyMapRowId::from_entry_with_col(e, valid_from_col)?;
        if id.from_parts.len() != arity {
            return Err(DomainError::conflict(format!(
                "refused: upsert from_parts len {} ≠ arity {arity}",
                id.from_parts.len()
            )));
        }
        let mut cells: Vec<String> = id
            .from_parts
            .iter()
            .map(|p| format!("'{}'", escape_sql_string(p)))
            .collect();
        if let Some(vf) = id.valid_from.as_deref() {
            cells.push(format!("'{}'", escape_sql_string(vf)));
        }
        tuples.push(format!("({})", cells.join(", ")));
    }
    let mut vcols: Vec<String> = (0..arity).map(|i| format!("f{i}")).collect();
    let mut pred: Vec<String> = (0..arity)
        .map(|i| format!("CAST(m.{} AS VARCHAR) = v.f{i}", q_froms[i]))
        .collect();
    if let Some(vf) = valid_from_col {
        vcols.push("vf".into());
        pred.push(format!("CAST(m.{} AS VARCHAR) = v.vf", quote_ident(vf)));
    }
    Ok(format!(
        "DELETE FROM {pg_rel} AS m WHERE NOT EXISTS (\
           SELECT 1 FROM (VALUES {}) AS v({}) WHERE {}\
         )",
        tuples.join(", "),
        vcols.join(", "),
        pred.join(" AND ")
    ))
}

/// Post-mutation half-open SCD overlap guard for touched business keys (RAISE → TX abort).
fn scd_overlap_guard_sql(
    pg_rel: &str,
    q_froms: &[String],
    valid_from_col: &str,
    valid_to_col: &str,
    upserts: &[KeyMapEntry],
) -> Result<String, DomainError> {
    let arity = q_froms.len();
    let mut keys: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for e in upserts {
        if e.from_parts.len() != arity {
            continue;
        }
        let cells: Vec<String> = e
            .from_parts
            .iter()
            .map(|p| format!("'{}'", escape_sql_string(p.trim())))
            .collect();
        let tup = format!("({})", cells.join(", "));
        if seen.insert(tup.clone()) {
            keys.push(tup);
        }
    }
    if keys.is_empty() {
        return Ok(String::new());
    }
    let kcols: String = (0..arity).map(|i| format!("k{i}")).collect::<Vec<_>>().join(", ");
    let kpred: String = (0..arity)
        .map(|i| format!("CAST(m.{} AS VARCHAR) = k.k{i}", q_froms[i]))
        .collect::<Vec<_>>()
        .join(" AND ");
    // Adjacent touching [a,b)+[b,c) is OK; overlap when valid_to IS NULL OR valid_to > next_vf.
    Ok(format!(
        "DO $dwh$ BEGIN\n\
         IF EXISTS (\n\
           SELECT 1 FROM (\n\
             SELECT CAST(m.{vf} AS VARCHAR) AS vf,\n\
                    CAST(m.{vt} AS VARCHAR) AS vt,\n\
                    lead(CAST(m.{vf} AS VARCHAR)) OVER (\n\
                      PARTITION BY {parts} ORDER BY CAST(m.{vf} AS VARCHAR)\n\
                    ) AS next_vf\n\
             FROM {pg_rel} m\n\
             WHERE EXISTS (\n\
               SELECT 1 FROM (VALUES {keys}) AS k({kcols}) WHERE {kpred}\n\
             )\n\
           ) s\n\
           WHERE next_vf IS NOT NULL \
             AND (vt IS NULL OR btrim(vt) = '' OR vt > next_vf)\n\
         ) THEN\n\
           RAISE EXCEPTION 'refused: overlapping SCD ranges after write';\n\
         END IF;\n\
         END $dwh$;",
        vf = quote_ident(valid_from_col),
        vt = quote_ident(valid_to_col),
        parts = q_froms
            .iter()
            .map(|c| format!("m.{c}"))
            .collect::<Vec<_>>()
            .join(", "),
        pg_rel = pg_rel,
        keys = keys.join(", "),
        kcols = kcols,
        kpred = kpred,
    ))
}

fn apply_validated_delta_to_postgres(
    db: &DbSession,
    connection_string: &str,
    schema: &str,
    table: &str,
    from_columns: &[String],
    output_columns: &[String],
    editable: &[String],
    delta: &ValidatedMappingDelta,
    expected_content_hash: Option<&str>,
    range_scd: Option<(String, String)>,
    full_set_replace: bool,
) -> Result<KeyMapWriteResult, DomainError> {
    db.ensure_postgres()?;
    if let Some((vf_col, _)) = &range_scd {
        // Row identity needs the bound value: it must travel as an editable attr column.
        if !editable.iter().any(|c| c.trim() == vf_col) {
            return Err(DomainError::conflict(format!(
                "refused: range SCD requires {vf_col} among editable/stewardship columns"
            )));
        }
    }
    let q_froms: Vec<String> = from_columns.iter().map(|c| quote_ident(c)).collect();
    let q_outs: Vec<String> = output_columns.iter().map(|c| quote_ident(c)).collect();
    let pg_schema = quote_ident(schema);
    let pg_table = quote_ident(table);
    let pg_rel = format!("{pg_schema}.{pg_table}");
    let lock_key = advisory_lock_key(schema, table);
    let from_set: std::collections::HashSet<&str> =
        from_columns.iter().map(|s| s.as_str()).collect();
    let out_set: std::collections::HashSet<&str> =
        output_columns.iter().map(|s| s.as_str()).collect();
    let editable: Vec<String> = editable
        .iter()
        .map(|c| c.trim().to_string())
        .filter(|c| {
            !c.is_empty() && !from_set.contains(c.as_str()) && !out_set.contains(c.as_str())
        })
        .collect();
    let arity = from_columns.len();
    let out_n = output_columns.len();

    let type_map = col_type_map(db, connection_string, schema, table)?;
    let from_tys: Vec<&str> = from_columns
        .iter()
        .map(|c| type_map.get(c).map(|s| s.as_str()).unwrap_or("text"))
        .collect();
    let out_tys: Vec<&str> = output_columns
        .iter()
        .map(|c| type_map.get(c).map(|s| s.as_str()).unwrap_or("text"))
        .collect();
    let editable_tys: Vec<&str> = editable
        .iter()
        .map(|c| type_map.get(c).map(|s| s.as_str()).unwrap_or("text"))
        .collect();

    let baseline_list = delta.baseline_list();
    // col_type_map uses DuckDB ATTACH (same DSN). Mutations use a native
    // READ COMMITTED transaction so cooperating writers cannot lose updates.

    let mut client = connect_pg(connection_string)?;
    let tx_result = (|| -> Result<usize, DomainError> {
        // Explicit isolation: statement-visible commits after lock acquisition.
        pg_batch(
            &mut client,
            "BEGIN TRANSACTION ISOLATION LEVEL READ COMMITTED",
        )?;
        pg_batch(
            &mut client,
            &format!("SELECT pg_advisory_xact_lock({lock_key})"),
        )?;

        // Authoritative concurrency: after lock, before any mutation.
        if !full_set_replace && !baseline_list.is_empty() {
            verify_baselines_on_pg(
                &mut client,
                schema,
                table,
                from_columns,
                output_columns,
                &editable,
                range_scd.as_ref().map(|(vf, _)| vf.as_str()),
                &baseline_list,
            )?;
        } else if let Some(expected) = expected_content_hash
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let current = read_entries_on_pg(
                &mut client,
                schema,
                table,
                from_columns,
                output_columns,
                &editable,
            )?;
            let got = key_map_content_hash(&current);
            if got != expected {
                return Err(DomainError::conflict(
                    "refused: KeyMap changed concurrently (content hash mismatch)",
                ));
            }
        }

        if full_set_replace {
            let del = full_set_delete_sql(
                &pg_rel,
                &q_froms,
                range_scd.as_ref().map(|(vf, _)| vf.as_str()),
                delta.upserts(),
            )?;
            pg_batch(&mut client, &del)?;
        } else if let Some(del) = delete_rows_sql(
            &pg_rel,
            &q_froms,
            range_scd.as_ref().map(|(vf, _)| vf.as_str()),
            delta.deletes(),
        )? {
            pg_batch(&mut client, &del)?;
        }

        let written = delta.upserts().len();
        if written > 0 {
            let vcols = values_alias_cols(arity, out_n, &editable);
            let values = delta
                .upserts()
                .iter()
                .map(|e| values_row(e, arity, out_n, &editable))
                .collect::<Vec<_>>()
                .join(", ");
            let values_sql = format!("(VALUES {values}) AS v({vcols})");

            let mut set_parts: Vec<String> = (0..out_n)
                .map(|i| {
                    format!(
                        "{} = {}",
                        q_outs[i],
                        sql_cast_expr(&format!("v.o{i}"), out_tys[i])
                    )
                })
                .collect();
            for (i, c) in editable.iter().enumerate() {
                set_parts.push(format!(
                    "{} = {}",
                    quote_ident(c),
                    sql_cast_expr(&format!("v.a{i}"), editable_tys[i])
                ));
            }
            let mut join_pred: String = (0..arity)
                .map(|i| format!("CAST(m.{} AS VARCHAR) = v.f{i}", q_froms[i]))
                .collect::<Vec<_>>()
                .join(" AND ");
            if let Some((ref vf_col, _)) = range_scd {
                if let Some(ai) = editable.iter().position(|c| c == vf_col) {
                    join_pred.push_str(&format!(
                        " AND CAST(m.{} AS VARCHAR) = v.a{ai}",
                        quote_ident(vf_col)
                    ));
                }
            }
            pg_batch(
                &mut client,
                &format!(
                    "UPDATE {pg_rel} AS m SET {} FROM {values_sql} WHERE {join_pred}",
                    set_parts.join(", ")
                ),
            )?;

            let mut insert_cols: Vec<String> = q_froms.clone();
            insert_cols.extend(q_outs.iter().cloned());
            for c in &editable {
                insert_cols.push(quote_ident(c));
            }
            let mut select_cols: Vec<String> = (0..arity)
                .map(|i| sql_cast_expr(&format!("v.f{i}"), from_tys[i]))
                .collect();
            for i in 0..out_n {
                select_cols.push(sql_cast_expr(&format!("v.o{i}"), out_tys[i]));
            }
            for (i, _) in editable.iter().enumerate() {
                select_cols.push(sql_cast_expr(&format!("v.a{i}"), editable_tys[i]));
            }
            let mut exists_pred: String = (0..arity)
                .map(|i| format!("CAST(m.{} AS VARCHAR) = v.f{i}", q_froms[i]))
                .collect::<Vec<_>>()
                .join(" AND ");
            if let Some((ref vf_col, _)) = range_scd {
                if let Some(ai) = editable.iter().position(|c| c == vf_col) {
                    exists_pred.push_str(&format!(
                        " AND CAST(m.{} AS VARCHAR) = v.a{ai}",
                        quote_ident(vf_col)
                    ));
                }
            }
            pg_batch(
                &mut client,
                &format!(
                    "INSERT INTO {pg_rel} ({cols}) \
                     SELECT {sel} FROM {values_sql} \
                     WHERE NOT EXISTS (\
                       SELECT 1 FROM {pg_rel} m WHERE {exists_pred}\
                     )",
                    cols = insert_cols.join(", "),
                    sel = select_cols.join(", "),
                ),
            )?;

            if let Some((ref vf, ref vt)) = range_scd {
                let guard = scd_overlap_guard_sql(&pg_rel, &q_froms, vf, vt, delta.upserts())?;
                if !guard.is_empty() {
                    pg_batch(&mut client, &guard)?;
                }
            }
        }
        Ok(written)
    })();

    match tx_result {
        Ok(rows_written) => {
            pg_batch(&mut client, "COMMIT")?;
            Ok(KeyMapWriteResult {
                schema: schema.to_string(),
                table: table.to_string(),
                rows_written: rows_written as u64,
                created_table: false,
                content_hash: key_map_content_hash(delta.upserts()),
            })
        }
        Err(e) => {
            let _ = pg_batch(&mut client, "ROLLBACK");
            if e.message().contains("overlapping SCD") || matches!(e.kind(), dwh_pipeline::DomainErrorKind::Conflict) {
                Err(e)
            } else {
                Err(e)
            }
        }
    }
}

/// Full sync via upsert-by-from (no table wipe): delete Froms not in `entries`, upsert the rest.
pub fn write_key_map_to_postgres(
    db: &DbSession,
    connection_string: &str,
    schema: &str,
    table: &str,
    from_column: &str,
    to_column: &str,
    entries: &[KeyMapEntry],
    expected_content_hash: Option<&str>,
) -> Result<KeyMapWriteResult, DomainError> {
    write_key_map_to_postgres_ex(
        db,
        connection_string,
        schema,
        table,
        &[from_column.to_string()],
        &[to_column.to_string()],
        &[],
        entries,
        expected_content_hash,
    )
}

pub fn write_key_map_to_postgres_ex(
    db: &DbSession,
    connection_string: &str,
    schema: &str,
    table: &str,
    from_columns: &[String],
    output_columns: &[String],
    editable: &[String],
    entries: &[KeyMapEntry],
    expected_content_hash: Option<&str>,
) -> Result<KeyMapWriteResult, DomainError> {
    write_key_map_to_postgres_ex_scd(
        db,
        connection_string,
        schema,
        table,
        from_columns,
        output_columns,
        editable,
        entries,
        expected_content_hash,
        None,
    )
}

/// Full-set Source write. Deletes are live row identities ([`KeyMapRowId`]) absent from
/// `entries`; upserts are `entries`. For range SCD the delete set is version-scoped (no
/// From-wide wipe unless every version of a business key is gone); SCD resulting-state
/// overlap runs under the advisory lock.
///
/// Deletion is expressed as a SQL anti-join against the submitted set and runs in the
/// same `postgres_execute` as `pg_advisory_xact_lock` (DuckDB gives each execute its own
/// PG transaction). Optional `expected_content_hash` is checked optimistically before
/// that execute.
pub fn write_key_map_to_postgres_ex_scd(
    db: &DbSession,
    connection_string: &str,
    schema: &str,
    table: &str,
    from_columns: &[String],
    output_columns: &[String],
    editable: &[String],
    entries: &[KeyMapEntry],
    expected_content_hash: Option<&str>,
    range_scd: Option<(String, String)>,
) -> Result<KeyMapWriteResult, DomainError> {
    validate_entries(
        entries,
        output_columns.len(),
        range_scd.as_ref().map(|(vf, _)| vf.as_str()),
    )?;
    let delta = KeyMapDirtyDelta {
        upserts: entries.to_vec(),
        deleted: vec![],
        baselines: vec![],
    };
    write_key_map_delta_to_postgres_ex_mode(
        db,
        connection_string,
        schema,
        table,
        from_columns,
        output_columns,
        editable,
        &delta,
        expected_content_hash,
        range_scd,
        true,
    )
}

pub fn read_key_map_from_postgres(
    db: &DbSession,
    connection_string: &str,
    schema: &str,
    table: &str,
    from_column: &str,
    to_column: &str,
) -> Result<Vec<KeyMapEntry>, DomainError> {
    Ok(read_key_map_from_postgres_ex(
        db,
        connection_string,
        schema,
        table,
        &[from_column.to_string()],
        &[to_column.to_string()],
        &[],
        &KeyMapReadQuery::default(),
    )?
    .entries)
}

pub fn read_key_map_from_postgres_ex(
    db: &DbSession,
    connection_string: &str,
    schema: &str,
    table: &str,
    from_columns: &[String],
    output_columns: &[String],
    editable: &[String],
    query: &KeyMapReadQuery,
) -> Result<KeyMapReadResult, DomainError> {
    let schema = schema.trim();
    let table = table.trim();
    if schema.is_empty() || table.is_empty() {
        return Err("schema and table are required".into());
    }
    db.ensure_postgres()?;

    db.with_conn_domain(|conn| {
        let alias = ensure_pg_attached(conn, connection_string).map_err(DomainError::from)?;
        // Page-only read (ADR-0022 scale). content_hash is informational for the page;
        // Save concurrency uses per-From baselines in the dirty delta.
        let (entries, total_count) = read_entries_on_conn(
            conn,
            &alias,
            schema,
            table,
            from_columns,
            output_columns,
            editable,
            query,
        )?;
        let content_hash = key_map_content_hash(&entries);
        Ok(KeyMapReadResult {
            entries,
            content_hash,
            total_count,
        })
    })
}

pub fn write_key_map(
    db: &DbSession,
    map: &KeyMapDef,
    connection_string: &str,
) -> Result<KeyMapWriteResult, DomainError> {
    write_key_map_with_expected(db, map, connection_string, None)
}

pub fn write_key_map_with_expected(
    db: &DbSession,
    map: &KeyMapDef,
    connection_string: &str,
    expected_content_hash: Option<&str>,
) -> Result<KeyMapWriteResult, DomainError> {
    write_key_map_with_delta(db, map, connection_string, None, expected_content_hash)
}

pub fn write_key_map_with_delta(
    db: &DbSession,
    map: &KeyMapDef,
    connection_string: &str,
    delta: Option<&KeyMapDirtyDelta>,
    expected_content_hash: Option<&str>,
) -> Result<KeyMapWriteResult, DomainError> {
    // Definition validation always (storage/columns/time_mode). Entry body:
    // full write uses map.entries; dirty-delta validates upserts as the resulting
    // submitted set (warehouse overlap checked under advisory lock below).
    map.validate()?;
    if let Some(d) = delta {
        let mut probe = map.clone();
        probe.entries = d.upserts.clone();
        probe.validate()?;
    }
    match &map.storage {
        KeyMapStorage::Source { source, table, .. } => {
            let from_cols = map.from_columns.clone();
            let out_cols = map.output_columns.clone();
            let editable = map.stewardship_columns();
            if let Some(d) = delta {
                write_key_map_delta_to_postgres_ex(
                    db,
                    connection_string,
                    source,
                    table,
                    &from_cols,
                    &out_cols,
                    &editable,
                    d,
                    expected_content_hash,
                    map.is_range_scd().then(|| {
                        (map.valid_from_col_eff(), map.valid_to_col_eff())
                    }),
                )
            } else {
                write_key_map_to_postgres_ex_scd(
                    db,
                    connection_string,
                    source,
                    table,
                    &from_cols,
                    &out_cols,
                    &editable,
                    &map.entries,
                    expected_content_hash,
                    map.is_range_scd().then(|| {
                        (map.valid_from_col_eff(), map.valid_to_col_eff())
                    }),
                )
            }
        }
        KeyMapStorage::Seed => Err(
            "seed-backed KeyMap: write the CSV via export / push_key_map_to_export, not warehouse"
                .into(),
        ),
        KeyMapStorage::Ref { .. } => Err(
            "ref-backed KeyMap: warehouse write-back is not supported (dbt run owns the model). Use seed or source storage."
                .into(),
        ),
        KeyMapStorage::Query { .. } => Err(
            "query-backed KeyMap: write-back is not supported (ADR-0036). Edit the map query, not warehouse rows."
                .into(),
        ),
    }
}

pub fn read_key_map(
    db: &DbSession,
    map: &KeyMapDef,
    connection_string: &str,
) -> Result<Vec<KeyMapEntry>, DomainError> {
    Ok(read_key_map_with_hash(db, map, connection_string)?.entries)
}

pub fn read_key_map_with_hash(
    db: &DbSession,
    map: &KeyMapDef,
    connection_string: &str,
) -> Result<KeyMapReadResult, DomainError> {
    read_key_map_paged(db, map, connection_string, &KeyMapReadQuery::default())
}

pub fn read_key_map_paged(
    db: &DbSession,
    map: &KeyMapDef,
    connection_string: &str,
    query: &KeyMapReadQuery,
) -> Result<KeyMapReadResult, DomainError> {
    match &map.storage {
        KeyMapStorage::Source { source, table, .. } => read_key_map_from_postgres_ex(
            db,
            connection_string,
            source,
            table,
            &map.from_columns.clone(),
            &map.output_columns.clone(),
            &map.editable_columns,
            query,
        ),
        _ => Err("read_key_map: only source storage is supported".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_where_exact_equality_not_ilike() {
        let q = KeyMapReadQuery {
            from_exact: Some(vec![vec!["Acme%".into()], vec!["foo_bar".into()]]),
            ..Default::default()
        };
        let sql = read_where_sql(&["\"from\"".into()], &q).unwrap();
        assert!(
            sql.contains(" IN ("),
            "exact must use IN, got {sql}"
        );
        assert!(
            !sql.to_uppercase().contains("ILIKE"),
            "exact must not use ILIKE, got {sql}"
        );
        assert!(
            sql.contains("'Acme%'") && sql.contains("'foo_bar'"),
            "literals preserved (%, _ not wildcards): {sql}"
        );
    }

    #[test]
    fn read_where_exact_rejects_prefix_combo() {
        let q = KeyMapReadQuery {
            from_prefix: Some("A".into()),
            from_exact: Some(vec![vec!["A".into()]]),
            ..Default::default()
        };
        assert!(read_where_sql(&["\"from\"".into()], &q).is_err());
    }

    #[test]
    fn read_where_exact_composite_row_in() {
        let q = KeyMapReadQuery {
            from_exact: Some(vec![vec!["ERP".into(), "100".into()]]),
            ..Default::default()
        };
        let sql =
            read_where_sql(&["\"sys\"".into(), "\"code\"".into()], &q).unwrap();
        assert!(
            sql.contains("('ERP', '100')"),
            "composite row IN: {sql}"
        );
    }

    #[test]
    fn read_where_exact_empty_vec_refuses_unbounded() {
        let q = KeyMapReadQuery {
            from_exact: Some(vec![]),
            ..Default::default()
        };
        let err = read_where_sql(&["\"from\"".into()], &q).unwrap_err();
        assert!(err.to_string().contains("empty") && err.to_string().contains("unbounded"),
            "got {err}"
        );
    }

    #[test]
    fn read_where_exact_blank_parts_refuses() {
        let q = KeyMapReadQuery {
            from_exact: Some(vec![vec!["".into()]]),
            ..Default::default()
        };
        assert!(read_where_sql(&["\"from\"".into()], &q).is_err());
        let q2 = KeyMapReadQuery {
            from_exact: Some(vec![vec!["ERP".into(), "  ".into()]]),
            ..Default::default()
        };
        assert!(read_where_sql(&["\"sys\"".into(), "\"code\"".into()], &q2).is_err());
    }

    #[test]
    fn validated_static_delete_is_row_id_with_from_parts_only() {
        let delta = KeyMapDirtyDelta {
            upserts: vec![],
            deleted: vec![KeyMapRowId::static_key(vec![
                "SKU123".into(),
                "2024-06-01".into(),
            ])],
            baselines: vec![KeyMapDirtyBaseline {
                from_parts: vec!["SKU123".into(), "2024-06-01".into()],
                existed: true,
                ..Default::default()
            }],
        };
        let v = validate_mapping_delta(&delta, 2, None).unwrap();
        assert_eq!(
            v.deletes(),
            &[KeyMapRowId::static_key(vec![
                "SKU123".to_string(),
                "2024-06-01".to_string()
            ])]
        );
    }

    fn q(c: &str) -> String {
        quote_ident(c)
    }

    #[test]
    fn delete_sql_static_single_and_composite() {
        let one = delete_rows_sql(
            "s.t",
            &[q("from")],
            None,
            &[
                KeyMapRowId::static_key(vec!["A".into()]),
                KeyMapRowId::static_key(vec!["B'x".into()]),
            ],
        )
        .unwrap()
        .unwrap();
        assert_eq!(one, "DELETE FROM s.t WHERE \"from\" IN ('A', 'B''x')");

        let two = delete_rows_sql(
            "s.t",
            &[q("sys"), q("code")],
            None,
            &[KeyMapRowId::static_key(vec!["ERP".into(), "1".into()])],
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            two,
            "DELETE FROM s.t WHERE (\"sys\", \"code\") IN (('ERP', '1'))"
        );
        assert!(delete_rows_sql("s.t", &[q("from")], None, &[]).unwrap().is_none());
    }

    #[test]
    fn delete_sql_scd_targets_one_version() {
        let sql = delete_rows_sql(
            "s.t",
            &[q("from")],
            Some("valid_from"),
            &[
                KeyMapRowId::versioned(vec!["A".into()], "2020-01-01"),
                KeyMapRowId::versioned(vec!["B".into()], "2021-01-01"),
            ],
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            sql,
            "DELETE FROM s.t WHERE (\"from\", \"valid_from\") IN \
             (('A', '2020-01-01'), ('B', '2021-01-01'))"
        );
        // Identity shape must match the map mode.
        assert!(delete_rows_sql(
            "s.t",
            &[q("from")],
            Some("valid_from"),
            &[KeyMapRowId::static_key(vec!["A".into()])],
        )
        .is_err());
        assert!(delete_rows_sql(
            "s.t",
            &[q("from")],
            None,
            &[KeyMapRowId::versioned(vec!["A".into()], "2020-01-01")],
        )
        .is_err());
    }

    fn scd_live(from: &str, vf: &str) -> KeyMapEntry {
        let mut e = KeyMapEntry::pair(from, "out");
        e.attrs.insert("valid_from".into(), vf.into());
        e
    }

    #[test]
    fn full_set_scd_delete_one_version_keeps_others() {
        let live = vec![
            scd_live("A", "2019-01-01"),
            scd_live("A", "2020-01-01"),
            scd_live("A", "2021-01-01"),
        ];
        // New set drops only the 2020 version of A.
        let entries = vec![scd_live("A", "2019-01-01"), scd_live("A", "2021-01-01")];
        let dels = plan_full_set_deletes(&live, &entries, Some("valid_from")).unwrap();
        assert_eq!(dels, vec![KeyMapRowId::versioned(vec!["A".into()], "2020-01-01")]);

        // Resulting delta validates: upserts are the new entries, delete is version-scoped.
        let delta = KeyMapDirtyDelta {
            upserts: entries,
            deleted: dels,
            baselines: vec![],
        };
        let v = validate_mapping_delta(&delta, 1, Some("valid_from")).unwrap();
        assert_eq!(v.deletes().len(), 1);
        assert_eq!(v.upserts().len(), 2);
    }

    #[test]
    fn full_set_scd_wipes_business_key_only_when_all_versions_gone() {
        let live = vec![scd_live("A", "2019-01-01"), scd_live("A", "2020-01-01"), scd_live("B", "2020-01-01")];
        let entries = vec![scd_live("B", "2020-01-01")];
        let dels = plan_full_set_deletes(&live, &entries, Some("valid_from")).unwrap();
        assert_eq!(dels.len(), 2);
        assert!(dels.iter().all(|d| d.from_parts == vec!["A".to_string()]));
    }

    #[test]
    fn full_set_static_deletes_missing_from_tuples() {
        let live = vec![KeyMapEntry::pair("A", "x"), KeyMapEntry::pair("B", "y")];
        let entries = vec![KeyMapEntry::pair("B", "z")];
        let dels = plan_full_set_deletes(&live, &entries, None).unwrap();
        assert_eq!(dels, vec![KeyMapRowId::static_key(vec!["A".into()])]);
    }

    #[test]
    fn full_set_scd_live_row_without_valid_from_refused() {
        let live = vec![KeyMapEntry::pair("A", "x")];
        let err = plan_full_set_deletes(&live, &[], Some("valid_from")).unwrap_err();
        assert!(err.to_string().contains("requires valid_from"), "{err}");
    }

    #[test]
    fn validate_entries_allows_scd_multi_version_refuses_same_version() {
        let ok = vec![scd_live("A", "2020-01-01"), scd_live("A", "2021-01-01")];
        validate_entries(&ok, 1, Some("valid_from")).unwrap();
        let dup = vec![scd_live("A", "2020-01-01"), scd_live("A", "2020-01-01")];
        assert!(validate_entries(&dup, 1, Some("valid_from"))
            .unwrap_err().to_string().contains("duplicate row"));
        // Static maps still refuse same From twice.
        let static_dup = vec![KeyMapEntry::pair("A", "x"), KeyMapEntry::pair("A", "y")];
        assert!(validate_entries(&static_dup, 1, None).is_err());
    }

    #[test]
    fn baseline_to_match_ignores_non_editable_row_attrs() {
        let b = KeyMapDirtyBaseline {
            from_parts: vec!["A".into()],
            valid_from: None,
            existed: true,
            // Frozen outputs are compared (empty map skips output comparison).
            outputs: BTreeMap::from([("to".to_string(), "X".to_string())]),
            attrs: BTreeMap::new(),
        };
        let outs = vec!["to".into()];
        let mut row = KeyMapEntry::pair("A", "X");
        row.attrs.insert("note".into(), "extra".into());
        // `note` not in editable → ignored (autogenerated / unselected cols).
        assert!(entry_to_matches(&b, &row, &outs, &[]));
        row.output_values = vec!["Z".into()];
        assert!(!entry_to_matches(&b, &row, &outs, &[]));
    }

    #[test]
    fn baseline_multi_outputs_match_by_name() {
        let mut outputs = BTreeMap::new();
        outputs.insert("product_id".into(), "P1".into());
        outputs.insert("variant".into(), "V1".into());
        let b = KeyMapDirtyBaseline {
            from_parts: vec!["A".into()],
            valid_from: None,
            existed: true,
            outputs,
            attrs: BTreeMap::new(),
        };
        let cols = vec!["product_id".into(), "variant".into()];
        let row = KeyMapEntry::parts_multi(vec!["A".into()], vec!["P1".into(), "V1".into()]);
        assert!(entry_to_matches(&b, &row, &cols, &[]));
        let bad = KeyMapEntry::parts_multi(vec!["A".into()], vec!["P1".into(), "V2".into()]);
        assert!(!entry_to_matches(&b, &bad, &cols, &[]));
    }

    #[test]
    fn baseline_null_attr_conflicts_when_filled() {
        let mut attrs = BTreeMap::new();
        attrs.insert("note".into(), None); // explicit SQL NULL
        let b = KeyMapDirtyBaseline {
            from_parts: vec!["A".into()],
            valid_from: None,
            existed: true,
            outputs: BTreeMap::new(),
            attrs,
        };
        let outs = vec!["to".into()];
        let editable = vec!["note".into()];
        let mut row = KeyMapEntry::pair("A", "X");
        // Still NULL → ok.
        assert!(entry_to_matches(&b, &row, &outs, &editable));
        // Concurrent fill NULL → value must refuse.
        row.attrs.insert("note".into(), "filled".into());
        assert!(!entry_to_matches(&b, &row, &outs, &editable));
        // Empty string is also not NULL.
        row.attrs.insert("note".into(), "".into());
        assert!(!entry_to_matches(&b, &row, &outs, &editable));
        // Explicit empty-string baseline ≠ NULL row.
        let mut empty_attrs = BTreeMap::new();
        empty_attrs.insert("note".into(), Some("".into()));
        let b_empty = KeyMapDirtyBaseline {
            from_parts: vec!["A".into()],
            valid_from: None,
            existed: true,
            outputs: BTreeMap::new(),
            attrs: empty_attrs,
        };
        row.attrs.remove("note");
        assert!(!entry_to_matches(&b_empty, &row, &outs, &editable));
        row.attrs.insert("note".into(), "".into());
        assert!(entry_to_matches(&b_empty, &row, &outs, &editable));
    }

    #[test]
    fn baseline_attr_value_must_match() {
        let mut attrs = BTreeMap::new();
        attrs.insert("note".into(), Some("old".into()));
        let b = KeyMapDirtyBaseline {
            from_parts: vec!["A".into()],
            valid_from: None,
            existed: true,
            outputs: BTreeMap::new(),
            attrs,
        };
        let outs = vec!["to".into()];
        let editable = vec!["note".into()];
        let mut row = KeyMapEntry::pair("A", "X");
        row.attrs.insert("note".into(), "old".into());
        assert!(entry_to_matches(&b, &row, &outs, &editable));
        row.attrs.insert("note".into(), "new".into());
        assert!(!entry_to_matches(&b, &row, &outs, &editable));
        row.attrs.remove("note");
        assert!(!entry_to_matches(&b, &row, &outs, &editable));
    }

    #[test]
    fn content_hash_order_independent() {
        let a = vec![
            KeyMapEntry::pair("www", "web"),
            KeyMapEntry::pair("shop", "store"),
        ];
        let b = vec![a[1].clone(), a[0].clone()];
        assert_eq!(key_map_content_hash(&a), key_map_content_hash(&b));
    }

    #[test]
    fn content_hash_includes_attrs() {
        let mut e = KeyMapEntry::pair("a", "b");
        e.attrs.insert("note".into(), "x".into());
        let plain = KeyMapEntry::pair("a", "b");
        assert_ne!(key_map_content_hash(&[e]), key_map_content_hash(&[plain]));
    }

    #[test]
    fn content_hash_preserves_leading_zeros() {
        let a = vec![KeyMapEntry::pair("001", "online")];
        let b = vec![KeyMapEntry::pair("1", "online")];
        assert_ne!(key_map_content_hash(&a), key_map_content_hash(&b));
    }

    #[test]
    fn soft_migrate_entry_without_attrs() {
        let e: KeyMapEntry = serde_json::from_str(r#"{"from":"a","to":"b"}"#).unwrap();
        assert!(e.attrs.is_empty());
    }

    #[test]
    fn values_row_only_includes_editable_attrs() {
        let mut e = KeyMapEntry::pair("a", "b");
        e.attrs.insert("note".into(), "x".into());
        e.attrs.insert("ignored".into(), "y".into());
        let row = values_row(&e, 1, 1, &["note".into()]);
        assert!(row.contains("'x'"));
        assert!(!row.contains("'y'"), "unselected attr must not be in upsert VALUES");
    }

    #[test]
    fn values_row_missing_attr_is_sql_null_not_empty_string() {
        let e = KeyMapEntry::pair("a", "b");
        let row = values_row(&e, 1, 1, &["note".into()]);
        assert_eq!(row, "('a', 'b', NULL)");
    }

    #[test]
    fn values_row_multi_output() {
        let e = KeyMapEntry::parts_multi(vec!["a".into()], vec!["p".into(), "v".into()]);
        let row = values_row(&e, 1, 2, &[]);
        assert_eq!(row, "('a', 'p', 'v')");
    }

    #[test]
    fn values_row_empty_string_attr_stays_quoted_empty() {
        let mut e = KeyMapEntry::pair("a", "b");
        e.attrs.insert("note".into(), "".into());
        let row = values_row(&e, 1, 1, &["note".into()]);
        assert_eq!(row, "('a', 'b', '')");
    }

    #[test]
    fn sql_cast_expr_text_keeps_empty_string() {
        assert_eq!(
            sql_cast_expr("v.a0", "character varying"),
            "CAST(v.a0 AS character varying)"
        );
    }

    #[test]
    fn sql_cast_expr_numeric_nullif_empty() {
        assert_eq!(
            sql_cast_expr("v.a0", "integer"),
            "CAST(NULLIF(v.a0, '') AS integer)"
        );
        assert_eq!(
            sql_cast_expr("v.to_val", "boolean"),
            "CAST(NULLIF(v.to_val, '') AS boolean)"
        );
    }

    #[test]
    fn scd_adjacent_half_open_touching_ok_overlap_refused() {
        // [2020,2021) then [2021,∞) — touching, no overlap
        let ok = vec![
            (parse_scd_bound("2020-01-01").unwrap(), Some(parse_scd_bound("2021-01-01").unwrap())),
            (parse_scd_bound("2021-01-01").unwrap(), None),
        ];
        refuse_sorted_interval_overlap("s1", &ok).expect("touching");
        let bad = vec![
            (parse_scd_bound("2020-01-01").unwrap(), Some(parse_scd_bound("2021-06-01").unwrap())),
            (parse_scd_bound("2021-01-01").unwrap(), None),
        ];
        let err = refuse_sorted_interval_overlap("s1", &bad).expect_err("overlap");
        assert!(err.to_string().contains("overlapping SCD"), "{err}");
    }

    fn scd_entry(from: &str, vf: &str, vt: Option<&str>) -> KeyMapEntry {
        let mut e = KeyMapEntry::pair(from, "out");
        e.attrs.insert("valid_from".into(), vf.into());
        if let Some(end) = vt {
            e.attrs.insert("valid_to".into(), end.into());
        }
        e
    }

    fn live_map(ivals: Vec<(i64, Option<i64>)>) -> HashMap<String, Vec<(i64, Option<i64>)>> {
        let mut m = HashMap::new();
        m.insert(baseline_tuple_key(&["s1".into()]), ivals);
        m
    }

    fn propose(upserts: &[KeyMapEntry]) -> (BTreeMap<String, Vec<(i64, Option<i64>)>>, BTreeMap<String, Vec<i64>>) {
        let (proposed, replace_vf, _) =
            proposed_scd_intervals(upserts, 1, "valid_from", "valid_to").unwrap();
        (proposed, replace_vf)
    }

    #[test]
    fn scd_resulting_state_excludes_replaced_valid_from_identity() {
        let live = live_map(vec![
            (parse_scd_bound("2020-01-01").unwrap(), Some(parse_scd_bound("2021-01-01").unwrap())),
            (parse_scd_bound("2021-01-01").unwrap(), None),
        ]);
        let (proposed, replace_vf) = propose(&[scd_entry(
            "s1",
            "2020-01-01",
            Some("2020-06-01"),
        )]);
        refuse_scd_resulting_state(&live, proposed, &replace_vf).expect("replace same valid_from");
    }

    #[test]
    fn scd_resulting_state_update_outputs_only_ok() {
        let vf = parse_scd_bound("2020-01-01").unwrap();
        let vt = Some(parse_scd_bound("2021-01-01").unwrap());
        let live = live_map(vec![(vf, vt)]);
        let (proposed, replace_vf) = propose(&[scd_entry("s1", "2020-01-01", Some("2021-01-01"))]);
        refuse_scd_resulting_state(&live, proposed, &replace_vf).expect("output-only replace");
    }

    #[test]
    fn scd_resulting_state_update_interval_boundaries_ok() {
        let vf = parse_scd_bound("2020-01-01").unwrap();
        let live = live_map(vec![(vf, Some(parse_scd_bound("2021-01-01").unwrap()))]);
        let (proposed, replace_vf) = propose(&[scd_entry("s1", "2020-01-01", Some("2022-01-01"))]);
        refuse_scd_resulting_state(&live, proposed, &replace_vf).expect("boundary replace");
    }

    #[test]
    fn scd_resulting_state_insert_non_overlapping_ok() {
        let live = live_map(vec![(
            parse_scd_bound("2020-01-01").unwrap(),
            Some(parse_scd_bound("2021-01-01").unwrap()),
        )]);
        let (proposed, replace_vf) = propose(&[scd_entry("s1", "2021-01-01", None)]);
        refuse_scd_resulting_state(&live, proposed, &replace_vf).expect("adjacent insert");
    }

    #[test]
    fn scd_resulting_state_genuine_overlap_refused() {
        let live = live_map(vec![(
            parse_scd_bound("2020-01-01").unwrap(),
            Some(parse_scd_bound("2021-01-01").unwrap()),
        )]);
        let (proposed, replace_vf) = propose(&[scd_entry("s1", "2020-06-01", Some("2022-01-01"))]);
        let err = refuse_scd_resulting_state(&live, proposed, &replace_vf).expect_err("overlap");
        assert!(err.to_string().contains("overlapping SCD"), "{err}");
    }

    #[test]
    fn scd_resulting_state_delete_and_replace_in_one_delta() {
        // After From-wide delete under lock, live for this key is empty; only proposed remains.
        let live = HashMap::new();
        let (proposed, replace_vf) = propose(&[scd_entry("s1", "2022-01-01", None)]);
        refuse_scd_resulting_state(&live, proposed, &replace_vf).expect("delete+replace");
    }

    #[test]
    fn scd_resulting_state_multiple_versions_same_business_key() {
        let v0 = parse_scd_bound("2019-01-01").unwrap();
        let v1 = parse_scd_bound("2020-01-01").unwrap();
        let v2 = parse_scd_bound("2021-01-01").unwrap();
        let live = live_map(vec![(v0, Some(v1)), (v1, Some(v2)), (v2, None)]);
        let (proposed, replace_vf) = propose(&[scd_entry("s1", "2020-01-01", Some("2020-06-01"))]);
        refuse_scd_resulting_state(&live, proposed, &replace_vf)
            .expect("multi-version middle replace");
    }

    #[test]
    fn scd_full_set_proposed_self_overlap_refused() {
        let live = HashMap::new();
        let (proposed, replace_vf) = propose(&[
            scd_entry("s1", "2020-01-01", Some("2021-06-01")),
            scd_entry("s1", "2021-01-01", None),
        ]);
        let err = refuse_scd_resulting_state(&live, proposed, &replace_vf).expect_err("self");
        assert!(err.to_string().contains("overlapping SCD"), "{err}");
    }

    #[test]
    fn duckdb_level_transaction_rolls_back_failed_insert() {
        let conn = duckdb::Connection::open_in_memory().expect("duckdb");
        conn.execute_batch(
            "CREATE TABLE keymap_t(from_k VARCHAR, to_k VARCHAR);\
             INSERT INTO keymap_t VALUES ('www', 'web');",
        )
        .unwrap();

        conn.execute_batch("BEGIN TRANSACTION").unwrap();
        conn.execute_batch("DELETE FROM keymap_t").unwrap();
        let insert_err = conn.execute_batch(
            "INSERT INTO keymap_t SELECT from_k, to_k FROM __keymap_missing_relation__",
        );
        assert!(insert_err.is_err());
        conn.execute_batch("ROLLBACK").unwrap();

        let mut stmt = conn.prepare("SELECT from_k, to_k FROM keymap_t").unwrap();
        let mut rows = stmt.query([]).unwrap();
        let row = rows.next().unwrap().expect("row must survive rollback");
        let from: String = row.get(0).unwrap();
        assert_eq!(from, "www");
    }
}
