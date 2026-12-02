//! Durable Project document (`project.json`) — ADR-0009 / ADR-0012 / engine×destination.
//! Document versioning: [ADR-0030](../../../docs/adr/0030-project-format-version.md).

use crate::connection::ConnectionDef;
use crate::destination::{Destination, ExecutionEngine, Materialization};
use crate::dialect::WarehouseDialect;
use crate::mapping_check::{CheckRun, MappingCheck};
use crate::model::Workspace;
use crate::producers::DbtTarget;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use serde_json::Value;

/// On-disk project document version (ADR-0030). Independent of IPC protocol version.
///
/// **Only this version is supported at load** ([ADR-0057](../../../docs/adr/0057-canonical-domain-no-dual-representation.md)):
/// there is no automatic migration; missing, older, and newer `format_version` values are refused.
/// v6 = canonical KeyMap tuple fields (`from_columns`/`output_columns`, `from_parts`/`output_values`)
/// and explicit Load/Source `path_kind` ([ADR-0043](../../../docs/adr/0043-project-relative-load-paths.md)).
pub const PROJECT_FORMAT_VERSION: u32 = 6;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Csv,
    Parquet,
    Postgres,
    Duckdb,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
pub struct SourceDef {
    pub id: String,
    pub name: String,
    pub kind: SourceKind,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub path: Option<String>,
    /// Absolute vs project-relative when `path` is a file ([ADR-0043](../../../docs/adr/0043-project-relative-load-paths.md)).
    #[serde(default)]
    #[ts(as = "Option<crate::file_path::FilePathKind>", optional)]
    pub path_kind: crate::file_path::FilePathKind,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub connection_id: Option<String>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub connection_string: Option<String>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub schema: Option<String>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub table_name: Option<String>,
    /// Hive-style `key=value` partition folders → columns (Parquet sources only).
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub hive_partitioning: bool,
}

/// Look up source-specific Hive partitioning for a LoadParquet path.
pub fn parquet_hive_partitioning(
    sources: &[SourceDef],
    path: &str,
    connection_id: Option<&str>,
) -> bool {
    let path = path.trim();
    sources.iter().any(|s| {
        s.kind == SourceKind::Parquet
            && s.hive_partitioning
            && s.path.as_deref().map(str::trim) == Some(path)
            && s.connection_id.as_deref() == connection_id
    })
}

