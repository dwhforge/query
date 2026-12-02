use crate::extensions::{
    extensions_dir_display, load_aws_extension, load_httpfs_extension, load_postgres_extension,
    path_needs_httpfs, try_load_spatial_extension,
};
use crate::join_prepare::JoinPrepareHandle;
use crate::postgres_catalog::ensure_pg_attached;
use crate::secrets::apply_s3_connections;
use crate::session_limits::{apply_resource_settings, map_engine_error};
use duckdb::{Config, Connection, InterruptHandle};
use dwh_pipeline::{ConnectionDef, ConnectionKind, TransformationStep, Workspace};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use crate::matching::processor::PreparedMatchingRun;
use crate::matching_semantic::SemanticPreparedRun;
use crate::MatchingPlan;

pub struct DbSession {
    conn: Mutex<Connection>,
    interrupt: Arc<InterruptHandle>,
    postgres_ready: Mutex<bool>,
    httpfs_ready: Mutex<bool>,
    postgres_error: Mutex<Option<String>>,
    httpfs_error: Mutex<Option<String>>,
    /// Materialized Join left/right inputs for Lens / diagnostics reuse.
    join_prep: Mutex<Option<JoinPrepareHandle>>,
    /// Prepared physical evidence is owned by this DuckDB session.
    pub(crate) prepared_matching: Mutex<HashMap<String,(MatchingPlan,Arc<dyn PreparedMatchingRun>)>>,
    /// Prepared semantic RIGHT indexes and immutable evidence, also session-scoped.
    pub(crate) semantic_runs: Mutex<HashMap<String,Arc<SemanticPreparedRun>>>,
}

impl DbSession {
    pub fn new() -> Result<Self, String> {
        // duckdb-rs 1.20000 bundles DuckDB v2.0.0 (source_id d54cbbe3df). Official CDN
        // extensions are tagged library_version `v2.0.0`; LOAD without this flag rejects
        // them as a source_id mismatch. Artifacts are still DuckDB-signed core extensions.
        let config = Config::default()
            .with("allow_extensions_metadata_mismatch", "true")
            .map_err(|e| e.to_string())?;
        let conn = Connection::open_in_memory_with_flags(config).map_err(|e| e.to_string())?;
        apply_resource_settings(&conn)?;
        let interrupt = conn.interrupt_handle();
        let session = Self {
            conn: Mutex::new(conn),
            interrupt,
            postgres_ready: Mutex::new(false),
            httpfs_ready: Mutex::new(false),
            postgres_error: Mutex::new(None),
            httpfs_error: Mutex::new(None),
            join_prep: Mutex::new(None),
            prepared_matching: Mutex::new(HashMap::new()),
            semantic_runs: Mutex::new(HashMap::new()),
        };
        session.load_extensions();
        Ok(session)
    }

    /// Cancel the query currently running on this session (safe from another thread).
    pub fn interrupt(&self) {
        self.interrupt.interrupt();
    }

    pub fn cancel_handle(&self) -> QueryCancelHandle {
        QueryCancelHandle {
            inner: Arc::clone(&self.interrupt),
        }
    }

