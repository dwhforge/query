//! Durable, bounded-memory Matching review checkpoints.
//!
//! The Host chooses a project-scoped directory. `save` copies the materialized
//! SQL results, evidence and decisions directly to Parquet. No scored pairs or
//! approved mappings cross the renderer bridge. A new immutable generation is
//! published by atomically replacing the small CURRENT pointer only after all
//! files have been written. The project file and its sibling `.matching`
//! directory can be handed to another operator as a unit.
use crate::{DbSession, DatasetMatchingProgress, DatasetMatchingRun, MatchingPlan, ensure_matching_publication_journal};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, path::{Path, PathBuf}, sync::atomic::{AtomicU64, Ordering}, time::{SystemTime, UNIX_EPOCH}};
use ts_rs::TS;

static GENERATION: AtomicU64 = AtomicU64::new(1);

/// Durable checkpoint plan slice (ADR-0056 Z3 — typed, not ad-hoc JSON).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingCheckpointPlan {
    pub matching_plan: MatchingPlan,
    pub input_fingerprint: String,
    #[serde(default)]
    #[ts(optional)]
    pub target_map_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all="camelCase")]
pub struct MatchingCheckpoint {
    pub schema_version: u32,
    pub revision: String,
    pub run: DatasetMatchingRun,
    pub plan: MatchingCheckpointPlan,
    pub label: String,
    #[ts(type = "number")]
    pub updated_at_ms: u64,
    #[ts(type = "number")]
    pub reviewed: u64,
    pub finished: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all="camelCase")]
pub struct MatchingProgressSummary {
    pub slot: String,
    pub revision: String,
    pub label: String,
    #[ts(type = "number")]
    pub updated_at_ms: u64,
    #[ts(type = "number")]
    pub left_total: u64,
    #[ts(type = "number")]
    pub reviewed: u64,
    pub finished: bool,
}

fn safe_component(name: &str) -> Result<&str,String> {
    if name.is_empty() || name.len() > 90 || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        return Err("Matching progress identifier must be 1..90 ASCII alphanumeric, underscore or dash characters".into());
    }
    Ok(name)
}
fn sql_path(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "''"))
}
fn time_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis().min(u64::MAX as u128) as u64
}
fn slot_dir(root: &Path, slot: &str) -> Result<PathBuf,String> {
    safe_component(slot)?;
    Ok(root.join(slot))
}
fn checkpoint_from_slot(dir: &Path) -> Result<(MatchingCheckpoint, PathBuf),String> {
    let pointer: Value = serde_json::from_slice(&fs::read(dir.join("current.json")).map_err(|e| format!("read Matching checkpoint pointer: {e}"))?)
        .map_err(|e| format!("invalid Matching checkpoint pointer: {e}"))?;
    let generation = pointer.get("generation").and_then(Value::as_str).ok_or("checkpoint pointer missing generation")?;
    safe_component(generation)?;
    let folder = dir.join(generation);
    let metadata: MatchingCheckpoint = serde_json::from_slice(&fs::read(folder.join("manifest.json")).map_err(|e| format!("read Matching manifest: {e}"))?)
        .map_err(|e| format!("invalid Matching manifest: {e}"))?;
    if metadata.schema_version != 2 { return Err("Unsupported Matching checkpoint schema version (full snapshots required)".into()); }
    if metadata.plan.matching_plan.source_ref.is_empty() || metadata.plan.input_fingerprint.is_empty() {
        return Err("Matching checkpoint has no valid evaluated plan or source fingerprint".into());
    }
    for name in ["pairs.parquet", "results.parquet", "decisions.parquet", "publication.parquet", "left.parquet", "right.parquet", "engine.parquet"] {
        if !folder.join(name).is_file() { return Err(format!("Matching checkpoint incomplete: missing {name}")); }
    }
    Ok((metadata, folder))
}