/// Saved React Flow node positions (query id → canvas coords).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, TS)]
pub struct CanvasLayout {
    #[serde(default)]
    pub positions: std::collections::BTreeMap<String, CanvasPosition>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
pub struct CanvasPosition {
    pub x: f64,
    pub y: f64,
}

/// A dependency on another saved DWHQuery project ([ADR-0025](../../../docs/adr/0025-project-references.md)).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
pub struct ProjectReference {
    /// Stable within the declaring project. Not derived from `alias`.
    pub id: String,
    /// Display and search label. Not object identity.
    pub alias: String,
    /// Project-file path, relative to the declaring project file.
    pub locator: String,
    pub expected_project_uid: String,
    /// Semantic definition fingerprint of the owner.
    pub locked_revision: String,
}

/// Remap of an owner connection requirement onto a global connection id.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
pub struct ConnectionBinding {
    pub owner_project_uid: String,
    pub owner_connection_id: String,
    pub local_connection_id: String,
}

/// A durable matching definition owned by the project; neither runs nor KeyMap rows live here.
/// The physical plan carries query identities and output bindings only. The semantic
/// plan is dwhforge-matching::CompiledPlan. Both are validated at the execution boundary;
/// this crate deliberately does not mirror either engine's domain vocabulary.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
pub struct ProjectMatchingPlan {
    pub id: String,
    pub name: String,
    #[ts(type = "unknown")]
    pub physical_plan: Value,
    #[ts(type = "unknown")]
    pub compiled_plan: Value,
}

impl ProjectMatchingPlan {
    fn validate(&self) -> Result<(), String> {
        if self.id.trim().is_empty() || self.name.trim().is_empty() {
            return Err("Matching Plan requires id and name".into());
        }
        if !self.physical_plan.is_object() || !self.compiled_plan.is_object() {
            return Err("Matching Plan requires physical_plan and compiled_plan objects".into());
        }
        let semantic: dwhforge_matching::CompiledPlan = serde_json::from_value(self.compiled_plan.clone())
            .map_err(|e| format!("invalid Matching Core CompiledPlan: {e}"))?;
        semantic.validate().map_err(|e| format!("invalid Matching Core plan: {e}"))?;
        let fields = |name: &str| -> Result<(), String> {
            let entries = self.physical_plan.get(name).and_then(Value::as_array)
                .ok_or_else(|| format!("Missing {name} in physical bindings"))?;
            if entries.is_empty() { return Err(format!("{name} must not be empty")); }
            let mut values = std::collections::HashSet::new();
            for entry in entries {
                let value = entry.as_str().filter(|x| !x.trim().is_empty())
                    .ok_or_else(|| format!("Invalid {name} field"))?;
                if !values.insert(value) { return Err(format!("Duplicate {name} field: {value}")); }
            }
            Ok(())
        };
        let left = self.physical_plan.get("sourceRef").and_then(Value::as_str)
            .filter(|x| !x.trim().is_empty()).ok_or("Missing LEFT query")?;
        let right = self.physical_plan.get("targetRef").and_then(Value::as_str)
            .filter(|x| !x.trim().is_empty()).ok_or("Missing RIGHT query")?;
        if left == right { return Err("LEFT and RIGHT queries must be distinct".into()); }
        fields("mapKeyFields")?;
        fields("targetIdentityFields")?;
        fields("outputs")?;
        // The physical document is a DWHQuery execution binding, NOT a second
        // comparison language. CompiledPlan.context alone owns semantic rules.
        if self.physical_plan.get("comparisons").and_then(Value::as_array)
            .is_none_or(|x| !x.is_empty()) {
            return Err("physical comparisons must be empty; author rules in CompiledPlan.context".into());
        }
        if self.physical_plan.get("normalization").and_then(Value::as_array)
            .is_some_and(|x| !x.is_empty()) {
            return Err("physical normalization is not a semantic matching rule".into());
        }
        if self.physical_plan.get("scope").and_then(Value::as_str) != Some("full") {
            return Err("semantic Matching requires full scope".into());
        }
        if self.physical_plan.get("ambiguity").and_then(Value::as_str) != Some("leave_for_manual") {
            return Err("semantic Matching decisions require explicit review".into());
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
pub struct Project {
    /// Document schema version ([ADR-0030](../../../docs/adr/0030-project-format-version.md)).
    /// Must equal [`PROJECT_FORMAT_VERSION`] on load (checked by [`prepare_project_document`]);
    /// missing, older, and newer documents are refused — no migration.
    #[serde(default)]
    pub format_version: u32,
    pub id: String,
    pub name: String,
    /// Immutable global identity ([ADR-0025](../../../docs/adr/0025-project-references.md)).
    /// Empty until the owner saves. Not a substitute for query/source/mapping ids.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[ts(as = "Option<String>", optional)]
    pub project_uid: String,
    /// Other saved projects this file uses. Empty for a local-only project.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<ProjectReference>>", optional)]
    pub references: Vec<ProjectReference>,
    /// Owner connection id → global connection id. No secrets.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<ConnectionBinding>>", optional)]
    pub connection_bindings: Vec<ConnectionBinding>,
    // Session open-file path is Host `ProjectContext.root_path` (ADR-0056 Phase 1a).
    // Legacy on-disk `root_path` keys are ignored (serde unknown-field default).
    #[serde(default)]
    pub connections: Vec<ConnectionDef>,
    #[serde(default)]
    pub sources: Vec<SourceDef>,
    pub workspace: Workspace,
    /// dbt Core major line (v1/v2). Wire name stays `dbt_target` (alias `dbt_runtime`).
    #[serde(default, alias = "dbt_runtime")]
    pub dbt_target: DbtTarget,
    /// SQL emit / free-SQL dialect owner.
    #[serde(default)]
    pub execution_engine: ExecutionEngine,
    /// Where published outputs materialize.
    #[serde(default)]
    pub destination: Destination,
    /// Query ids published as marts (empty → focus_query_id only, legacy behavior).
    #[serde(default)]
    pub outputs: Vec<String>,
    /// Default materialization for published outputs.
    #[serde(default)]
    pub materialization: Materialization,
    /// Legacy mirror of `execution_engine` — kept for older readers; prefer engine.
    #[serde(default)]
    pub target_dialect: WarehouseDialect,
    /// Legacy postgres connection field; no longer folded into `destination` on load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub target_connection_id: Option<String>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub last_dbt_export_path: Option<String>,
    /// Visual pipeline editor layout (ADR-0007).
    #[serde(default)]
    #[ts(optional = nullable)]
    pub canvas: Option<CanvasLayout>,
    /// Durable mapping quality checks ([ADR-0027](../../../docs/adr/0027-mapping-quality-checks.md);
    /// typed IR [ADR-0029](../../../docs/adr/0029-typed-wire-contract.md)).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<MappingCheck>>", optional)]
    pub mapping_checks: Vec<MappingCheck>,
    /// CheckRun results ([ADR-0027](../../../docs/adr/0027-mapping-quality-checks.md)).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<CheckRun>>", optional)]
    pub mapping_check_runs: Vec<CheckRun>,
    /// Authored Matching Plans. No row snapshots, RIGHT indexes, reviews or checkpoints.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<ProjectMatchingPlan>>", optional)]
    pub matching_plans: Vec<ProjectMatchingPlan>,
    /// Postgres relation import provenance ([ADR-0040](../../../docs/adr/0040-postgres-schema-import.md)).
    /// No row bodies and no credentials.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pg_import: Option<crate::pg_import::PgImportRegistry>,
}

impl Project {
    pub fn to_json_pretty(&self) -> Result<String, String> {
        self.validate_matching_plans()?;
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }

    fn validate_matching_plans(&self) -> Result<(), String> {
        let mut ids = std::collections::HashSet::new();
        for plan in &self.matching_plans {
            plan.validate()?;
            if !ids.insert(&plan.id) { return Err(format!("duplicate Matching Plan id: {}", plan.id)); }
            for side in ["sourceRef", "targetRef"] {
                let query = plan.physical_plan.get(side).and_then(Value::as_str).unwrap_or_default();
                if !self.workspace.queries.iter().any(|q| q.id == query) {
                    return Err(format!("Matching Plan {} refers to missing {side}: {query}", plan.id));
                }
            }
        }
        Ok(())
    }

    pub fn from_json(s: &str) -> Result<Self, crate::DomainError> {
        let mut v: Value =
            serde_json::from_str(s).map_err(|e| crate::DomainError::validation(e.to_string()))?;
        prepare_project_document(&mut v)?;
        let mut p: Self = serde_json::from_value(v)
            .map_err(|e| crate::DomainError::validation(e.to_string()))?;
        p.validate_matching_plans().map_err(crate::DomainError::validation)?;
        // ADR-0035: singular left_attr ↔ left_attrs[] soft-migrate.
        for check in &mut p.mapping_checks {
            check.projection = check.projection.clone().normalize_attrs();
        }
        Ok(p)
    }

    /// Dialect used for SQL emit (= execution engine).
    pub fn emit_dialect(&self) -> WarehouseDialect {
        self.execution_engine.dialect()
    }
}

/// Peek on-disk `format_version` without validating the rest of the document (missing → 0).
/// Used for `.bak` on save. Malformed values are treated as 0 so bak still runs;
/// the load path ([`prepare_project_document`]) validates strictly.
pub fn peek_format_version(raw: &str) -> u32 {
    serde_json::from_str::<Value>(raw)
        .ok()
        .and_then(|v| {
            v.as_object()
                .and_then(|o| read_format_version(o).ok().flatten())
        })
        .unwrap_or(0)
}

/// `Ok(None)` only when the key is absent. Wrong type / non-integer / out of u32 range → error (ADR-0030).
fn read_format_version(obj: &serde_json::Map<String, Value>) -> Result<Option<u32>, String> {
    match obj.get("format_version") {
        None => Ok(None),
        Some(Value::Number(n)) => {
            let Some(u) = n.as_u64() else {
                return Err(
                    "format_version must be a non-negative integer (not float/negative)".into(),
                );
            };
            if u > u32::MAX as u64 {
                return Err(format!("format_version {u} out of range for u32"));
            }
            Ok(Some(u as u32))
        }
        Some(_) => Err("format_version must be a JSON number".into()),
    }
}

/// Validate that the document is exactly [`PROJECT_FORMAT_VERSION`], then apply the
/// ADR-0033 source/query KeyMap row strip. No migration, no version stamping
/// ([ADR-0057](../../../docs/adr/0057-canonical-domain-no-dual-representation.md)).
pub fn prepare_project_document(v: &mut Value) -> Result<(), crate::DomainError> {
    let Some(obj) = v.as_object_mut() else {
        return Err(crate::DomainError::validation(
            "project root must be a JSON object",
        ));
    };
    match read_format_version(obj).map_err(crate::DomainError::validation)? {
        None => {
            return Err(crate::DomainError::unsupported(format!(
                "Unsupported project document: format_version is missing \
                 (this app only opens format_version {PROJECT_FORMAT_VERSION}; \
                 older documents are not migrated automatically)"
            )));
        }
        Some(ver) if ver < PROJECT_FORMAT_VERSION => {
            return Err(crate::DomainError::unsupported(format!(
                "Unsupported project format_version {ver}: this app only opens \
                 format_version {PROJECT_FORMAT_VERSION}; older documents are not migrated \
                 automatically"
            )));
        }
        Some(ver) if ver > PROJECT_FORMAT_VERSION => {
            return Err(crate::DomainError::unsupported(format!(
                "Unsupported project format_version {ver}: this app only opens \
                 format_version {PROJECT_FORMAT_VERSION}; the file was written by a newer app"
            )));
        }
        Some(_) => {}
    }
    // ADR-0033: always strip warehouse KeyMap row bodies from the document (idempotent).
    strip_source_keymap_entries(obj);
    Ok(())
}

/// ADR-0033 / ADR-0036 — source + query maps must not keep dictionary rows in project JSON.
fn strip_source_keymap_entries(obj: &mut serde_json::Map<String, Value>) {
    let Some(ws) = obj.get_mut("workspace").and_then(|w| w.as_object_mut()) else {
        return;
    };
    let mut strip_ids = std::collections::HashSet::new();
    if let Some(maps) = ws.get_mut("key_maps").and_then(|m| m.as_array_mut()) {
        for map in maps {
            let Some(m) = map.as_object_mut() else {
                continue;
            };
            let kind = m
                .get("storage")
                .and_then(|s| s.as_object())
                .and_then(|s| s.get("kind"))
                .and_then(|k| k.as_str());
            if matches!(kind, Some("source") | Some("query")) {
                if let Some(id) = m.get("id").and_then(|x| x.as_str()) {
                    strip_ids.insert(id.to_string());
                }
                m.insert("entries".into(), Value::Array(vec![]));
            }
        }
    }
    // Also clear embedded ApplyKeyMap snapshots for source/query maps.
    let Some(queries) = ws.get_mut("queries").and_then(|q| q.as_array_mut()) else {
        return;
    };
    for query in queries {
        let Some(steps) = query
            .as_object_mut()
            .and_then(|q| q.get_mut("steps"))
            .and_then(|s| s.as_array_mut())
        else {
            continue;
        };
        for step in steps {
            let Some(s) = step.as_object_mut() else {
                continue;
            };
            if s.get("type").and_then(|t| t.as_str()) != Some("ApplyKeyMap") {
                continue;
            }
            let map_id = s
                .get("map_id")
                .and_then(|m| m.as_str())
                .map(|s| s.to_string())
                .or_else(|| {
                    s.get("payload")
                        .and_then(|p| p.as_object())
                        .and_then(|p| p.get("map_id"))
                        .and_then(|m| m.as_str())
                        .map(|s| s.to_string())
                });
            let Some(mid) = map_id else { continue };
            if !strip_ids.contains(&mid) {
                continue;
            }
            if let Some(payload) = s.get_mut("payload").and_then(|p| p.as_object_mut()) {
                payload.insert("entries".into(), Value::Array(vec![]));
            } else {
                s.insert("entries".into(), Value::Array(vec![]));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::{ConnectionDef, ConnectionKind, PostgresParams};
    use crate::destination::DestinationKind;
    use crate::model::{KeyMapDef, KeyMapEntry, QueryDef, TransformationStep, Workspace};
    use serde_json::json;

    #[test]
    fn project_json_roundtrip() {
        let p = Project {
            format_version: PROJECT_FORMAT_VERSION,
            id: "proj_1".into(),
            name: "demo".into(),
            project_uid: String::new(),
            references: vec![],
            connection_bindings: vec![],
            connections: vec![ConnectionDef {
                id: "conn_pg".into(),
                name: "local".into(),
                kind: ConnectionKind::Postgres,
                postgres: Some(PostgresParams {
                    connection_string: "postgresql://u:p@localhost/db".into(),
                }),
                s3: None,
                duckdb: None,
            }],
            sources: vec![],
            workspace: Workspace {
                queries: vec![QueryDef {
                    id: "q1".into(),
                    name: "q1".into(),
                    steps: vec![TransformationStep::LoadCsv { path: "/tmp/a.csv".into(), path_kind: Default::default() }],
                    execution: Default::default(),
                }],
                focus_query_id: "q1".into(),
                key_maps: vec![],
            },
            dbt_target: DbtTarget::V1,
            execution_engine: ExecutionEngine::Duckdb,
            destination: Destination::duckdb("local.duckdb"),
            outputs: vec![],
            materialization: Materialization::Table,
            target_dialect: WarehouseDialect::Duckdb,
            target_connection_id: None,
            last_dbt_export_path: None,
            canvas: Some(CanvasLayout {
                positions: [("q1".into(), CanvasPosition { x: 12.0, y: 34.0 })]
                    .into_iter()
                    .collect(),
            }),
            mapping_checks: vec![],
            mapping_check_runs: vec![],
            matching_plans: vec![],
            pg_import: None,
        };
        let json = p.to_json_pretty().unwrap();
        let back = Project::from_json(&json).unwrap();
        assert_eq!(back.name, "demo");
        assert_eq!(back.execution_engine, ExecutionEngine::Duckdb);
        assert_eq!(back.destination.kind, DestinationKind::Duckdb);
    }

    #[test]
    fn mapping_check_ir_round_trips_on_project() {
        use crate::mapping_check::{
            CheckComparability, CheckRun, MappingCheck, MappingCheckProjection,
        };
        let mut p = Project {
            format_version: PROJECT_FORMAT_VERSION,
            id: "p".into(),
            name: "checks".into(),
            project_uid: String::new(),
            references: vec![],
            connection_bindings: vec![],
            connections: vec![],
            sources: vec![],
            workspace: Workspace {
                queries: vec![],
                focus_query_id: String::new(),
                key_maps: vec![],
            },
            dbt_target: DbtTarget::V1,
            execution_engine: ExecutionEngine::Duckdb,
            destination: Destination::duckdb("local.duckdb"),
            outputs: vec![],
            materialization: Materialization::Table,
            target_dialect: WarehouseDialect::Duckdb,
            target_connection_id: None,
            last_dbt_export_path: None,
            canvas: None,
            mapping_checks: vec![MappingCheck {
                id: "check_lab_quality".into(),
                name: "Lab".into(),
                map_id: "map_lab".into(),
                input_refs: vec!["q1".into()],
                group_attributes: vec![],
                cohort_predicate: String::new(),
                projection: MappingCheckProjection::LabV1,
                allow_decisions: vec![],
            }],
            mapping_check_runs: vec![CheckRun {
                id: "run_1".into(),
                check_id: "check_lab_quality".into(),
                ran_at: "2026-11-03T00:00:00Z".into(),
                map_revision: "abc".into(),
                input_revisions: vec![],
                check_definition_revision: "def".into(),
                total_positions: 1,
                cells: vec![],
                comparability: CheckComparability::Full,
                cells_incomplete: false,
                group_count: None,
                covered_positions: None,
                unmapped_positions: None,
            }],
            matching_plans: vec![],
            pg_import: None,
        };
        let json = p.to_json_pretty().unwrap();
        assert!(json.contains("\"kind\": \"lab_v1\""));
        let back = Project::from_json(&json).unwrap();
        assert_eq!(back.mapping_checks.len(), 1);
        assert_eq!(back.mapping_check_runs[0].comparability, CheckComparability::Full);
        p.mapping_checks[0].projection = MappingCheckProjection::Attrs {
            host_query_id: "q1".into(),
            left_attr: "a".into(),
            right_attr: "b".into(),
            sample_column: "id".into(),
            left_attrs: vec!["a".into()],
            right_attrs: vec!["b".into()],
            sample_columns: vec!["id".into()],
        };
        let back2 = Project::from_json(&p.to_json_pretty().unwrap()).unwrap();
        assert!(matches!(
            back2.mapping_checks[0].projection,
            MappingCheckProjection::Attrs { .. }
        ));
    }

    /// Minimal current-format document (`format_version` = [`PROJECT_FORMAT_VERSION`]).
    fn v6_doc(version: Option<Value>, key_maps: Value, queries: Value) -> Value {
        let mut v = json!({
            "id": "p",
            "name": "doc",
            "connections": [],
            "sources": [],
            "workspace": {
                "queries": queries,
                "focus_query_id": "",
                "key_maps": key_maps
            },
            "dbt_target": "v1"
        });
        if let Some(ver) = version {
            v["format_version"] = ver;
        }
        v
    }

    fn current(key_maps: Value, queries: Value) -> Value {
        v6_doc(Some(json!(PROJECT_FORMAT_VERSION)), key_maps, queries)
    }

    #[test]
    fn mapping_check_malformed_rejected() {
        let mut bad = current(json!([]), json!([]));
        bad["mapping_checks"] = json!([{ "id": "c1", "name": "x" }]);
        assert!(Project::from_json(&bad.to_string()).is_err());
    }

    #[test]
    fn format_version_is_6() {
        assert_eq!(PROJECT_FORMAT_VERSION, 6);
    }

    #[test]
    fn missing_format_version_refused() {
        let raw = v6_doc(None, json!([]), json!([])).to_string();
        let err = Project::from_json(&raw).unwrap_err();
        assert!(err.to_string().contains("format_version is missing"), "err={err}");
        assert!(err.to_string().contains("not migrated"), "err={err}");
    }

    #[test]
    fn older_format_versions_refused_without_migration() {
        for older in 0..PROJECT_FORMAT_VERSION {
            let raw = v6_doc(Some(json!(older)), json!([]), json!([])).to_string();
            let err = Project::from_json(&raw).unwrap_err();
            assert!(
                err.to_string().contains(&format!("Unsupported project format_version {older}"))
                    && err.to_string().contains("not migrated"),
                "v{older}: {err}"
            );
        }
    }

    #[test]
    fn older_document_is_not_mutated_on_refuse() {
        let mut v = v6_doc(Some(json!(5)), json!([]), json!([]));
        let before = v.clone();
        assert!(prepare_project_document(&mut v).is_err());
        assert_eq!(v, before, "refused document must not be stamped or rewritten");
    }

    #[test]
    fn newer_format_version_refused() {
        let raw = v6_doc(
            Some(json!(PROJECT_FORMAT_VERSION + 1)),
            json!([]),
            json!([]),
        )
        .to_string();
        let err = Project::from_json(&raw).unwrap_err();
        assert!(
            err.to_string().contains("Unsupported project format_version")
                && err.to_string().contains("newer app"),
            "err={err}"
        );
    }

    #[test]
    fn non_object_root_refused() {
        let err = Project::from_json("[]").unwrap_err();
        assert!(err.to_string().contains("JSON object"), "err={err}");
    }

    #[test]
    fn peek_format_version_defaults_to_zero() {
        assert_eq!(peek_format_version(r#"{"id":"p"}"#), 0);
        assert_eq!(peek_format_version(r#"{"format_version":1}"#), 1);
        assert_eq!(
            peek_format_version(&format!(r#"{{"format_version":{PROJECT_FORMAT_VERSION}}}"#)),
            PROJECT_FORMAT_VERSION
        );
    }

    #[test]
    fn format_version_string_refused() {
        let raw = v6_doc(Some(json!("6")), json!([]), json!([])).to_string();
        let err = Project::from_json(&raw).unwrap_err();
        assert!(
            err.to_string().contains("format_version must be a JSON number"),
            "err={err}"
        );
    }

    #[test]
    fn format_version_out_of_u32_refused() {
        let raw = v6_doc(Some(json!(4294967297u64)), json!([]), json!([])).to_string();
        let err = Project::from_json(&raw).unwrap_err();
        assert!(err.to_string().contains("out of range"), "err={err}");
    }

    #[test]
    fn format_version_float_refused() {
        let raw = v6_doc(Some(json!(6.5)), json!([]), json!([])).to_string();
        let err = Project::from_json(&raw).unwrap_err();
        assert!(err.to_string().contains("non-negative integer"), "err={err}");
    }

    #[test]
    fn source_keymap_entries_stripped_on_load() {
        let raw = current(
            json!([{
                "id": "map_wh",
                "name": "WH",
                "from_columns": ["from"],
                "output_columns": ["to"],
                "entries": [{"from_parts": ["a"], "output_values": ["1"]}],
                "storage": {
                    "kind": "source",
                    "connection_id": "c1",
                    "source": "public",
                    "table": "aliases"
                }
            }]),
            json!([]),
        )
        .to_string();
        let p = Project::from_json(&raw).unwrap();
        assert!(p.workspace.key_maps[0].entries.is_empty());
    }

    #[test]
    fn accepts_v6_canonical_keymap_and_apply_and_roundtrips() {
        let raw = current(
            json!([{
                "id": "map_sku", "name": "sku", "storage": {"kind": "seed"},
                "from_columns": ["a", "b"], "output_columns": ["p", "q"],
                "entries": [{"from_parts": ["x", "y"], "output_values": ["1", "2"]}]
            }]),
            json!([{
                "id": "q1", "name": "q1", "execution": "local",
                "steps": [{
                    "type": "ApplyKeyMap",
                    "payload": {
                        "columns": ["fa", "fb"],
                        "output_bindings": [{"map_column": "p", "destination_column": "d"}],
                        "map_id": "map_sku",
                        "entries": [{"from_parts": ["x", "y"], "output_values": ["1", "2"]}]
                    }
                }]
            }]),
        )
        .to_string();
        let p = Project::from_json(&raw).unwrap();
        assert_eq!(p.format_version, PROJECT_FORMAT_VERSION);
        let map = &p.workspace.key_maps[0];
        assert_eq!(map.from_columns, vec!["a".to_string(), "b".to_string()]);
        assert_eq!(map.output_columns, vec!["p".to_string(), "q".to_string()]);
        assert_eq!(map.entries[0].from_parts, vec!["x".to_string(), "y".to_string()]);
        match &p.workspace.queries[0].steps[0] {
            TransformationStep::ApplyKeyMap {
                columns,
                output_bindings,
                entries,
                ..
            } => {
                assert_eq!(columns, &vec!["fa".to_string(), "fb".to_string()]);
                assert_eq!(output_bindings.len(), 1);
                assert_eq!(output_bindings[0].map_column, "p");
                assert_eq!(output_bindings[0].destination_column, "d");
                assert_eq!(entries[0].output_values, vec!["1".to_string(), "2".to_string()]);
            }
            other => panic!("expected ApplyKeyMap, got {other:?}"),
        }

        let out: Value = serde_json::from_str(&p.to_json_pretty().unwrap()).unwrap();
        assert_eq!(out["format_version"], json!(PROJECT_FORMAT_VERSION));
        let m = out["workspace"]["key_maps"][0].as_object().unwrap();
        assert!(!m.contains_key("from_column") && !m.contains_key("to_column"));
        let back = Project::from_json(&out.to_string()).unwrap();
        assert_eq!(back.workspace, p.workspace);
    }

    #[test]
    fn to_json_pretty_writes_canonical_keymap_fields() {
        let mut p = Project::from_json(&current(json!([]), json!([])).to_string()).unwrap();
        let mut def = KeyMapDef::new("m", "m");
        def.from_columns = vec!["sku".into()];
        def.output_columns = vec!["pid".into()];
        def.entries = vec![KeyMapEntry::pair("A", "1")];
        p.workspace.key_maps = vec![def];
        let out: Value = serde_json::from_str(&p.to_json_pretty().unwrap()).unwrap();
        let m = &out["workspace"]["key_maps"][0];
        assert_eq!(m["from_columns"], json!(["sku"]));
        assert_eq!(m["output_columns"], json!(["pid"]));
        assert_eq!(m["entries"][0]["from_parts"], json!(["A"]));
        assert_eq!(m["entries"][0]["output_values"], json!(["1"]));
        assert!(m.get("from_column").is_none() && m.get("to_column").is_none());
        assert!(m["entries"][0].get("from").is_none() && m["entries"][0].get("to").is_none());
        assert_eq!(out["format_version"], json!(PROJECT_FORMAT_VERSION));
    }

    #[test]
    fn constructors_write_canonical_only() {
        let d = KeyMapDef::new("m", "m");
        assert_eq!(d.from_columns, vec!["from".to_string()]);
        assert_eq!(d.output_columns, vec!["to".to_string()]);
        for e in [
            KeyMapEntry::pair("a", "b"),
            KeyMapEntry::parts(vec!["a".into(), "b".into()], "c"),
            KeyMapEntry::parts_multi(vec!["a".into()], vec!["b".into(), "c".into()]),
        ] {
            assert!(!e.from_parts.is_empty() && !e.output_values.is_empty());
        }
    }

    #[test]
    fn explicit_path_kind_survives_load() {
        let raw = {
            let mut v = current(
                json!([]),
                json!([{
                    "id": "q1", "name": "q1", "execution": "local",
                    "steps": [{ "type": "LoadCsv", "payload": { "path": "rel/y.csv", "path_kind": "relative" } }]
                }]),
            );
            v["sources"] = json!([
                { "id": "s1", "name": "a.csv", "kind": "csv", "path": "C:\\data\\a.csv", "path_kind": "absolute" },
                { "id": "s2", "name": "b.csv", "kind": "csv", "path": "data/b.csv", "path_kind": "relative" }
            ]);
            v.to_string()
        };
        let p = Project::from_json(&raw).unwrap();
        assert_eq!(p.sources[0].path_kind, crate::file_path::FilePathKind::Absolute);
        assert_eq!(p.sources[1].path_kind, crate::file_path::FilePathKind::Relative);
        match &p.workspace.queries[0].steps[0] {
            TransformationStep::LoadCsv { path_kind, .. } => {
                assert_eq!(*path_kind, crate::file_path::FilePathKind::Relative);
            }
            other => panic!("expected LoadCsv, got {other:?}"),
        }
    }
}
