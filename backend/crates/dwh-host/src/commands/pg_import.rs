//! Postgres schema import commands (ADR-0040). Catalog reads stay separate from the project fold.
//! Host request/response DTOs are ts-rs exported (ADR-0056 Z2).

use crate::error::RpcError;
use dwh_engine::{diagnose_mapping_relation, scan_postgres_import, DbSession};
use dwh_pipeline::pg_import::{
    adopt_fresh_write_metadata, default_prefixes, metadata_matches, rule_matches,
    MappingKeyDiagnosis, PgImportOutcome, PgImportPlan, PgRelationSnapshot,
};
use dwh_pipeline::{commit_pg_import, import_fingerprint, Project};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use ts_rs::TS;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectArgs {
    project: Project,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
#[serde(rename_all = "camelCase")]
pub struct PgImportRelName {
    pub schema: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
#[serde(rename_all = "camelCase")]
pub struct PgImportScanArgs {
    pub connection_string: String,
    pub relations: Vec<PgImportRelName>,
    #[serde(default)]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub prefixes: Vec<String>,
    #[serde(default)]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub rule_schemas: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct PgImportCommitArgs {
    pub project: Project,
    pub plan: PgImportPlan,
    #[serde(default)]
    #[ts(optional)]
    pub connection_string: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
#[serde(rename_all = "camelCase")]
pub struct PgImportDiagnoseArgs {
    pub connection_string: String,
    pub schema: String,
    pub table: String,
    pub from_columns: Vec<String>,
    pub output_columns: Vec<String>,
    #[serde(default)]
    #[ts(optional)]
    pub valid_from: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub valid_to: Option<String>,
}

/// Scan hit wire shape (flattened snapshot + rule flags). Matches historical JSON.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "snake_case")]
pub struct PgImportScanHit {
    pub schema: String,
    pub name: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub catalog_oid: Option<String>,
    pub columns: Vec<dwh_pipeline::ImportColumn>,
    pub unique_sets: Vec<Vec<String>>,
    pub select_ok: bool,
    pub insert_ok: bool,
    pub update_ok: bool,
    pub delete_ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub view_definition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub view_definition_available: Option<bool>,
    #[serde(default)]
    pub foreign_keys: Vec<dwh_pipeline::FkSuggestion>,
    pub rule_match: bool,
    pub schema_fingerprint: String,
}

impl From<(PgRelationSnapshot, bool)> for PgImportScanHit {
    fn from((snapshot, rule_match): (PgRelationSnapshot, bool)) -> Self {
        let schema_fingerprint = snapshot.fingerprint();
        Self {
            schema: snapshot.schema,
            name: snapshot.name,
            kind: snapshot.kind,
            catalog_oid: snapshot.catalog_oid,
            columns: snapshot.columns,
            unique_sets: snapshot.unique_sets,
            select_ok: snapshot.select_ok,
            insert_ok: snapshot.insert_ok,
            update_ok: snapshot.update_ok,
            delete_ok: snapshot.delete_ok,
            view_definition: snapshot.view_definition,
            view_definition_available: snapshot.view_definition_available,
            foreign_keys: snapshot.foreign_keys,
            rule_match,
            schema_fingerprint,
        }
    }
}

pub fn pg_import_fingerprint(args: Value) -> Result<Value, RpcError> {
    let a: ProjectArgs = serde_json::from_value(args).map_err(|e| RpcError::from(e.to_string()))?;
    Ok(json!({ "fingerprint": import_fingerprint(&a.project) }))
}

pub fn scan_pg_import(db: &DbSession, args: Value) -> Result<Value, RpcError> {
    let a: PgImportScanArgs =
        serde_json::from_value(args).map_err(|e| RpcError::from(e.to_string()))?;
    let pairs: Vec<(String, String)> = a
        .relations
        .into_iter()
        .map(|r| (r.schema, r.name))
        .collect();
    let snaps = scan_postgres_import(db, &a.connection_string, &pairs)?;
    let prefixes = if a.prefixes.is_empty() {
        default_prefixes()
    } else {
        a.prefixes
    };
    let hits: Vec<PgImportScanHit> = snaps
        .into_iter()
        .map(|snapshot| {
            let rule_match = rule_matches(
                &snapshot.name,
                &snapshot.schema,
                &prefixes,
                &a.rule_schemas,
            );
            PgImportScanHit::from((snapshot, rule_match))
        })
        .collect();
    serde_json::to_value(hits).map_err(|e| RpcError::from(e.to_string()))
}

pub fn diagnose_pg_import(db: &DbSession, args: Value) -> Result<Value, RpcError> {
    let a: PgImportDiagnoseArgs =
        serde_json::from_value(args).map_err(|e| RpcError::from(e.to_string()))?;
    let out: MappingKeyDiagnosis = diagnose_mapping_relation(
        db,
        &a.connection_string,
        &a.schema,
        &a.table,
        &a.from_columns,
        &a.output_columns,
        a.valid_from.as_deref(),
        a.valid_to.as_deref(),
    )?;
    serde_json::to_value(out).map_err(|e| RpcError::from(e.to_string()))
}

pub fn commit_pg_import_cmd(db: &DbSession, args: Value) -> Result<Value, RpcError> {
    let a: PgImportCommitArgs =
        serde_json::from_value(args).map_err(|e| RpcError::from(e.to_string()))?;
    let present: Vec<(String, String)> = a
        .plan
        .relations
        .iter()
        .filter(|r| r.present)
        .map(|r| (r.schema.clone(), r.name.clone()))
        .collect();
    if !present.is_empty() {
        let dsn = a
            .connection_string
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                RpcError::from("connection string is required to recheck metadata".to_string())
            })?;
        let fresh = scan_postgres_import(db, dsn, &present)?;
        metadata_matches(&a.plan, &fresh)?;
        let mut plan = a.plan;
        adopt_fresh_write_metadata(&mut plan, &fresh);
        let out: PgImportOutcome = commit_pg_import(&a.project, &plan)?;
        return serde_json::to_value(out).map_err(|e| RpcError::from(e.to_string()));
    }
    let out: PgImportOutcome = commit_pg_import(&a.project, &a.plan)?;
    serde_json::to_value(out).map_err(|e| RpcError::from(e.to_string()))
}
