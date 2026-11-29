//! KeyMap warehouse read/write commands (ADR-0022 / ADR-0032 / ADR-0029).

use crate::error::{HostError, RpcError};
use dwh_engine::{
    read_key_map_paged as run_read_key_map_paged,
    write_key_map_with_delta as run_write_key_map_with_delta, DbSession, KeyMapDirtyDelta,
    KeyMapReadQuery, KeyMapReadResult, KeyMapWriteResult,
};
use dwh_pipeline::pg_import::source_write_refusal;
use dwh_pipeline::{KeyMapDef, KeyMapStorage};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

/// IPC args for `read_key_map` / `write_key_map` (ADR-0029 wire DTO).
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct KeyMapWhArgs {
    pub key_map: KeyMapDef,
    pub connection_string: String,
    /// Optimistic concurrency token from the prior read (checked under lock in TX).
    #[serde(default)]
    #[ts(optional)]
    pub expected_content_hash: Option<String>,
    /// ADR-0022 dirty delta; when set, only these upserts/deletes are applied.
    #[serde(default)]
    #[ts(optional)]
    pub delta: Option<KeyMapDirtyDelta>,
    #[serde(default)]
    #[ts(optional, type = "number")]
    pub limit: Option<u64>,
    #[serde(default)]
    #[ts(optional, type = "number")]
    pub offset: Option<u64>,
    #[serde(default)]
    #[ts(optional)]
    pub from_prefix: Option<String>,
    /// Exact From-tuple equality lookup (Confirm baselines). Not a prefix page.
    #[serde(default)]
    #[ts(optional)]
    pub from_exact: Option<Vec<Vec<String>>>,
    /// Import registry from the current project. Write refuses when this map is read-only or broken.
    #[serde(default)]
    #[ts(optional)]
    pub import_registry: Option<dwh_pipeline::PgImportRegistry>,
}

fn map_keymap_engine_err(e: String) -> RpcError {
    if e.contains("refused:") || e.contains("concurrently") || e.contains("hash mismatch") {
        HostError::conflict(e).into()
    } else if e.contains("invalid") || e.contains("missing") {
        HostError::validation(e).into()
    } else {
        RpcError::from(e)
    }
}

pub fn write_key_map(db: &DbSession, args: KeyMapWhArgs) -> Result<Value, RpcError> {
    if matches!(args.key_map.storage, KeyMapStorage::Source { .. }) {
        if let Some(reason) = source_write_refusal(args.import_registry.as_ref(), &args.key_map) {
            return Err(HostError::validation(reason).into());
        }
    }
    let out: KeyMapWriteResult = run_write_key_map_with_delta(
        db,
        &args.key_map,
        &args.connection_string,
        args.delta.as_ref(),
        args.expected_content_hash.as_deref(),
    )
    .map_err(map_keymap_engine_err)?;
    serde_json::to_value(out).map_err(|e| RpcError::from(e.to_string()))
}