    fn load_extensions(&self) {
        let conn = match self.conn.lock() {
            Ok(c) => c,
            Err(_) => return,
        };

        eprintln!(
            "[dwh-rs-query] DuckDB; extensions dir: {}",
            extensions_dir_display()
        );

        match load_postgres_extension(&conn) {
            Ok(()) => {
                *self.postgres_ready.lock().unwrap_or_else(|e| e.into_inner()) = true;
                *self.postgres_error.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
            Err(e) => {
                eprintln!("[dwh-rs-query] postgres extension (offline-first): {e}");
                *self.postgres_ready.lock().unwrap_or_else(|e| e.into_inner()) = false;
                *self.postgres_error.lock().unwrap_or_else(|e| e.into_inner()) = Some(e);
            }
        }

        match load_httpfs_extension(&conn) {
            Ok(()) => {
                *self.httpfs_ready.lock().unwrap_or_else(|e| e.into_inner()) = true;
                *self.httpfs_error.lock().unwrap_or_else(|e| e.into_inner()) = None;
                if let Err(e) = load_aws_extension(&conn) {
                    eprintln!("[dwh-rs-query] aws extension (optional, offline): {e}");
                }
            }
            Err(e) => {
                eprintln!("[dwh-rs-query] httpfs extension (offline-first): {e}");
                *self.httpfs_ready.lock().unwrap_or_else(|e| e.into_inner()) = false;
                *self.httpfs_error.lock().unwrap_or_else(|e| e.into_inner()) = Some(e);
            }
        }

        // spatial: optional sidecar only — never bare LOAD (that hits ~/.duckdb / CDN).
        match try_load_spatial_extension(&conn) {
            Ok(true) => {}
            Ok(false) => {} // not shipped in extensions/ — expected
            Err(e) => eprintln!("[dwh-rs-query] spatial extension (optional): {e}"),
        }
    }

    pub fn postgres_ready(&self) -> bool {
        self.postgres_ready
            .lock()
            .map(|g| *g)
            .unwrap_or(false)
    }

    pub fn httpfs_ready(&self) -> bool {
        self.httpfs_ready.lock().map(|g| *g).unwrap_or(false)
    }

    pub fn ensure_postgres(&self) -> Result<(), String> {
        if self.postgres_ready() {
            return Ok(());
        }
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        match load_postgres_extension(&conn) {
            Ok(()) => {
                drop(conn);
                *self.postgres_ready.lock().unwrap_or_else(|e| e.into_inner()) = true;
                *self.postgres_error.lock().unwrap_or_else(|e| e.into_inner()) = None;
                Ok(())
            }
            Err(e) => {
                *self.postgres_error.lock().unwrap_or_else(|e| e.into_inner()) = Some(e.clone());
                Err(e)
            }
        }
    }

    pub fn ensure_httpfs(&self) -> Result<(), String> {
        if self.httpfs_ready() {
            return Ok(());
        }
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        match load_httpfs_extension(&conn) {
            Ok(()) => {
                let _ = load_aws_extension(&conn);
                drop(conn);
                *self.httpfs_ready.lock().unwrap_or_else(|e| e.into_inner()) = true;
                *self.httpfs_error.lock().unwrap_or_else(|e| e.into_inner()) = None;
                Ok(())
            }
            Err(e) => {
                *self.httpfs_error.lock().unwrap_or_else(|e| e.into_inner()) = Some(e.clone());
                Err(e)
            }
        }
    }

    /// Extensions + secrets + Postgres ATTACH for a workspace run (ADR-0012).
    pub fn prepare_workspace(
        &self,
        workspace: &Workspace,
        connections: &[ConnectionDef],
    ) -> Result<Workspace, String> {
        let resolved = workspace.resolve_postgres_dsns(connections)?;
        if resolved.uses_postgres() {
            self.ensure_postgres()?;
            // DuckDB 2.0: LoadPostgres SQL uses alias.schema.table after ATTACH (not postgres_scan).
            let mut dsns = HashSet::new();
            for q in &resolved.queries {
                for s in &q.steps {
                    if let TransformationStep::LoadPostgres {
                        connection_string, .. } = s
                    {
                        let dsn = connection_string.trim();
                        if !dsn.is_empty() {
                            dsns.insert(dsn.to_string());
                        }
                    }
                }
            }
            // ADR-0022: ATTACH DSNs used by source KeyMaps for ApplyKeyMap preview join.
            for dsn in resolved.source_key_map_dsns(connections)?.values() {
                let d = dsn.trim();
                if !d.is_empty() {
                    dsns.insert(d.to_string());
                }
            }
            self.with_conn(|conn| {
                for dsn in &dsns {
                    ensure_pg_attached(conn, dsn)?;
                }
                Ok(())
            })?;
        }
        // External DuckDB sources: ATTACH read-only (working DB stays in-memory / separate).
        {
            use dwh_pipeline::{duckdb_file_attach_alias, escape_sql_string};
            let mut paths = HashSet::new();
            for q in &resolved.queries {
                for s in &q.steps {
                    if let TransformationStep::LoadDuckdb { path, connection_id, .. } = s {
                        let p = if !path.trim().is_empty() {
                            path.trim().to_string()
                        } else if let Some(cid) = connection_id {
                            connections
                                .iter()
                                .find(|c| c.id == *cid)
                                .and_then(|c| c.duckdb_path())
                                .unwrap_or("")
                                .to_string()
                        } else {
                            String::new()
                        };
                        if !p.is_empty() {
                            paths.insert(p);
                        }
                    }
                }
            }
            if !paths.is_empty() {
                self.with_conn(|conn| {
                    for p in &paths {
                        let alias = duckdb_file_attach_alias(p);
                        let sql = format!(
                            "ATTACH IF NOT EXISTS '{}' AS {alias} (READ_ONLY);",
                            escape_sql_string(p)
                        );
                        conn.execute_batch(&sql).map_err(|e| {
                            format!("ATTACH duckdb source {p}: {e}")
                        })?;
                    }
                    Ok(())
                })?;
            }
        }
        if workspace_needs_httpfs(&resolved, connections) {
            self.ensure_httpfs()?;
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            apply_s3_connections(&conn, connections, Some(&resolved))?;
        }
        Ok(resolved)
    }

    pub fn with_conn<F, T>(&self, f: F) -> Result<T, String>
    where
        F: FnOnce(&Connection) -> Result<T, String>,
    {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        f(&conn).map_err(|e| map_engine_error(&e))
    }

    /// Like [`Self::with_conn`] but preserves a typed [`dwh_pipeline::DomainError`]
    /// (no string remapping of kind).
    pub fn with_conn_domain<F, T>(&self, f: F) -> Result<T, dwh_pipeline::DomainError>
    where
        F: FnOnce(&Connection) -> Result<T, dwh_pipeline::DomainError>,
    {
        let conn = self
            .conn
            .lock()
            .map_err(|e| dwh_pipeline::DomainError::internal(e.to_string()))?;
        f(&conn)
    }

    pub fn join_prep_get(&self) -> Option<JoinPrepareHandle> {
        self.join_prep
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn join_prep_set(&self, v: Option<JoinPrepareHandle>) {
        *self.join_prep.lock().unwrap_or_else(|e| e.into_inner()) = v;
    }
}

/// Thread-safe handle to interrupt a running DuckDB query (no connection lock).
#[derive(Clone)]
pub struct QueryCancelHandle {
    inner: Arc<InterruptHandle>,
}

impl QueryCancelHandle {
    pub fn interrupt(&self) {
        self.inner.interrupt();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    #[test]
    fn interrupt_aborts_long_query_without_holding_host_lock() {
        std::env::set_var("DWH_DUCKDB_MEMORY", "2GB");
        let db = Arc::new(DbSession::new().expect("session"));
        let cancel = db.cancel_handle();
        let worker = Arc::clone(&db);
        let join = std::thread::spawn(move || {
            worker.with_conn(|conn| {
                // Large enough that interrupt can land before finish.
                conn.execute_batch(
                    "SELECT sum(i)::BIGINT FROM range(0, 2000000000) t(i);",
                )
                .map_err(|e| e.to_string())?;
                Ok(())
            })
        });
        std::thread::sleep(Duration::from_millis(150));
        cancel.interrupt();
        let err = join
            .join()
            .expect("worker")
            .expect_err("query should fail after interrupt");
        let lower = err.to_ascii_lowercase();
        assert!(
            lower.contains("cancel")
                || lower.contains("interrupt")
                || lower.contains("preview cancelled"),
            "unexpected error after interrupt: {err}"
        );
    }
}

fn workspace_needs_httpfs(workspace: &Workspace, connections: &[ConnectionDef]) -> bool {
    let refs_s3 = workspace.referenced_connection_ids().iter().any(|id| {
        connections
            .iter()
            .any(|c| &c.id == id && matches!(c.kind, ConnectionKind::S3))
    });
    if refs_s3 {
        return true;
    }
    workspace.queries.iter().any(|q| {
        q.steps.iter().any(|s| match s {
            TransformationStep::LoadParquet { path, path_kind: _, .. }
            | TransformationStep::LoadCsv { path, path_kind: _ } => path_needs_httpfs(path),
            TransformationStep::SqlModel { raw_sql }
            | TransformationStep::CustomSql { raw_sql } => {
                let lower = raw_sql.to_ascii_lowercase();
                lower.contains("s3://")
                    || lower.contains("s3a://")
                    || lower.contains("http://")
                    || lower.contains("https://")
            }
            _ => false,
        })
    })
}