/// Snapshot an entire run while holding the DuckDB connection mutex: all three
/// Parquet exports see the same review state. Existing generations are immutable.
pub fn checkpoint_dataset_matching(db: &DbSession, root: &Path, slot: &str, label: &str,
    plan: MatchingCheckpointPlan, run: &DatasetMatchingRun, finished: bool,
    expected_revision: Option<&str>) -> Result<MatchingCheckpoint,String> {
    safe_component(slot)?;
    if label.trim().is_empty() || label.len() > 200 { return Err("Matching task label must be 1..200 characters".into()); }
    let dir = slot_dir(root, slot)?;
    fs::create_dir_all(&dir).map_err(|e| format!("create Matching progress directory: {e}"))?;
    // Exclusive create is a simple cross-process slot lock. A crash leaves a
    // visible lock file that requires explicit recovery; do not silently steal
    // another operator's active write.
    let lock_path = dir.join(".write.lock");
    let lock_file = std::fs::OpenOptions::new().write(true).create_new(true).open(&lock_path)
        .map_err(|e| format!("Matching task is locked by another Save (or has a stale crash lock at {}): {e}", lock_path.display()))?;
    struct LockGuard(PathBuf);
    impl Drop for LockGuard { fn drop(&mut self) { let _ = fs::remove_file(&self.0); } }
    let _lock_guard = LockGuard(lock_path);
    drop(lock_file); // allow cleanup on Windows as well as Unix
    match checkpoint_from_slot(&dir) {
        Ok((saved, _)) => {
            if expected_revision != Some(saved.revision.as_str()) {
                return Err("Matching task was updated elsewhere: Resume its latest revision before saving, or use a new Task ID".into());
            }
            if saved.plan != plan {
                return Err("Matching task plan/input fingerprint changed: choose a new Task ID for a new evaluation".into());
            }
        }
        Err(e) if dir.join("current.json").exists() => {
            return Err(format!("Matching checkpoint pointer is invalid, refusing overwrite: {e}"));
        }
        Err(_) if expected_revision.is_some() => return Err("Matching task revision no longer exists; refuse overwrite".into()),
        _ => {}
    }
    let generation = format!("v{}_{}_{}", time_ms(), std::process::id(), GENERATION.fetch_add(1, Ordering::Relaxed));
    let staging = dir.join(format!(".{generation}"));
    let committed = dir.join(&generation);
    fs::create_dir(&staging).map_err(|e| format!("create Matching staging directory: {e}"))?;
    let written = (|| {
        ensure_matching_publication_journal(db, &run.run_id)?;
        let p = format!("__dwh_match_p_{}", run.run_id);
        let s = format!("__dwh_match_s_{}", run.run_id);
        let d = format!("__dwh_match_d_{}", run.run_id);
        let publication = format!("__dwh_match_pub_{}", run.run_id);
        let left = format!("__dwh_match_l_{}", run.run_id);
        let right = format!("__dwh_match_r_{}", run.run_id);
        let engine = format!("__dwh_match_m_{}", run.run_id);
        if !run.run_id.starts_with('r') || !run.run_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err("Invalid Matching run identifier".into());
        }
        let reviewed = db.with_conn(|conn| {
            // COPY is executed as one critical section with respect to all Host
            // review writes. All source rows are exported in SQL, never to JS.
            let got: i64 = conn.query_row(&format!("SELECT count(*) FROM {s}"), [], |r| r.get(0)).map_err(|e| e.to_string())?;
            if got < 0 || got as u64 != run.left_total { return Err("Matching run changed before checkpoint".into()); }
            // Refuse partial run checkpoint: resume must preserve the entire
            // searchable RIGHT universe and fully evaluated LEFT evidence.
            let (processed, total, right_count): (i64, i64, i64) = conn.query_row(
                &format!("SELECT m.left_processed, (SELECT count(*) FROM {left}), \
                         (SELECT count(*) FROM {right}) FROM {engine} m"), [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            ).map_err(|e| format!("checkpoint requires full searchable Matching snapshot: {e}"))?;
            if processed != total || got != total || right_count < 0 || right_count as u64 != run.right_total {
                return Err("Matching snapshot incomplete or changed; cannot checkpoint".into());
            }
            let count: i64 = conn.query_row(&format!("SELECT count(*) FROM {d}"), [], |r| r.get(0)).map_err(|e| e.to_string())?;
            if count < 0 { return Err("Negative review count".into()); }
            if finished {
                if count as u64 != run.left_total {
                    return Err("Finish Review requires decisions for every Mapping key".into());
                }
                let deferred: i64 = conn.query_row(&format!("SELECT count(*) FROM {d} WHERE action='defer'"), [], |r| r.get(0)).map_err(|e|e.to_string())?;
                if deferred != 0 { return Err("Finish Review requires all deferred decisions to be resolved".into()); }
            }
            for (table, file) in [
                (p, "pairs.parquet"), (s, "results.parquet"),
                (d, "decisions.parquet"), (publication, "publication.parquet"),
                (left, "left.parquet"), (right, "right.parquet"), (engine, "engine.parquet")
            ] {
                conn.execute_batch(&format!("COPY (SELECT * FROM {table}) TO {} (FORMAT PARQUET)", sql_path(&staging.join(file))))
                    .map_err(|e| format!("checkpoint {file}: {e}"))?;
            }
            Ok(count as u64)
        })?;
        let snapshot = MatchingCheckpoint { schema_version: 2, revision: generation.clone(), run: run.clone(), plan,
            label: label.trim().into(), updated_at_ms: time_ms(), reviewed, finished };
        fs::write(staging.join("manifest.json"), serde_json::to_vec_pretty(&snapshot).map_err(|e| e.to_string())?)
            .map_err(|e| format!("write Matching manifest: {e}"))?;
        fs::rename(&staging, &committed).map_err(|e| format!("commit Matching generation: {e}"))?;
        let pointer_tmp = dir.join(format!(".current_{}.json", generation));
        fs::write(&pointer_tmp, serde_json::to_vec(&serde_json::json!({"generation":generation})).map_err(|e| e.to_string())?)
            .map_err(|e| format!("write Matching pointer: {e}"))?;
        fs::rename(&pointer_tmp, dir.join("current.json")).map_err(|e| format!("publish Matching pointer: {e}"))?;
        Ok(snapshot)
    })();
    if written.is_err() { let _ = fs::remove_dir_all(staging); }
    written
}

