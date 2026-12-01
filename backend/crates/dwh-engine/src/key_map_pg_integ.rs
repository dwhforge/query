//! Live PostgreSQL Host→warehouse KeyMap mutation tests (Phase 1a).
//!
//! Requires `DWH_PG_DSN` (e.g. `postgresql://dwh@127.0.0.1:55432/dwh_phase1a_test`).
//! Skips cleanly when unset.

use crate::key_map_write::advisory_lock_key;
use crate::{
    write_key_map_with_delta, write_key_map_with_expected, DbSession, KeyMapDirtyBaseline,
    KeyMapDirtyDelta,
};
use dwh_pipeline::{KeyMapDef, KeyMapEntry, KeyMapRowId, KeyMapStorage, KeyMapTimeMode};
use std::collections::BTreeMap;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::{Duration, Instant};

fn dsn() -> Option<String> {
    std::env::var("DWH_PG_DSN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn psql(dsn: &str, sql: &str) {
    let run = Command::new("psql")
        .arg(dsn)
        .arg("-v")
        .arg("ON_ERROR_STOP=1")
        .arg("-c")
        .arg(sql)
        .output()
        .expect("psql is required when DWH_PG_DSN is set");
    assert!(
        run.status.success(),
        "psql failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
}

fn psql_query(dsn: &str, sql: &str) -> String {
    let run = Command::new("psql")
        .arg(dsn)
        .arg("-tA")
        .arg("-c")
        .arg(sql)
        .output()
        .expect("psql");
    assert!(
        run.status.success(),
        "psql query failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    String::from_utf8_lossy(&run.stdout).trim().to_string()
}

fn static_map(id: &str, schema: &str, table: &str) -> KeyMapDef {
    let mut map = KeyMapDef::new(id, id);
    map.storage = KeyMapStorage::Source {
        source: schema.into(),
        table: table.into(),
        connection_id: Some("conn_pg".into()),
        db_schema: Some(schema.into()),
    };
    map.from_columns = vec!["supplier_id".into()];
    map.output_columns = vec!["product_id".into()];
    map
}

fn scd_map(id: &str, schema: &str, table: &str) -> KeyMapDef {
    let mut map = static_map(id, schema, table);
    map.time_mode = KeyMapTimeMode::RangeScd;
    map.valid_from_column = Some("valid_from".into());
    map.valid_to_column = Some("valid_to".into());
    map
}

fn scd_entry(from: &str, out: &str, vf: &str, vt: Option<&str>) -> KeyMapEntry {
    let mut e = KeyMapEntry::pair(from, out);
    e.attrs.insert("valid_from".into(), vf.into());
    if let Some(end) = vt {
        e.attrs.insert("valid_to".into(), end.into());
    }
    e
}

#[test]
fn live_manual_source_bind_upsert_read_and_hash_concurrency() {
    let Some(dsn) = dsn() else {
        eprintln!("SKIP live_manual_source_bind: DWH_PG_DSN unset");
        return;
    };
    psql(
        &dsn,
        "DROP SCHEMA IF EXISTS dwh_p1a_manual CASCADE; \
         CREATE SCHEMA dwh_p1a_manual; \
         CREATE TABLE dwh_p1a_manual.static_map ( \
           supplier_id text PRIMARY KEY, \
           product_id text NOT NULL \
         ); \
         INSERT INTO dwh_p1a_manual.static_map VALUES ('s0', 'p0');",
    );
    let db = DbSession::new().expect("duckdb");
    let mut map = static_map("km_manual", "dwh_p1a_manual", "static_map");
    map.entries = vec![
        KeyMapEntry::pair("s0", "p0"),
        KeyMapEntry::pair("s1", "p1"),
    ];
    // Manual Source bind: no import registry — write_key_map_with_delta is the engine path
    // Host gates with source_write_refusal; here we exercise warehouse mutation directly.
    let w = write_key_map_with_expected(&db, &map, &dsn, None).expect("full-set write");
    assert_eq!(w.rows_written, 2);
    assert_eq!(
        psql_query(
            &dsn,
            "SELECT count(*) FROM dwh_p1a_manual.static_map WHERE supplier_id IN ('s0','s1')"
        ),
        "2"
    );

    // Concurrent content-hash refuse: stale hash after independent update.
    psql(
        &dsn,
        "UPDATE dwh_p1a_manual.static_map SET product_id = 'p0x' WHERE supplier_id = 's0'",
    );
    let err = write_key_map_with_expected(&db, &map, &dsn, Some(&w.content_hash))
        .expect_err("stale hash");
    assert!(err.to_string().contains("content hash mismatch") || err.to_string().contains("concurrently"),
        "{err}"
    );
    assert_eq!(
        psql_query(
            &dsn,
            "SELECT product_id FROM dwh_p1a_manual.static_map WHERE supplier_id = 's0'"
        ),
        "p0x",
        "failed write must not clobber concurrent change"
    );
}

#[test]
fn live_scd_multi_version_delete_one_and_boundary_update() {
    let Some(dsn) = dsn() else {
        eprintln!("SKIP live_scd_multi_version: DWH_PG_DSN unset");
        return;
    };
    psql(
        &dsn,
        "DROP SCHEMA IF EXISTS dwh_p1a_scd CASCADE; \
         CREATE SCHEMA dwh_p1a_scd; \
         CREATE TABLE dwh_p1a_scd.scd_map ( \
           supplier_id text NOT NULL, \
           product_id text NOT NULL, \
           valid_from date NOT NULL, \
           valid_to date, \
           PRIMARY KEY (supplier_id, valid_from) \
         );",
    );
    let db = DbSession::new().expect("duckdb");
    let mut map = scd_map("km_scd", "dwh_p1a_scd", "scd_map");
    map.entries = vec![
        scd_entry("s1", "pA", "2020-01-01", Some("2021-01-01")),
        scd_entry("s1", "pB", "2021-01-01", Some("2022-01-01")),
        scd_entry("s1", "pC", "2022-01-01", None),
        scd_entry("s2", "qA", "2020-01-01", None),
    ];
    write_key_map_with_expected(&db, &map, &dsn, None).expect("seed multi-version");
    assert_eq!(
        psql_query(&dsn, "SELECT count(*) FROM dwh_p1a_scd.scd_map"),
        "4"
    );

    // Delete only the middle version of s1; keep others + s2.
    let delta = KeyMapDirtyDelta {
        upserts: vec![],
        deleted: vec![KeyMapRowId::versioned(vec!["s1".into()], "2021-01-01")],
        baselines: vec![KeyMapDirtyBaseline {
            from_parts: vec!["s1".into()],
            valid_from: Some("2021-01-01".into()),
            existed: true,
            outputs: BTreeMap::from([("product_id".into(), "pB".into())]),
            attrs: BTreeMap::from([
                ("valid_from".into(), Some("2021-01-01".into())),
                ("valid_to".into(), Some("2022-01-01".into())),
            ]),
        }],
    };
    write_key_map_with_delta(&db, &map, &dsn, Some(&delta), None).expect("delete one version");
    assert_eq!(
        psql_query(&dsn, "SELECT count(*) FROM dwh_p1a_scd.scd_map WHERE supplier_id = 's1'"),
        "2"
    );
    assert_eq!(
        psql_query(
            &dsn,
            "SELECT count(*) FROM dwh_p1a_scd.scd_map WHERE supplier_id = 's2'"
        ),
        "1",
        "unrelated business key must survive"
    );
    assert_eq!(
        psql_query(
            &dsn,
            "SELECT count(*) FROM dwh_p1a_scd.scd_map \
             WHERE supplier_id = 's1' AND valid_from = '2021-01-01'"
        ),
        "0"
    );

    // Same valid_from: update output + valid_to (in-place replace identity).
    let update_delta = KeyMapDirtyDelta {
        upserts: vec![scd_entry("s1", "pA2", "2020-01-01", Some("2020-07-01"))],
        deleted: vec![],
        baselines: vec![KeyMapDirtyBaseline {
            from_parts: vec!["s1".into()],
            valid_from: Some("2020-01-01".into()),
            existed: true,
            outputs: BTreeMap::from([("product_id".into(), "pA".into())]),
            attrs: BTreeMap::from([
                ("valid_from".into(), Some("2020-01-01".into())),
                ("valid_to".into(), Some("2021-01-01".into())),
            ]),
        }],
    };
    write_key_map_with_delta(&db, &map, &dsn, Some(&update_delta), None)
        .expect("update output + valid_to");
    assert_eq!(
        psql_query(
            &dsn,
            "SELECT product_id || '|' || coalesce(valid_to::text,'') \
             FROM dwh_p1a_scd.scd_map \
             WHERE supplier_id = 's1' AND valid_from = '2020-01-01'"
        ),
        "pA2|2020-07-01"
    );

    // Change valid_from: delete old version identity + insert new (non-overlapping with 2022).
    let rename_delta = KeyMapDirtyDelta {
        upserts: vec![scd_entry("s1", "pA3", "2019-06-01", Some("2020-07-01"))],
        deleted: vec![KeyMapRowId::versioned(vec!["s1".into()], "2020-01-01")],
        baselines: vec![
            KeyMapDirtyBaseline {
                from_parts: vec!["s1".into()],
                valid_from: Some("2020-01-01".into()),
                existed: true,
                outputs: BTreeMap::from([("product_id".into(), "pA2".into())]),
                attrs: BTreeMap::from([
                    ("valid_from".into(), Some("2020-01-01".into())),
                    ("valid_to".into(), Some("2020-07-01".into())),
                ]),
            },
            KeyMapDirtyBaseline {
                from_parts: vec!["s1".into()],
                valid_from: Some("2019-06-01".into()),
                existed: false,
                outputs: BTreeMap::new(),
                attrs: BTreeMap::new(),
            },
        ],
    };
    write_key_map_with_delta(&db, &map, &dsn, Some(&rename_delta), None)
        .expect("rename valid_from");
    assert_eq!(
        psql_query(
            &dsn,
            "SELECT product_id FROM dwh_p1a_scd.scd_map \
             WHERE supplier_id = 's1' AND valid_from = '2019-06-01'"
        ),
        "pA3"
    );
    assert_eq!(
        psql_query(
            &dsn,
            "SELECT count(*) FROM dwh_p1a_scd.scd_map \
             WHERE supplier_id = 's1' AND valid_from = '2020-01-01'"
        ),
        "0"
    );
}

#[test]
fn live_scd_overlap_refuses_and_rolls_back_prior_deletes() {
    let Some(dsn) = dsn() else {
        eprintln!("SKIP live_scd_rollback: DWH_PG_DSN unset");
        return;
    };
    psql(
        &dsn,
        "DROP SCHEMA IF EXISTS dwh_p1a_rb CASCADE; \
         CREATE SCHEMA dwh_p1a_rb; \
         CREATE TABLE dwh_p1a_rb.scd_map ( \
           supplier_id text NOT NULL, \
           product_id text NOT NULL, \
           valid_from date NOT NULL, \
           valid_to date, \
           PRIMARY KEY (supplier_id, valid_from) \
         ); \
         INSERT INTO dwh_p1a_rb.scd_map VALUES \
           ('s1', 'pA', '2020-01-01', '2021-01-01'), \
           ('s1', 'pB', '2021-01-01', NULL);",
    );
    let db = DbSession::new().expect("duckdb");
    let map = scd_map("km_rb", "dwh_p1a_rb", "scd_map");
    // Delete the 2021 version then upsert an overlapping open-ended 2020-06 interval.
    // Deletes run first under the advisory lock; SCD gate must ROLLBACK the delete.
    let delta = KeyMapDirtyDelta {
        upserts: vec![scd_entry("s1", "pX", "2020-06-01", None)],
        deleted: vec![KeyMapRowId::versioned(vec!["s1".into()], "2021-01-01")],
        baselines: vec![
            KeyMapDirtyBaseline {
                from_parts: vec!["s1".into()],
                valid_from: Some("2021-01-01".into()),
                existed: true,
                outputs: BTreeMap::from([("product_id".into(), "pB".into())]),
                attrs: BTreeMap::from([
                    ("valid_from".into(), Some("2021-01-01".into())),
                    ("valid_to".into(), None),
                ]),
            },
            KeyMapDirtyBaseline {
                from_parts: vec!["s1".into()],
                valid_from: Some("2020-06-01".into()),
                existed: false,
                outputs: BTreeMap::new(),
                attrs: BTreeMap::new(),
            },
        ],
    };
    let err = write_key_map_with_delta(&db, &map, &dsn, Some(&delta), None).expect_err("overlap");
    assert!(err.to_string().contains("overlapping SCD") || err.to_string().contains("refused"), "{err}");
    assert_eq!(
        psql_query(&dsn, "SELECT count(*) FROM dwh_p1a_rb.scd_map"),
        "2",
        "TX rollback must restore deleted version"
    );
    assert_eq!(
        psql_query(
            &dsn,
            "SELECT product_id FROM dwh_p1a_rb.scd_map \
             WHERE supplier_id = 's1' AND valid_from = '2021-01-01'"
        ),
        "pB"
    );
}

#[test]
fn live_concurrent_independent_table_writers() {
    let Some(dsn) = dsn() else {
        eprintln!("SKIP live_concurrent_independent: DWH_PG_DSN unset");
        return;
    };
    psql(
        &dsn,
        "DROP SCHEMA IF EXISTS dwh_p1a_conc CASCADE; \
         CREATE SCHEMA dwh_p1a_conc; \
         CREATE TABLE dwh_p1a_conc.map_a ( \
           supplier_id text PRIMARY KEY, product_id text NOT NULL); \
         CREATE TABLE dwh_p1a_conc.map_b ( \
           supplier_id text PRIMARY KEY, product_id text NOT NULL);",
    );
    let barrier = Arc::new(Barrier::new(2));
    let dsn_a = dsn.clone();
    let dsn_b = dsn.clone();
    let b1 = barrier.clone();
    let b2 = barrier;
    let h1 = thread::spawn(move || {
        let db = DbSession::new().expect("duckdb a");
        let mut map = static_map("km_a", "dwh_p1a_conc", "map_a");
        map.entries = vec![KeyMapEntry::pair("a1", "pa")];
        b1.wait();
        write_key_map_with_expected(&db, &map, &dsn_a, None)
    });
    let h2 = thread::spawn(move || {
        let db = DbSession::new().expect("duckdb b");
        let mut map = static_map("km_b", "dwh_p1a_conc", "map_b");
        map.entries = vec![KeyMapEntry::pair("b1", "pb")];
        b2.wait();
        write_key_map_with_expected(&db, &map, &dsn_b, None)
    });
    let r1 = h1.join().expect("thread a");
    let r2 = h2.join().expect("thread b");
    r1.expect("writer a");
    r2.expect("writer b");
    assert_eq!(
        psql_query(&dsn, "SELECT product_id FROM dwh_p1a_conc.map_a WHERE supplier_id='a1'"),
        "pa"
    );
    assert_eq!(
        psql_query(&dsn, "SELECT product_id FROM dwh_p1a_conc.map_b WHERE supplier_id='b1'"),
        "pb"
    );
}

#[test]
fn live_same_table_concurrent_overlapping_scd_inserts() {
    let Some(dsn) = dsn() else {
        eprintln!("SKIP live_same_table_concurrent_scd: DWH_PG_DSN unset");
        return;
    };
    psql(
        &dsn,
        "DROP SCHEMA IF EXISTS dwh_p1a_scd_conc CASCADE; \
         CREATE SCHEMA dwh_p1a_scd_conc; \
         CREATE TABLE dwh_p1a_scd_conc.scd_map ( \
           supplier_id text NOT NULL, \
           product_id text NOT NULL, \
           valid_from date NOT NULL, \
           valid_to date, \
           PRIMARY KEY (supplier_id, valid_from) \
         );",
    );
    let barrier = Arc::new(Barrier::new(2));
    let dsn_a = dsn.clone();
    let dsn_b = dsn.clone();
    let b1 = barrier.clone();
    let b2 = barrier;
    let h1 = thread::spawn(move || {
        let db = DbSession::new().expect("duckdb a");
        let map = scd_map("km_scd_a", "dwh_p1a_scd_conc", "scd_map");
        let delta = KeyMapDirtyDelta {
            upserts: vec![scd_entry("s1", "pA", "2020-01-01", Some("2021-06-01"))],
            deleted: vec![],
            baselines: vec![KeyMapDirtyBaseline {
                from_parts: vec!["s1".into()],
                valid_from: Some("2020-01-01".into()),
                existed: false,
                outputs: BTreeMap::new(),
                attrs: BTreeMap::new(),
            }],
        };
        b1.wait();
        write_key_map_with_delta(&db, &map, &dsn_a, Some(&delta), None)
    });
    let h2 = thread::spawn(move || {
        let db = DbSession::new().expect("duckdb b");
        let map = scd_map("km_scd_b", "dwh_p1a_scd_conc", "scd_map");
        let delta = KeyMapDirtyDelta {
            upserts: vec![scd_entry("s1", "pB", "2021-01-01", None)],
            deleted: vec![],
            baselines: vec![KeyMapDirtyBaseline {
                from_parts: vec!["s1".into()],
                valid_from: Some("2021-01-01".into()),
                existed: false,
                outputs: BTreeMap::new(),
                attrs: BTreeMap::new(),
            }],
        };
        b2.wait();
        write_key_map_with_delta(&db, &map, &dsn_b, Some(&delta), None)
    });
    let r1 = h1.join().expect("thread a");
    let r2 = h2.join().expect("thread b");
    let ok_count = usize::from(r1.is_ok()) + usize::from(r2.is_ok());
    assert_eq!(
        ok_count, 1,
        "overlapping SCD inserts: exactly one success after lock serialize: a={r1:?} b={r2:?}"
    );
    let err = r1.err().or(r2.err()).expect("loser");
    assert!(err.to_string().contains("overlapping") || err.to_string().contains("refused") || err.to_string().contains("concurrent"),
        "loser must refuse overlap/concurrency: {err}"
    );
    let count: usize = psql_query(&dsn, "SELECT count(*) FROM dwh_p1a_scd_conc.scd_map")
        .parse()
        .expect("count");
    assert_eq!(count, 1, "exactly one version must remain");
    // Non-overlap invariant on remaining set (single row is trivially non-overlapping).
    let vf = psql_query(
        &dsn,
        "SELECT valid_from::text FROM dwh_p1a_scd_conc.scd_map WHERE supplier_id='s1'",
    );
    assert!(
        vf == "2020-01-01" || vf == "2021-01-01",
        "unexpected surviving version {vf}"
    );
}

#[test]
fn live_advisory_lock_blocks_then_full_set_replans_under_lock() {
    let Some(dsn) = dsn() else {
        eprintln!("SKIP live_full_set_replan: DWH_PG_DSN unset");
        return;
    };
    let schema = "dwh_p1a_fs_race";
    let table = "scd_map";
    psql(
        &dsn,
        &format!(
            "DROP SCHEMA IF EXISTS {schema} CASCADE; \
             CREATE SCHEMA {schema}; \
             CREATE TABLE {schema}.{table} ( \
               supplier_id text NOT NULL, \
               product_id text NOT NULL, \
               valid_from date NOT NULL, \
               valid_to date, \
               PRIMARY KEY (supplier_id, valid_from) \
             );"
        ),
    );
    let lock_key = advisory_lock_key(schema, table);
    let hold = Arc::new(Mutex::new(None::<std::process::Child>));
    // Hold the same advisory lock the writer will wait on; insert a row the
    // pre-TX plan would have missed, then release so the writer replans under lock.
    {
        let mut child = Command::new("psql")
            .arg(&dsn)
            .arg("-v")
            .arg("ON_ERROR_STOP=1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("psql hold lock");
        use std::io::Write;
        let stdin = child.stdin.as_mut().expect("stdin");
        write!(
            stdin,
            "BEGIN;\nSELECT pg_advisory_xact_lock({lock_key});\n"
        )
        .unwrap();
        stdin.flush().unwrap();
        // Wait until the lock is held (bigint advisory → classid/objid halves).
        let key_u = lock_key as u64;
        let classid = (key_u >> 32) as i64;
        let objid = (key_u & 0xffff_ffff) as i64;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let held = psql_query(
                &dsn,
                &format!(
                    "SELECT count(*) FROM pg_locks \
                     WHERE locktype = 'advisory' AND classid = {classid} \
                       AND objid = {objid} AND granted"
                ),
            );
            if held != "0" {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "advisory lock holder did not appear in pg_locks"
            );
            thread::sleep(Duration::from_millis(20));
        }
        *hold.lock().unwrap() = Some(child);
    }

    let dsn_w = dsn.clone();
    let (ready_tx, ready_rx) = mpsc::channel();
    let writer = thread::spawn(move || {
        let db = DbSession::new().expect("duckdb");
        let mut map = scd_map("km_fs_race", schema, table);
        // Full-set replace: table must become exactly this one version.
        map.entries = vec![scd_entry("s1", "pNew", "2022-01-01", None)];
        ready_tx.send(()).expect("ready");
        let started = Instant::now();
        let out = write_key_map_with_expected(&db, &map, &dsn_w, None);
        (started.elapsed(), out)
    });

    ready_rx
        .recv_timeout(Duration::from_secs(30))
        .expect("writer ready");
    // Wait until the writer appears as an *ungranted* advisory waiter before release.
    let key_u = lock_key as u64;
    let classid = key_u >> 32;
    let objid = key_u & 0xffff_ffff;
    let wait_deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let waiting = psql_query(
            &dsn,
            &format!(
                "SELECT count(*) FROM pg_locks \
                 WHERE locktype = 'advisory' \
                   AND classid = {classid}::oid AND objid = {objid}::oid \
                   AND NOT granted"
            ),
        );
        if waiting != "0" {
            break;
        }
        assert!(
            !writer.is_finished(),
            "writer finished before appearing as ungranted advisory waiter"
        );
        assert!(
            Instant::now() < wait_deadline,
            "writer never appeared as ungranted advisory lock in pg_locks"
        );
        thread::sleep(Duration::from_millis(20));
    }

    // Concurrent commit while writer waits: row a stale pre-TX plan would keep.
    {
        let mut guard = hold.lock().unwrap();
        let child = guard.as_mut().expect("holder");
        use std::io::Write;
        let stdin = child.stdin.as_mut().expect("stdin");
        write!(
            stdin,
            "INSERT INTO {schema}.{table} \
             (supplier_id, product_id, valid_from, valid_to) \
             VALUES ('s1', 'pOld', '2019-01-01', NULL);\nCOMMIT;\n"
        )
        .unwrap();
        stdin.flush().unwrap();
        drop(child.stdin.take());
        let status = child.wait().expect("holder exit");
        assert!(status.success(), "lock holder transaction failed");
        *guard = None;
    }

    let (_waited, result) = writer.join().expect("writer thread");
    result.expect("full-set after wait");
    assert_eq!(
        psql_query(&dsn, &format!("SELECT count(*) FROM {schema}.{table}")),
        "1",
        "in-TX replan must delete the concurrent insert, not leave a stale survivor"
    );
    assert_eq!(
        psql_query(
            &dsn,
            &format!(
                "SELECT product_id || '|' || valid_from::text FROM {schema}.{table} \
                 WHERE supplier_id = 's1'"
            )
        ),
        "pNew|2022-01-01"
    );
}

#[test]
fn live_two_writers_same_static_baseline_stale_refuses() {
    let Some(dsn) = dsn() else {
        eprintln!("SKIP live_static_baseline_race: DWH_PG_DSN unset");
        return;
    };
    psql(
        &dsn,
        "DROP SCHEMA IF EXISTS dwh_p1a_base_static CASCADE; \
         CREATE SCHEMA dwh_p1a_base_static; \
         CREATE TABLE dwh_p1a_base_static.m ( \
           supplier_id text PRIMARY KEY, product_id text NOT NULL); \
         INSERT INTO dwh_p1a_base_static.m VALUES ('s1', 'p0');",
    );
    let baseline = KeyMapDirtyBaseline {
        from_parts: vec!["s1".into()],
        valid_from: None,
        existed: true,
        outputs: BTreeMap::from([("product_id".into(), "p0".into())]),
        attrs: BTreeMap::new(),
    };
    let barrier = Arc::new(Barrier::new(2));
    let dsn_a = dsn.clone();
    let dsn_b = dsn.clone();
    let b1 = barrier.clone();
    let b2 = barrier;
    let base_a = baseline.clone();
    let base_b = baseline;
    let h1 = thread::spawn(move || {
        let db = DbSession::new().expect("duckdb a");
        let map = static_map("km_a", "dwh_p1a_base_static", "m");
        let delta = KeyMapDirtyDelta {
            upserts: vec![KeyMapEntry::pair("s1", "pA")],
            deleted: vec![],
            baselines: vec![base_a],
        };
        b1.wait();
        write_key_map_with_delta(&db, &map, &dsn_a, Some(&delta), None)
    });
    let h2 = thread::spawn(move || {
        let db = DbSession::new().expect("duckdb b");
        let map = static_map("km_b", "dwh_p1a_base_static", "m");
        let delta = KeyMapDirtyDelta {
            upserts: vec![KeyMapEntry::pair("s1", "pB")],
            deleted: vec![],
            baselines: vec![base_b],
        };
        b2.wait();
        write_key_map_with_delta(&db, &map, &dsn_b, Some(&delta), None)
    });
    let r1 = h1.join().expect("a");
    let r2 = h2.join().expect("b");
    let ok = usize::from(r1.is_ok()) + usize::from(r2.is_ok());
    assert_eq!(ok, 1, "exactly one baseline writer: a={r1:?} b={r2:?}");
    let err = r1.err().or(r2.err()).expect("stale");
    assert!(err.to_string().contains("concurrently") || err.to_string().contains("refused"),
        "{err}"
    );
    let product = psql_query(
        &dsn,
        "SELECT product_id FROM dwh_p1a_base_static.m WHERE supplier_id='s1'",
    );
    assert!(
        product == "pA" || product == "pB",
        "winner value retained, got {product}"
    );
}

#[test]
fn live_two_writers_same_scd_version_baseline_stale_refuses() {
    let Some(dsn) = dsn() else {
        eprintln!("SKIP live_scd_baseline_race: DWH_PG_DSN unset");
        return;
    };
    psql(
        &dsn,
        "DROP SCHEMA IF EXISTS dwh_p1a_base_scd CASCADE; \
         CREATE SCHEMA dwh_p1a_base_scd; \
         CREATE TABLE dwh_p1a_base_scd.m ( \
           supplier_id text NOT NULL, product_id text NOT NULL, \
           valid_from date NOT NULL, valid_to date, \
           PRIMARY KEY (supplier_id, valid_from)); \
         INSERT INTO dwh_p1a_base_scd.m VALUES ('s1', 'p0', '2020-01-01', NULL);",
    );
    let baseline = KeyMapDirtyBaseline {
        from_parts: vec!["s1".into()],
        valid_from: Some("2020-01-01".into()),
        existed: true,
        outputs: BTreeMap::from([("product_id".into(), "p0".into())]),
        attrs: BTreeMap::from([
            ("valid_from".into(), Some("2020-01-01".into())),
            ("valid_to".into(), None),
        ]),
    };
    let barrier = Arc::new(Barrier::new(2));
    let dsn_a = dsn.clone();
    let dsn_b = dsn.clone();
    let b1 = barrier.clone();
    let b2 = barrier;
    let base_a = baseline.clone();
    let base_b = baseline;
    let h1 = thread::spawn(move || {
        let db = DbSession::new().expect("duckdb a");
        let map = scd_map("km_a", "dwh_p1a_base_scd", "m");
        let delta = KeyMapDirtyDelta {
            upserts: vec![scd_entry("s1", "pA", "2020-01-01", None)],
            deleted: vec![],
            baselines: vec![base_a],
        };
        b1.wait();
        write_key_map_with_delta(&db, &map, &dsn_a, Some(&delta), None)
    });
    let h2 = thread::spawn(move || {
        let db = DbSession::new().expect("duckdb b");
        let map = scd_map("km_b", "dwh_p1a_base_scd", "m");
        let delta = KeyMapDirtyDelta {
            upserts: vec![scd_entry("s1", "pB", "2020-01-01", None)],
            deleted: vec![],
            baselines: vec![base_b],
        };
        b2.wait();
        write_key_map_with_delta(&db, &map, &dsn_b, Some(&delta), None)
    });
    let r1 = h1.join().expect("a");
    let r2 = h2.join().expect("b");
    assert_eq!(
        usize::from(r1.is_ok()) + usize::from(r2.is_ok()),
        1,
        "exactly one SCD version writer: a={r1:?} b={r2:?}"
    );
    let err = r1.err().or(r2.err()).expect("stale");
    assert!(err.to_string().contains("concurrently") || err.to_string().contains("refused"),
        "{err}"
    );
    assert_eq!(
        psql_query(&dsn, "SELECT count(*) FROM dwh_p1a_base_scd.m"),
        "1"
    );
}

#[test]
fn live_full_set_expected_hash_refuses_after_concurrent_change() {
    let Some(dsn) = dsn() else {
        eprintln!("SKIP live_full_set_hash_race: DWH_PG_DSN unset");
        return;
    };
    psql(
        &dsn,
        "DROP SCHEMA IF EXISTS dwh_p1a_hash_race CASCADE; \
         CREATE SCHEMA dwh_p1a_hash_race; \
         CREATE TABLE dwh_p1a_hash_race.m ( \
           supplier_id text PRIMARY KEY, product_id text NOT NULL);",
    );
    let db = DbSession::new().expect("duckdb");
    let mut map = static_map("km_hash", "dwh_p1a_hash_race", "m");
    map.entries = vec![KeyMapEntry::pair("s1", "p0")];
    let w = write_key_map_with_expected(&db, &map, &dsn, None).expect("seed");
    let lock_key = advisory_lock_key("dwh_p1a_hash_race", "m");
    let hold = Arc::new(Mutex::new(None::<std::process::Child>));
    {
        let mut child = Command::new("psql")
            .arg(&dsn)
            .arg("-v")
            .arg("ON_ERROR_STOP=1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("psql");
        use std::io::Write;
        let stdin = child.stdin.as_mut().expect("stdin");
        write!(
            stdin,
            "BEGIN;\nSELECT pg_advisory_xact_lock({lock_key});\n"
        )
        .unwrap();
        stdin.flush().unwrap();
        let key_u = lock_key as u64;
        let deadline = Instant::now() + Duration::from_secs(5);
        while psql_query(
            &dsn,
            &format!(
                "SELECT count(*) FROM pg_locks WHERE locktype='advisory' \
                 AND classid={}::oid AND objid={}::oid AND granted",
                key_u >> 32,
                key_u & 0xffff_ffff
            ),
        ) == "0"
        {
            assert!(Instant::now() < deadline, "holder missing");
            thread::sleep(Duration::from_millis(20));
        }
        *hold.lock().unwrap() = Some(child);
    }
    let dsn_w = dsn.clone();
    let hash = w.content_hash.clone();
    let (ready_tx, ready_rx) = mpsc::channel();
    let writer = thread::spawn(move || {
        let db = DbSession::new().expect("duckdb");
        let mut map = static_map("km_hash", "dwh_p1a_hash_race", "m");
        map.entries = vec![KeyMapEntry::pair("s1", "pNew")];
        ready_tx.send(()).unwrap();
        write_key_map_with_expected(&db, &map, &dsn_w, Some(&hash))
    });
    ready_rx.recv_timeout(Duration::from_secs(30)).unwrap();
    let key_u = lock_key as u64;
    let wait_deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let waiting = psql_query(
            &dsn,
            &format!(
                "SELECT count(*) FROM pg_locks WHERE locktype='advisory' \
                 AND classid={}::oid AND objid={}::oid AND NOT granted",
                key_u >> 32,
                key_u & 0xffff_ffff
            ),
        );
        if waiting != "0" {
            break;
        }
        assert!(!writer.is_finished(), "writer finished early");
        assert!(Instant::now() < wait_deadline, "no waiter");
        thread::sleep(Duration::from_millis(20));
    }
    {
        let mut guard = hold.lock().unwrap();
        let child = guard.as_mut().unwrap();
        use std::io::Write;
        let stdin = child.stdin.as_mut().unwrap();
        write!(
            stdin,
            "UPDATE dwh_p1a_hash_race.m SET product_id='pOther' WHERE supplier_id='s1';\nCOMMIT;\n"
        )
        .unwrap();
        stdin.flush().unwrap();
        drop(child.stdin.take());
        assert!(child.wait().unwrap().success());
        *guard = None;
    }
    let err = writer.join().unwrap().expect_err("stale hash");
    assert!(err.to_string().contains("content hash mismatch") || err.to_string().contains("concurrently"),
        "{err}"
    );
    assert_eq!(
        psql_query(
            &dsn,
            "SELECT product_id FROM dwh_p1a_hash_race.m WHERE supplier_id='s1'"
        ),
        "pOther",
        "stale full-set must not overwrite concurrent change"
    );
}

#[test]
fn live_full_set_scd_duplicate_business_keys_ok_self_overlap_refused() {
    let Some(dsn) = dsn() else {
        eprintln!("SKIP live_full_set_scd_dup: DWH_PG_DSN unset");
        return;
    };
    psql(
        &dsn,
        "DROP SCHEMA IF EXISTS dwh_p1a_fs CASCADE; \
         CREATE SCHEMA dwh_p1a_fs; \
         CREATE TABLE dwh_p1a_fs.scd_map ( \
           supplier_id text NOT NULL, \
           product_id text NOT NULL, \
           valid_from date NOT NULL, \
           valid_to date, \
           PRIMARY KEY (supplier_id, valid_from) \
         );",
    );
    let db = DbSession::new().expect("duckdb");
    let mut map = scd_map("km_fs", "dwh_p1a_fs", "scd_map");
    map.entries = vec![
        scd_entry("s1", "pA", "2020-01-01", Some("2021-01-01")),
        scd_entry("s1", "pB", "2021-01-01", None),
    ];
    write_key_map_with_expected(&db, &map, &dsn, None).expect("multi-version full-set");

    map.entries = vec![
        scd_entry("s1", "pA", "2020-01-01", Some("2021-06-01")),
        scd_entry("s1", "pB", "2021-01-01", None),
    ];
    let err = write_key_map_with_expected(&db, &map, &dsn, None).expect_err("self-overlap");
    assert!(err.to_string().contains("overlapping") || err.to_string().contains("refused"),
        "{err}"
    );
    // Prior good state retained.
    assert_eq!(
        psql_query(
            &dsn,
            "SELECT product_id FROM dwh_p1a_fs.scd_map \
             WHERE supplier_id='s1' AND valid_from='2020-01-01'"
        ),
        "pA"
    );
}

/// Representative native-writer latency for full-set replace at several delta sizes.
#[test]
fn live_native_writer_latency_by_delta_size() {
    let Some(dsn) = dsn() else {
        eprintln!("SKIP live_native_writer_latency: DWH_PG_DSN unset");
        return;
    };
    psql(
        &dsn,
        "DROP SCHEMA IF EXISTS dwh_p1a_lat CASCADE; \
         CREATE SCHEMA dwh_p1a_lat; \
         CREATE TABLE dwh_p1a_lat.m ( \
           supplier_id text PRIMARY KEY, \
           product_id text NOT NULL \
         );",
    );
    let db = DbSession::new().expect("duckdb");
    let mut map = static_map("km_lat", "dwh_p1a_lat", "m");
    for n in [10usize, 100, 1_000] {
        map.entries = (0..n)
            .map(|i| KeyMapEntry::pair(format!("s{i}"), format!("p{i}")))
            .collect();
        let t0 = Instant::now();
        let w = write_key_map_with_expected(&db, &map, &dsn, None).expect("write");
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(w.rows_written as usize, n);
        eprintln!(
            "native_writer_latency full_set n={n} rows_written={} wall_ms={ms:.1}",
            w.rows_written
        );
    }
}
