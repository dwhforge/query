//! Project Connections — credentials / endpoint params (ADR-0012).
//! Distinct from Sources (objects) and Queries (transforms).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

fn default_true() -> bool {
    true
}

fn default_s3_provider() -> String {
    "config".into()
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionKind {
    Postgres,
    S3,
    /// Path to an existing `.duckdb` file used as a read-only source.
    Duckdb,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
pub struct DuckdbParams {
    /// Absolute or project-relative path to the `.duckdb` database file.
    pub path: String,
    /// When true (default), source ATTACH is read-only so export cannot mutate it.
    #[serde(default = "default_true")]
    pub read_only: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
pub struct PostgresParams {
    pub connection_string: String,
}

/// Maps to DuckDB `CREATE SECRET (TYPE s3, …)`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
pub struct S3Params {
    /// `config` (explicit keys) or `credential_chain` (env / profile / IMDS).
    #[serde(default = "default_s3_provider")]
    pub provider: String,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub region: Option<String>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub endpoint: Option<String>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub access_key_id: Option<String>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub secret_access_key: Option<String>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub session_token: Option<String>,
    /// `path` or `vhost`
    #[serde(default)]
    #[ts(optional = nullable)]
    pub url_style: Option<String>,
    #[serde(default = "default_true")]
    pub use_ssl: bool,
    #[serde(default = "default_true")]
    pub verify_ssl: bool,
}

impl Default for S3Params {
    fn default() -> Self {
        Self {
            provider: default_s3_provider(),
            region: Some("us-east-1".into()),
            endpoint: None,
            access_key_id: None,
            secret_access_key: None,
            session_token: None,
            url_style: Some("path".into()),
            use_ssl: true,
            verify_ssl: true,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
pub struct ConnectionDef {
    pub id: String,
    pub name: String,
    pub kind: ConnectionKind,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub postgres: Option<PostgresParams>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub s3: Option<S3Params>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub duckdb: Option<DuckdbParams>,
}

impl ConnectionDef {
    pub fn postgres_dsn(&self) -> Option<&str> {
        self.postgres
            .as_ref()
            .map(|p| p.connection_string.as_str())
            .filter(|s| !s.is_empty())
    }

    pub fn duckdb_path(&self) -> Option<&str> {
        self.duckdb
            .as_ref()
            .map(|p| p.path.as_str())
            .filter(|s| !s.is_empty())
    }
}
