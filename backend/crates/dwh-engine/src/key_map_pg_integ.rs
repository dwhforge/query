//! Live PostgreSQL Host→warehouse KeyMap mutation tests (Phase 1a).
//!
//! Requires `DWH_PG_DSN` (e.g. `postgresql://dwh@127.0.0.1:55432/dwh_phase1a_test`).
//! Skips cleanly when unset.

use crate::{
    write_key_map_with_delta, write_key_map_with_expected, DbSession, KeyMapDirtyBaseline,
    KeyMapDirtyDelta,
};
use dwh_pipeline::{KeyMapDef, KeyMapEntry, KeyMapRowId, KeyMapStorage, KeyMapTimeMode};
use std::collections::BTreeMap;
use std::process::Command;
use std::sync::{Arc, Barrier};
use std::thread;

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
    assert!(
        err.contains("content hash mismatch") || err.contains("concurrently"),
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
    assert!(err.contains("overlapping SCD") || err.contains("refused"), "{err}");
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
    assert!(
        err.contains("overlapping") || err.contains("refused"),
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