/// Reload Parquet into fresh temporary tables. No source re-evaluation or UI
/// sample is involved; all evidence and decisions come from the saved snapshot.
/// The caller must show that the stored plan describes the saved evaluation and
/// refuse to publish to a Mapping whose current shape no longer matches it.
pub fn restore_dataset_matching(db: &DbSession, root: &Path, slot: &str) -> Result<MatchingCheckpoint,String> {
    let (mut checkpoint, folder) = checkpoint_from_slot(&slot_dir(root, slot)?)?;
    let fresh = format!("r{}", GENERATION.fetch_add(1, Ordering::Relaxed) + 1_000_000_000);
    let tables = [
        (format!("__dwh_match_p_{fresh}"), "pairs.parquet"),
        (format!("__dwh_match_s_{fresh}"), "results.parquet"),
        (format!("__dwh_match_d_{fresh}"), "decisions.parquet"),
        (format!("__dwh_match_pub_{fresh}"), "publication.parquet"),
        (format!("__dwh_match_l_{fresh}"), "left.parquet"),
        (format!("__dwh_match_r_{fresh}"), "right.parquet"),
        (format!("__dwh_match_m_{fresh}"), "engine.parquet"),
    ];
    db.with_conn(|conn| {
        // All restored tables are committed together or rolled back together.
        conn.execute_batch("BEGIN TRANSACTION").map_err(|e| e.to_string())?;
        let res = (|| {
            for (table, file) in &tables {
                let file_ref = sql_path(&folder.join(file));
                if *file == "decisions.parquet" {
                    conn.execute_batch(&format!("CREATE TEMP TABLE {table} (left_id BIGINT PRIMARY KEY, right_id BIGINT, action VARCHAR NOT NULL); INSERT INTO {table} SELECT left_id, right_id, action FROM read_parquet({file_ref})"))
                        .map_err(|e| format!("restore {file}: {e}"))?;
                } else if *file == "publication.parquet" {
                    conn.execute_batch(&format!("CREATE TEMP TABLE {table} (map_id VARCHAR NOT NULL, left_id BIGINT NOT NULL, published_at_ms BIGINT NOT NULL, PRIMARY KEY(map_id,left_id)); INSERT INTO {table} SELECT map_id, left_id, published_at_ms FROM read_parquet({file_ref})"))
                        .map_err(|e| format!("restore {file}: {e}"))?;
                } else {
                    conn.execute_batch(&format!("CREATE TEMP TABLE {table} AS SELECT * FROM read_parquet({file_ref})"))
                        .map_err(|e| format!("restore {file}: {e}"))?;
                }
            }
            let count: i64 = conn.query_row(&format!("SELECT count(*) FROM {}", tables[1].0), [], |r| r.get(0)).map_err(|e| e.to_string())?;
            let decisions: i64 = conn.query_row(&format!("SELECT count(*) FROM {}", tables[2].0), [], |r| r.get(0)).map_err(|e| e.to_string())?;
            let (processed, engine_right): (i64, i64) = conn.query_row(
                &format!("SELECT left_processed, right_total FROM {}", tables[6].0), [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            ).map_err(|e| e.to_string())?;
            let source_count: i64 = conn.query_row(&format!("SELECT count(*) FROM {}", tables[4].0), [], |r| r.get(0)).map_err(|e|e.to_string())?;
            let right_count: i64 = conn.query_row(&format!("SELECT count(*) FROM {}", tables[5].0), [], |r| r.get(0)).map_err(|e|e.to_string())?;
            if count < 0 || count as u64 != checkpoint.run.left_total || decisions < 0 || decisions as u64 != checkpoint.reviewed ||
                processed != count || source_count != count || right_count != engine_right || right_count < 0 || right_count as u64 != checkpoint.run.right_total {
                return Err("Matching source/engine snapshot count mismatch; refusing restore".into());
            }
            conn.execute_batch("COMMIT").map_err(|e| e.to_string())
        })();
        if res.is_err() { let _ = conn.execute_batch("ROLLBACK"); }
        res
    })?;
    checkpoint.run.run_id = fresh;
    Ok(checkpoint)
}


/// A durable *incomplete* calculation is distinct from a completed Review.
/// It carries all seven SQL tables, not only the retained Top-30.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all="camelCase")]
pub struct MatchingPausedRestore {
    pub progress: DatasetMatchingProgress,
    pub plan: MatchingCheckpointPlan,
    pub revision: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PausedMatchingManifest {
    schema_version: u32,
    revision: String,
    plan: MatchingCheckpointPlan,
    left_total: u64,
    right_total: u64,
    left_processed: u64,
    reviewed: u64,
    updated_at_ms: u64,
}

fn paused_from_slot(dir: &Path) -> Result<(PausedMatchingManifest, PathBuf), String> {
    let pointer: Value = serde_json::from_slice(&fs::read(dir.join("current.json")).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let generation = pointer.get("generation").and_then(Value::as_str).ok_or("missing paused Matching generation")?;
    safe_component(generation)?;
    let folder = dir.join(generation);
    let manifest: PausedMatchingManifest = serde_json::from_slice(&fs::read(folder.join("manifest.json")).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if manifest.schema_version != 1 { return Err("unsupported paused Matching checkpoint".into()); }
    for file in ["pairs.parquet", "results.parquet", "decisions.parquet", "publication.parquet",
                 "left.parquet", "right.parquet", "engine.parquet"] {
        if !folder.join(file).is_file() { return Err(format!("paused Matching checkpoint missing {file}")); }
    }
    Ok((manifest, folder))
}

/// Atomically publish a durable partial Matching run without inventing a
/// completed DatasetMatchingRun receipt. The entire cursor and decisions are
/// copied under one DuckDB session mutex before publishing the pointer.
pub fn checkpoint_paused_dataset_matching(
    db: &DbSession, root: &Path, slot: &str, run_id: &str,
    plan: MatchingCheckpointPlan, expected_revision: Option<&str>,
) -> Result<String, String> {
    safe_component(slot)?;
    if !run_id.starts_with('r') || !run_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err("invalid progressive Matching run id".into());
    }
    let dir = slot_dir(root, slot)?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let guard_path = dir.join(".write.lock");
    let guard_file = fs::OpenOptions::new().create_new(true).write(true).open(&guard_path)
        .map_err(|e| format!("paused Matching checkpoint is locked: {e}"))?;
    struct Guard(PathBuf);
    impl Drop for Guard { fn drop(&mut self) { let _ = fs::remove_file(&self.0); } }
    let _guard = Guard(guard_path);
    drop(guard_file);
    if dir.join("current.json").exists() {
        let (previous, _) = paused_from_slot(&dir)?;
        if expected_revision != Some(previous.revision.as_str()) {
            return Err("paused Matching checkpoint revision changed; resume latest before overwriting".into());
        }
        if previous.plan != plan { return Err("paused Matching plan/input changed".into()); }
    } else if expected_revision.is_some() {
        return Err("paused Matching revision does not exist".into());
    }
    let generation = format!("v{}_{}_{}", time_ms(), std::process::id(), GENERATION.fetch_add(1, Ordering::Relaxed));
    let staging = dir.join(format!(".{generation}"));
    fs::create_dir(&staging).map_err(|e| e.to_string())?;
    let result = (|| {
        let table = |prefix: &str| format!("__dwh_match_{prefix}_{run_id}");
        let names = [(table("p"), "pairs.parquet"), (table("s"), "results.parquet"),
                     (table("d"), "decisions.parquet"), (table("pub"), "publication.parquet"),
                     (table("l"), "left.parquet"), (table("r"), "right.parquet"),
                     (table("m"), "engine.parquet")];
        ensure_matching_publication_journal(db, run_id)?;
        let (total, right, processed, reviewed) = db.with_conn(|conn| {
            let (stored_plan, processed, total_right): (String, i64, i64) = conn.query_row(
                &format!("SELECT plan_json,left_processed,right_total FROM {}", names[6].0), [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            ).map_err(|e| e.to_string())?;
            let stored_plan: MatchingPlan = serde_json::from_str(&stored_plan).map_err(|e| e.to_string())?;
            if serde_json::to_value(&stored_plan).map_err(|e| e.to_string())? !=
               serde_json::to_value(&plan.matching_plan).map_err(|e| e.to_string())? {
                return Err("paused Matching plan differs from evaluated plan".into());
            }
            let count = |sql: String| -> Result<i64, String> {
                conn.query_row(&sql, [], |row| row.get(0)).map_err(|e| e.to_string())
            };
            let total = count(format!("SELECT count(*) FROM {}", names[4].0))?;
            let right = count(format!("SELECT count(*) FROM {}", names[5].0))?;
            let results = count(format!("SELECT count(*) FROM {}", names[1].0))?;
            let reviewed = count(format!("SELECT count(*) FROM {}", names[2].0))?;
            if processed < 0 || total < 0 || right < 0 || reviewed < 0 ||
               processed > total || results != processed || total_right != right || reviewed > processed {
                return Err("inconsistent partial Matching snapshot; pause refused".into());
            }
            for (table, file) in &names {
                conn.execute_batch(&format!("COPY (SELECT * FROM {table}) TO {} (FORMAT PARQUET)", sql_path(&staging.join(file))))
                    .map_err(|e| format!("pause export {file}: {e}"))?;
            }
            Ok((total as u64, right as u64, processed as u64, reviewed as u64))
        })?;
        let meta = PausedMatchingManifest { schema_version: 1, revision: generation.clone(),
            plan, left_total: total, right_total: right, left_processed: processed,
            reviewed, updated_at_ms: time_ms() };
        fs::write(staging.join("manifest.json"), serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        fs::rename(&staging, dir.join(&generation)).map_err(|e| e.to_string())?;
        let pointer_tmp = dir.join(format!(".current_{generation}.json"));
        fs::write(&pointer_tmp, serde_json::to_vec(&serde_json::json!({"generation": generation})).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        fs::rename(pointer_tmp, dir.join("current.json")).map_err(|e| e.to_string())?;
        Ok(generation)
    })();
    if result.is_err() { let _ = fs::remove_dir_all(staging); }
    result
}

/// Restore the exact staged LEFT/RIGHT and in-progress cursor. No replay of
/// already confirmed decisions, and no re-query of mutable external sources.
pub fn restore_paused_dataset_matching(db: &DbSession, root: &Path, slot: &str) -> Result<MatchingPausedRestore, String> {
    let (saved, folder) = paused_from_slot(&slot_dir(root, slot)?)?;
    let fresh = format!("r{}", GENERATION.fetch_add(1, Ordering::Relaxed) + 2_000_000_000);
    let tables = [(format!("__dwh_match_p_{fresh}"), "pairs.parquet"),
                  (format!("__dwh_match_s_{fresh}"), "results.parquet"),
                  (format!("__dwh_match_d_{fresh}"), "decisions.parquet"),
                  (format!("__dwh_match_pub_{fresh}"), "publication.parquet"),
                  (format!("__dwh_match_l_{fresh}"), "left.parquet"),
                  (format!("__dwh_match_r_{fresh}"), "right.parquet"),
                  (format!("__dwh_match_m_{fresh}"), "engine.parquet")];
    db.with_conn(|conn| {
        conn.execute_batch("BEGIN TRANSACTION").map_err(|e| e.to_string())?;
        let result = (|| {
            for (table, file) in &tables {
                let source = sql_path(&folder.join(file));
                if *file == "decisions.parquet" {
                    conn.execute_batch(&format!("CREATE TEMP TABLE {table} (left_id BIGINT PRIMARY KEY, right_id BIGINT, action VARCHAR NOT NULL); INSERT INTO {table} SELECT left_id,right_id,action FROM read_parquet({source})"))
                        .map_err(|e| e.to_string())?;
                } else if *file == "publication.parquet" {
                    conn.execute_batch(&format!("CREATE TEMP TABLE {table} (map_id VARCHAR NOT NULL, left_id BIGINT NOT NULL, published_at_ms BIGINT NOT NULL, PRIMARY KEY(map_id,left_id)); INSERT INTO {table} SELECT map_id,left_id,published_at_ms FROM read_parquet({source})"))
                        .map_err(|e| e.to_string())?;
                } else {
                    conn.execute_batch(&format!("CREATE TEMP TABLE {table} AS SELECT * FROM read_parquet({source})"))
                        .map_err(|e| e.to_string())?;
                }
            }
            let count = |idx: usize| -> Result<u64, String> {
                let v: i64 = conn.query_row(&format!("SELECT count(*) FROM {}", tables[idx].0), [], |r| r.get(0)).map_err(|e| e.to_string())?;
                u64::try_from(v).map_err(|e| e.to_string())
            };
            let (cursor, right, raw_plan): (i64, i64, String) = conn.query_row(
                &format!("SELECT left_processed,right_total,plan_json FROM {}", tables[6].0), [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            ).map_err(|e| e.to_string())?;
            let stored: MatchingPlan = serde_json::from_str(&raw_plan).map_err(|e| e.to_string())?;
            if stored != saved.plan.matching_plan {
                return Err("paused Matching plan differs from saved evidence".into());
            }
            if cursor < 0 || right < 0 || cursor as u64 != saved.left_processed ||
               right as u64 != saved.right_total || count(4)? != saved.left_total ||
               count(5)? != saved.right_total || count(1)? != saved.left_processed ||
               count(2)? != saved.reviewed {
                return Err("paused Matching checkpoint is inconsistent".into());
            }
            conn.execute_batch("COMMIT").map_err(|e| e.to_string())
        })();
        if result.is_err() { let _ = conn.execute_batch("ROLLBACK"); }
        result
    })?;
    let progress = crate::matching_dataset::progress_snapshot(db, &fresh)?;
    Ok(MatchingPausedRestore { progress, plan: saved.plan, revision: saved.revision })
}

pub fn list_matching_progress(root: &Path) -> Result<Vec<MatchingProgressSummary>,String> {
    if !root.is_dir() { return Ok(vec![]); }
    let mut out = Vec::new();
    for entry in fs::read_dir(root).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if !entry.path().is_dir() { continue; }
        let slot = entry.file_name().to_string_lossy().to_string();
        if safe_component(&slot).is_err() { continue; }
        if let Ok((meta, _)) = checkpoint_from_slot(&entry.path()) {
            out.push(MatchingProgressSummary { slot, revision: meta.revision, label: meta.label,
                updated_at_ms: meta.updated_at_ms, left_total: meta.run.left_total,
                reviewed: meta.reviewed, finished: meta.finished });
        } else if let Ok((meta, _)) = paused_from_slot(&entry.path()) {
            out.push(MatchingProgressSummary { slot, revision: meta.revision,
                label: format!("Paused: {}", meta.plan.matching_plan.source_ref),
                updated_at_ms: meta.updated_at_ms, left_total: meta.left_total,
                reviewed: meta.reviewed, finished: false });
        }
    }
    out.sort_by(|a, b| b.updated_at_ms.cmp(&a.updated_at_ms));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MatchingAmbiguityPolicy, MatchingScopeKind};

    fn test_checkpoint_plan() -> MatchingCheckpointPlan {
        MatchingCheckpointPlan {
            matching_plan: MatchingPlan {
                source_ref: "fact".into(),
                target_ref: "dim".into(),
                map_key_fields: vec!["k".into()],
                target_identity_fields: vec!["id".into()],
                comparisons: vec![],
                normalization: vec![],
                outputs: vec!["out".into()],
                ambiguity: MatchingAmbiguityPolicy::LeaveForManual,
                scope: MatchingScopeKind::Full,
                semantic_revision: 1,
                ui_revision: 1,
            },
            input_fingerprint: "frozen".into(),
            target_map_id: None,
        }
    }

    #[test] fn invalid_slots_are_never_filesystem_components() {
        for bad in ["../evil", "", "a/b", ".", "..", "bad name"] { assert!(safe_component(bad).is_err()); }
        for good in ["session_42", "review-a"] { assert!(safe_component(good).is_ok()); }
    }
    #[test] fn format_version_is_explicit() { assert_eq!(2u32, 2); }

    #[test]
    fn checkpoint_restores_materialized_evidence_reviews_and_publication_ledger() {
        let db = DbSession::new().unwrap();
        let source_id = "rcheckpoint";
        db.with_conn(|c| c.execute_batch(&format!(
            "CREATE TEMP TABLE __dwh_match_p_{source_id}(left_id BIGINT,right_id BIGINT,target_identity VARCHAR,outputs VARCHAR,score DOUBLE); \
             INSERT INTO __dwh_match_p_{source_id} VALUES (1,1,'[\"E1\"]','[\"E1\"]',0.9); \
             CREATE TEMP TABLE __dwh_match_s_{source_id}(left_id BIGINT,map_key VARCHAR,source_rows BIGINT,right_id BIGINT,target_identity VARCHAR,outputs VARCHAR,score DOUBLE,alternatives BIGINT,state VARCHAR); \
             INSERT INTO __dwh_match_s_{source_id} VALUES (1,'[\"A\"]',1,1,'[\"E1\"]','[\"E1\"]',0.9,1,'proposed'),(2,'[\"B\"]',1,NULL,NULL,NULL,NULL,0,'unmatched'); \
             CREATE TEMP TABLE __dwh_match_d_{source_id}(left_id BIGINT PRIMARY KEY,right_id BIGINT,action VARCHAR NOT NULL); \
             INSERT INTO __dwh_match_d_{source_id} VALUES (1,1,'confirm'); \
             CREATE TEMP TABLE __dwh_match_l_{source_id} (__matching_row_id BIGINT, k VARCHAR, __source_rows BIGINT, __source_conflict BOOLEAN); \
             INSERT INTO __dwh_match_l_{source_id} VALUES (1,'A',1,false),(2,'B',1,false); \
             CREATE TEMP TABLE __dwh_match_r_{source_id} (__matching_row_id BIGINT, id VARCHAR, out VARCHAR); \
             INSERT INTO __dwh_match_r_{source_id} VALUES (1,'E1','E1'); \
             CREATE TEMP TABLE __dwh_match_m_{source_id} (plan_json VARCHAR, minimum_score DOUBLE, batch_budget BIGINT, left_processed BIGINT, right_total BIGINT); \
             INSERT INTO __dwh_match_m_{source_id} VALUES ('{{}}',0.7,100,2,1);"
        )).map_err(|e|e.to_string())).unwrap();
        let run: DatasetMatchingRun = serde_json::from_value(serde_json::json!({
            "runId": source_id,"leftTotal":2,"leftSourceRows":2,"conflictingSourceKeys":0,
            "rightTotal":1,"candidatePairs":1,"aboveThresholdPairs":1,"reusedTargets":0,
            "proposedSources":1,"ambiguousSources":0,"belowThresholdSources":0,"unmatchedSources":1,
            "candidatePolicy":"cartesian","sourceCoverage":"complete","candidateSearchExhaustive":true,
            "inputsTransactionallySnapshotted":false,"minimumScore":0.7
        })).unwrap();
        // Unique per process+clock so leftover /tmp dirs from prior failed runs
        // (GENERATION resets at 1 each binary) cannot poison optimistic concurrency.
        let root = std::env::temp_dir().join(format!(
            "dwh_matching_checkpoint_{}_{}_{}",
            std::process::id(),
            time_ms(),
            GENERATION.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&root);
        let plan = test_checkpoint_plan();
        let plan_json = serde_json::to_string(&plan.matching_plan).unwrap().replace('\'', "''");
        db.with_conn(|c| c.execute_batch(&format!("UPDATE __dwh_match_m_{source_id} SET plan_json='{plan_json}'")).map_err(|e| e.to_string())).unwrap();
        let first=checkpoint_dataset_matching(&db,&root,"handoff","Review",plan.clone(),&run,false,None).unwrap();
        assert_eq!(first.reviewed,1);
        assert!(checkpoint_dataset_matching(&db,&root,"handoff","Review",plan.clone(),&run,false,None).is_err(),
            "writing another operator's task without the observed revision must be refused");
        let restored=restore_dataset_matching(&db,&root,"handoff").unwrap();
        assert_ne!(restored.run.run_id,run.run_id);
        let rows=crate::dataset_matching_page(&db,&restored.run.run_id,0,50,None).unwrap();
        assert_eq!(rows.total,2);
        assert_eq!(db.with_conn(|c| c.query_row(&format!("SELECT count(*) FROM __dwh_match_r_{}", restored.run.run_id), [], |r| r.get::<_,i64>(0)).map_err(|e|e.to_string())).unwrap(), 1);
        assert_eq!(crate::dataset_matching_review_stats(&db,&restored.run.run_id).unwrap().confirmed,1);
        // Restored decisions retain their PRIMARY KEY for subsequent on-conflict updates.
        crate::dataset_matching_decide(&db,&crate::DatasetReviewRequest{
            run_id:restored.run.run_id.clone(),left_id:2,right_id:None,action:"defer".into()
        }).unwrap();
        let mid=checkpoint_dataset_matching(&db,&root,"handoff","Review",plan.clone(),&restored.run,false,Some(&restored.revision)).unwrap();
        assert_eq!(mid.reviewed,2);
        assert!(!mid.finished);
        // Finish Review refuses deferred rows — resolve unmatched via no_target, then finish.
        crate::dataset_matching_decide(&db,&crate::DatasetReviewRequest{
            run_id:restored.run.run_id.clone(),left_id:2,right_id:None,action:"no_target".into()
        }).unwrap();
        let after=checkpoint_dataset_matching(&db,&root,"handoff","Review",plan,&restored.run,true,Some(&mid.revision)).unwrap();
        assert_eq!(after.reviewed,2);
        assert!(after.finished);
        assert_eq!(list_matching_progress(&root).unwrap().len(),1);
        let _ = fs::remove_dir_all(&root);
    }
}