pub fn read_key_map(db: &DbSession, args: KeyMapWhArgs) -> Result<Value, RpcError> {
    let q = KeyMapReadQuery {
        limit: args.limit,
        offset: args.offset,
        from_prefix: args.from_prefix,
        from_exact: args.from_exact,
    };
    let out: KeyMapReadResult =
        run_read_key_map_paged(db, &args.key_map, &args.connection_string, &q)
            .map_err(map_keymap_engine_err)?;
    serde_json::to_value(out).map_err(|e| RpcError::from(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dwh_engine::DbSession;
    use dwh_pipeline::{KeyMapEntry, KeyMapStorage, PgImportRegistry};
    use serde_json::json;
    use std::process::Command;

    fn registry(write_back: bool, status: &str) -> PgImportRegistry {
        serde_json::from_value(json!({
            "prefixes": [],
            "relations": [{
                "id": "imp1",
                "connection_id": "conn",
                "schema": "dwh_import_gate",
                "name": "ro_map",
                "kind": "table",
                "schema_fingerprint": "fp",
                "source_id": "src",
                "query_id": "q",
                "keymap_id": "km_ro",
                "mapping_decision": "force",
                "binding_status": status,
                "write_back": write_back
            }]
        }))
        .unwrap()
    }

    fn map() -> dwh_pipeline::KeyMapDef {
        let mut map = dwh_pipeline::KeyMapDef::new("km_ro", "ro_map");
        map.storage = KeyMapStorage::Source {
            source: "dwh_import_gate".into(),
            table: "ro_map".into(),
            connection_id: Some("conn".into()),
            db_schema: Some("dwh_import_gate".into()),
        };
        map.from_columns = vec!["supplier_id".into()];
        map.output_columns = vec!["product_id".into()];
        map
    }

    fn args(dsn: &str, reg: PgImportRegistry) -> KeyMapWhArgs {
        KeyMapWhArgs {
            key_map: map(),
            connection_string: dsn.into(),
            expected_content_hash: None,
            delta: Some(dwh_engine::KeyMapDirtyDelta {
                upserts: vec![KeyMapEntry::pair("s1", "p9")],
                ..Default::default()
            }),
            limit: None,
            offset: None,
            from_prefix: None,
            from_exact: None,
            import_registry: Some(reg),
        }
    }

    #[test]
    fn readonly_and_broken_imports_refuse_before_the_warehouse() {
        let db = DbSession::new().expect("duckdb");
        let ro = write_key_map(
            &db,
            args("postgresql://refused.invalid/db", registry(false, "confirmed")),
        )
        .expect_err("read-only");
        assert!(
            ro.message().contains("write-back is not allowed"),
            "{}",
            ro.message()
        );
        let broken = write_key_map(
            &db,
            args("postgresql://refused.invalid/db", registry(true, "broken")),
        )
        .expect_err("broken");
        assert!(broken.message().contains("broken import binding"), "{}", broken.message());
    }

    #[test]
    fn omitted_import_registry_allows_manual_source_bind() {
        // KeyMapBindWizard / non-import Source maps are not import-governed.
        let db = DbSession::new().expect("duckdb");
        let mut a = args(
            "postgresql://refused.invalid/db",
            registry(true, "confirmed"),
        );
        a.key_map.id = "km_manual".into();
        a.import_registry = None;
        // Gate passes; warehouse connect fails on invalid DSN (policy is not the refusal).
        let err = write_key_map(&db, a).expect_err("dsn");
        assert!(
            !err.message().contains("import_registry is required"),
            "manual bind must not require import registry: {}",
            err.message()
        );
    }

    #[test]
    fn import_governed_identity_mismatch_refuses() {
        let db = DbSession::new().expect("duckdb");
        let mut a = args(
            "postgresql://refused.invalid/db",
            registry(true, "confirmed"),
        );
        if let KeyMapStorage::Source { table, .. } = &mut a.key_map.storage {
            *table = "wrong_table".into();
        }
        let err = write_key_map(&db, a).expect_err("identity");
        assert!(
            err.message().contains("table mismatch"),
            "{}",
            err.message()
        );
    }

    #[test]
    fn readonly_import_does_not_change_a_writable_table() {
        let Some(dsn) = std::env::var("DWH_PG_DSN")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        else {
            eprintln!("SKIP readonly import write: DWH_PG_DSN unset");
            return;
        };
        let sql = "\
DROP SCHEMA IF EXISTS dwh_import_gate_ro CASCADE; \
CREATE SCHEMA dwh_import_gate_ro; \
CREATE TABLE dwh_import_gate_ro.ro_map ( \
  supplier_id text PRIMARY KEY, product_id text \
); \
INSERT INTO dwh_import_gate_ro.ro_map (supplier_id, product_id) VALUES ('s1', 'p1');";
        let run = Command::new("psql")
            .arg(&dsn)
            .arg("-v")
            .arg("ON_ERROR_STOP=1")
            .arg("-c")
            .arg(sql)
            .output()
            .expect("psql");
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let db = DbSession::new().expect("duckdb");
        let mut a = args(&dsn, registry(false, "confirmed"));
        if let KeyMapStorage::Source {
            source, db_schema, ..
        } = &mut a.key_map.storage
        {
            *source = "dwh_import_gate_ro".into();
            *db_schema = Some("dwh_import_gate_ro".into());
        }
        // Registry schema must match storage for the identity check path; write_back=false
        // refuses before identity — keep registry schema as default and only assert gate.
        let mut reg = registry(false, "confirmed");
        reg.relations[0].schema = "dwh_import_gate_ro".into();
        a.import_registry = Some(reg);
        let err = write_key_map(&db, a).expect_err("gate");
        assert!(err.message().contains("write-back is not allowed"), "{}", err.message());
        let check = Command::new("psql")
            .arg(&dsn)
            .arg("-tA")
            .arg("-c")
            .arg("SELECT product_id FROM dwh_import_gate_ro.ro_map WHERE supplier_id = 's1'")
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&check.stdout).trim(), "p1");
    }

    #[test]
    fn live_host_manual_bind_writes_and_import_write_back_succeeds() {
        let Some(dsn) = std::env::var("DWH_PG_DSN")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        else {
            eprintln!("SKIP live host write-back: DWH_PG_DSN unset");
            return;
        };
        let sql = "\
DROP SCHEMA IF EXISTS dwh_import_gate_wb CASCADE; \
CREATE SCHEMA dwh_import_gate_wb; \
CREATE TABLE dwh_import_gate_wb.ro_map ( \
  supplier_id text PRIMARY KEY, product_id text \
); \
CREATE TABLE dwh_import_gate_wb.manual_map ( \
  supplier_id text PRIMARY KEY, product_id text \
); \
INSERT INTO dwh_import_gate_wb.ro_map VALUES ('s1', 'p1');";
        let run = Command::new("psql")
            .arg(&dsn)
            .arg("-v")
            .arg("ON_ERROR_STOP=1")
            .arg("-c")
            .arg(sql)
            .output()
            .expect("psql");
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));

        let db = DbSession::new().expect("duckdb");

        // Manual Source bind (no registry row for this map id) must mutate.
        let mut manual = args(&dsn, registry(true, "confirmed"));
        manual.key_map.id = "km_manual_live".into();
        if let KeyMapStorage::Source {
            source,
            table,
            db_schema,
            ..
        } = &mut manual.key_map.storage
        {
            *source = "dwh_import_gate_wb".into();
            *table = "manual_map".into();
            *db_schema = Some("dwh_import_gate_wb".into());
        }
        manual.import_registry = None;
        write_key_map(&db, manual).expect("manual Host write");
        let check = Command::new("psql")
            .arg(&dsn)
            .arg("-tA")
            .arg("-c")
            .arg("SELECT product_id FROM dwh_import_gate_wb.manual_map WHERE supplier_id = 's1'")
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&check.stdout).trim(), "p9");

        // Import-governed with write_back + identity match must mutate.
        let mut a = args(&dsn, registry(true, "confirmed"));
        if let KeyMapStorage::Source {
            source, db_schema, ..
        } = &mut a.key_map.storage
        {
            *source = "dwh_import_gate_wb".into();
            *db_schema = Some("dwh_import_gate_wb".into());
        }
        let mut reg = registry(true, "confirmed");
        reg.relations[0].schema = "dwh_import_gate_wb".into();
        a.import_registry = Some(reg);
        a.delta = Some(dwh_engine::KeyMapDirtyDelta {
            upserts: vec![KeyMapEntry::pair("s1", "p2")],
            ..Default::default()
        });
        write_key_map(&db, a).expect("import write-back");
        let check = Command::new("psql")
            .arg(&dsn)
            .arg("-tA")
            .arg("-c")
            .arg("SELECT product_id FROM dwh_import_gate_wb.ro_map WHERE supplier_id = 's1'")
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&check.stdout).trim(), "p2");
    }
}
