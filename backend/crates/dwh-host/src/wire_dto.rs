//! Host command request/response DTOs that are not owned by a `commands::*` module
//! (ADR-0029 / ADR-0056). Every type here is part of the public wire contract: it is
//! bound to a command in [`crate::command_registry`] and exported by `export-ts-host`.
//!
//! Serde attributes (`rename_all`, `deny_unknown_fields`, defaults) are wire-compatibility
//! constraints — do not change them without regenerating contracts.

use crate::settings_io::AppSettings;
use dwh_engine::{DatasetMatchingRequest, JoinKeyFuzzySuggest, JoinKeyTuple, KeyMapMatchSource, KeyMatchOptions};
use dwh_pipeline::{
    ConnectionBinding, ConnectionDef, DbtTarget, KeyMapDef, KeyMapSyncResult, ObjectKind,
    ProjectReference, SourceDef, TransformationStep, WarehouseDialect, Workspace,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use ts_rs::TS;

// ---------------------------------------------------------------------------
// Preview / Join Lens (heavy)
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct PreviewArgs {
    #[ts(optional)]
    pub workspace: Option<Workspace>,
    #[ts(optional)]
    pub steps: Option<Vec<TransformationStep>>,
    #[ts(optional)]
    pub connections: Option<Vec<ConnectionDef>>,
    /// Project sources — Hive partitioning and other source-specific scan opts.
    #[serde(default)]
    #[ts(optional)]
    pub sources: Option<Vec<SourceDef>>,
    /// Saved project file. Required when the operation cites a reference (ADR-0025).
    #[serde(default)]
    #[ts(optional)]
    pub project_file: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub project_uid: Option<String>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ProjectReference>>", optional)]
    pub references: Vec<ProjectReference>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ConnectionBinding>>", optional)]
    pub connection_bindings: Vec<ConnectionBinding>,
    #[serde(default)]
    #[ts(optional)]
    pub execution_engine: Option<WarehouseDialect>,
    /// Output row LIMIT. Ignored when `full_preview` is true. Default sample = 50.
    #[serde(default)]
    #[ts(optional, type = "number")]
    pub row_limit: Option<u64>,
    /// No output row LIMIT (ADR-0041 Load full).
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub full_preview: bool,
}

/// `preview_prepared_join_side` request.
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct PrepSideArgs {
    pub side: String,
    #[serde(default)]
    #[ts(optional, type = "number")]
    pub limit: Option<u64>,
    /// Join-key column names on this side (left_on / right_on).
    #[serde(default)]
    #[ts(optional)]
    pub key_columns: Option<Vec<String>>,
    /// Distinct key tuples from the center result (same arity as key_columns).
    #[serde(default)]
    #[ts(optional, type = "Array<Array<unknown>>")]
    pub key_tuples: Option<Vec<Vec<Value>>>,
}

/// Full-input, server-paged navigation over distinct JOIN key tuples.
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct JoinKeyPageArgs {
    pub workspace: Workspace,
    pub host_query_id: String,
    #[ts(type = "number")]
    pub join_step_index: usize,
    #[serde(default)]
    #[ts(optional)]
    pub connections: Option<Vec<ConnectionDef>>,
    #[serde(default)]
    #[ts(optional)]
    pub sources: Option<Vec<SourceDef>>,
    #[serde(default)]
    #[ts(optional)]
    pub project_file: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub project_uid: Option<String>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ProjectReference>>", optional)]
    pub references: Vec<ProjectReference>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ConnectionBinding>>", optional)]
    pub connection_bindings: Vec<ConnectionBinding>,
    #[serde(default)]
    #[ts(optional)]
    pub execution_engine: Option<WarehouseDialect>,
    pub side: String,
    #[serde(default)]
    pub unmatched_only: bool,
    #[serde(default)]
    pub search: String,
    #[serde(default)]
    #[ts(type = "number")]
    pub offset: u64,
    #[ts(type = "number")]
    pub limit: u64,
}

/// Join Lens / Prepare / Basic tuple acquisition request.
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct JoinDiagArgs {
    pub workspace: Workspace,
    pub host_query_id: String,
    #[ts(type = "number")]
    pub join_step_index: usize,
    #[ts(optional)]
    pub connections: Option<Vec<ConnectionDef>>,
    #[serde(default)]
    #[ts(optional)]
    pub sources: Option<Vec<SourceDef>>,
    /// When true, Prepare rebuilds even if fingerprint matches (Reload sides).
    #[serde(default)]
    #[ts(optional)]
    pub force: Option<bool>,
    /// Per-column Suggest on composite Join ([ADR-0024](../../../docs/adr/0024-keymap-composite.md)).
    #[serde(default)]
    #[ts(optional, type = "number")]
    pub key_index: Option<usize>,
    /// Composite-map mode: Join key indices that form From ([ADR-0024]).
    #[serde(default)]
    #[ts(optional, type = "Array<number>")]
    pub composite_indices: Option<Vec<usize>>,
    /// Which slot within `composite_indices` is fuzzy-scored (others exact).
    #[serde(default)]
    #[ts(optional, type = "number")]
    pub composite_fuzzy_slot: Option<usize>,
    /// Read-only full-tuple retrieval; absent preserves legacy Auto behavior.
    #[serde(default)]
    #[ts(optional)]
    pub tuple: Option<dwh_engine::JoinTupleRequest>,
    /// ADR-0051: bounded re-acquisition, not a caller-owned candidate registry.
    #[serde(default)]
    #[ts(optional)]
    pub verification: Option<JoinTupleVerification>,
    /// Matching tab session — required for Host-minted Basic run identity.
    #[serde(default)]
    #[ts(optional)]
    pub matching_session_id: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub project_file: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub project_uid: Option<String>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ProjectReference>>", optional)]
    pub references: Vec<ProjectReference>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ConnectionBinding>>", optional)]
    pub connection_bindings: Vec<ConnectionBinding>,
    #[serde(default)]
    #[ts(optional)]
    pub execution_engine: Option<WarehouseDialect>,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct JoinTupleVerification {
    pub session_id: String,
    pub run_id: String,
    #[ts(type = "number")]
    pub semantic_revision: u64,
    #[ts(type = "number")]
    pub expected_semantic_revision: u64,
    #[ts(type = "number")]
    pub evidence_revision: u64,
    pub decisions: Vec<JoinTupleVerifyDecision>,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct JoinTupleVerifyDecision {
    pub candidate_id: String,
    pub source_parts: Vec<Option<String>>,
    pub output_values: Vec<Option<String>>,
    pub run_id: String,
    #[ts(type = "number")]
    pub evidence_revision: u64,
}

/// `join_key_fuzzy_suggest` response: engine suggestion plus Host-minted Basic run identity
/// (present only when `matchingSessionId` was sent and a tuple report was produced).
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct JoinKeyFuzzySuggestResult {
    #[serde(flatten)]
    #[ts(flatten)]
    pub suggest: JoinKeyFuzzySuggest,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub matching_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub run_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub evidence_revision: Option<u64>,
}

/// `matching_verify_join_tuples` response: decisions re-bound to live Host evidence.
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingJoinTuplesVerified {
    pub session_id: String,
    pub run_id: String,
    #[ts(type = "number")]
    pub evidence_revision: u64,
    pub materialized: Vec<MatchingJoinTupleMaterialized>,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct MatchingJoinTupleMaterialized {
    pub source_parts: Vec<Option<String>>,
    pub output_values: Vec<Option<String>>,
    pub candidate_id: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct ExplainArgs {
    pub workspace: Workspace,
    pub host_query_id: String,
    #[ts(type = "number")]
    pub join_step_index: usize,
    #[ts(optional)]
    pub keys: Option<Vec<JoinKeyTuple>>,
    #[ts(optional, type = "Array<number>")]
    pub preview_offsets: Option<Vec<u64>>,
    #[ts(optional)]
    pub connections: Option<Vec<ConnectionDef>>,
    #[serde(default)]
    #[ts(optional)]
    pub sources: Option<Vec<SourceDef>>,
    #[serde(default)]
    #[ts(optional)]
    pub project_file: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub project_uid: Option<String>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ProjectReference>>", optional)]
    pub references: Vec<ProjectReference>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ConnectionBinding>>", optional)]
    pub connection_bindings: Vec<ConnectionBinding>,
    #[serde(default)]
    #[ts(optional)]
    pub execution_engine: Option<WarehouseDialect>,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct ExplainKeyArgs {
    pub workspace: Workspace,
    pub host_query_id: String,
    #[ts(type = "number")]
    pub join_step_index: usize,
    pub side: String,
    #[ts(type = "Array<unknown>")]
    pub key_values: Vec<Value>,
    #[ts(optional)]
    pub connections: Option<Vec<ConnectionDef>>,
    #[serde(default)]
    #[ts(optional)]
    pub sources: Option<Vec<SourceDef>>,
    #[serde(default)]
    #[ts(optional)]
    pub project_file: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub project_uid: Option<String>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ProjectReference>>", optional)]
    pub references: Vec<ProjectReference>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ConnectionBinding>>", optional)]
    pub connection_bindings: Vec<ConnectionBinding>,
    #[serde(default)]
    #[ts(optional)]
    pub execution_engine: Option<WarehouseDialect>,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct BlameKeyArgs {
    pub workspace: Workspace,
    pub host_query_id: String,
    #[ts(type = "number")]
    pub join_step_index: usize,
    pub side: String,
    #[ts(type = "Array<unknown>")]
    pub key_values: Vec<Value>,
    #[ts(optional)]
    pub connections: Option<Vec<ConnectionDef>>,
    #[serde(default)]
    #[ts(optional)]
    pub sources: Option<Vec<SourceDef>>,
    #[serde(default)]
    #[ts(optional)]
    pub project_file: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub project_uid: Option<String>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ProjectReference>>", optional)]
    pub references: Vec<ProjectReference>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ConnectionBinding>>", optional)]
    pub connection_bindings: Vec<ConnectionBinding>,
    #[serde(default)]
    #[ts(optional)]
    pub execution_engine: Option<WarehouseDialect>,
}

/// Read-only matching inputs; accepting proposals uses existing KeyMap editing.
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(deny_unknown_fields)]
pub struct KeyMapFuzzyArgs {
    pub workspace: Workspace,
    #[serde(default)]
    #[ts(as = "Option<Vec<ConnectionDef>>", optional)]
    pub connections: Vec<ConnectionDef>,
    pub left: KeyMapMatchSource,
    pub right: KeyMapMatchSource,
    #[serde(default)]
    #[ts(as = "Option<KeyMatchOptions>", optional)]
    pub options: KeyMatchOptions,
}

// ---------------------------------------------------------------------------
// Dataset Matching (heavy)
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatchingDatasetArgs {
    pub workspace: Workspace,
    #[serde(default)]
    #[ts(as = "Option<Vec<ConnectionDef>>", optional)]
    pub connections: Vec<ConnectionDef>,
    #[serde(default)]
    #[ts(as = "Option<Vec<SourceDef>>", optional)]
    pub sources: Vec<SourceDef>,
    #[serde(default)]
    #[ts(optional)]
    pub project_file: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub project_uid: Option<String>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ProjectReference>>", optional)]
    pub references: Vec<ProjectReference>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ConnectionBinding>>", optional)]
    pub connection_bindings: Vec<ConnectionBinding>,
    #[serde(default)]
    #[ts(optional)]
    pub execution_engine: Option<WarehouseDialect>,
    pub request: DatasetMatchingRequest,
}

/// `matching_dataset_drop` response.
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
pub struct MatchingDatasetReleased {
    pub released: bool,
}

// ---------------------------------------------------------------------------
// KeyMap seed / export sync
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct SyncKeyMapsArgs {
    pub workspace: Workspace,
    pub export_path: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct SyncKeyMapsOut {
    pub workspace: Workspace,
    pub result: KeyMapSyncResult,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct PushKeyMapArgs {
    pub export_path: String,
    pub key_map: KeyMapDef,
}

/// `push_key_map_to_export` response: seed path relative to the export root.
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
pub struct KeyMapSeedPushResult {
    pub path: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct RemoveKeyMapSeedArgs {
    pub export_path: String,
    pub map_id: String,
}

/// `remove_key_map_from_export` response: removed seed path, `null` when none existed.
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
pub struct KeyMapSeedRemoveResult {
    pub path: Option<String>,
}

// ---------------------------------------------------------------------------
// Export / dbt
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct PreviewDbtArgs {
    pub workspace: Workspace,
    pub query_id: String,
    #[ts(optional)]
    pub target_dialect: Option<WarehouseDialect>,
    #[ts(optional)]
    pub connections: Option<Vec<ConnectionDef>>,
    #[serde(default)]
    #[ts(optional)]
    pub sources: Option<Vec<SourceDef>>,
    #[serde(default)]
    #[ts(optional)]
    pub project_file: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub project_uid: Option<String>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ProjectReference>>", optional)]
    pub references: Vec<ProjectReference>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ConnectionBinding>>", optional)]
    pub connection_bindings: Vec<ConnectionBinding>,
    #[serde(default)]
    #[ts(optional)]
    pub execution_engine: Option<WarehouseDialect>,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct ExportArgs {
    pub pipeline_name: String,
    pub workspace: Workspace,
    pub output_dir: String,
    #[ts(optional)]
    pub dbt_target: Option<DbtTarget>,
    #[ts(optional)]
    pub target_dialect: Option<WarehouseDialect>,
    #[ts(optional)]
    pub connections: Option<Vec<ConnectionDef>>,
    #[serde(default)]
    #[ts(optional)]
    pub sources: Option<Vec<SourceDef>>,
    /// Explicit engine (overrides dialect-alone legacy when set with destination).
    #[ts(optional)]
    pub execution_engine: Option<WarehouseDialect>,
    #[ts(optional)]
    pub destination_kind: Option<WarehouseDialect>,
    /// Destination Postgres connection id → inject `DWH_PG_DSN` for post-export parse.
    #[ts(optional)]
    pub destination_connection_id: Option<String>,
    /// Postgres schema for published marts (default `public`).
    #[ts(optional)]
    pub destination_schema: Option<String>,
    /// Query ids to export as `mart_*` (`Project.outputs`; empty → focus only).
    #[serde(default)]
    #[ts(optional)]
    pub outputs: Option<Vec<String>>,
    /// When true, skip post-export `dbt parse` (UI runs parse as a separate phase).
    #[serde(default)]
    #[ts(optional)]
    pub skip_parse: Option<bool>,
    /// Saved project file. Required when the operation cites a reference (ADR-0025).
    #[serde(default)]
    #[ts(optional)]
    pub project_file: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub project_uid: Option<String>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ProjectReference>>", optional)]
    pub references: Vec<ProjectReference>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ConnectionBinding>>", optional)]
    pub connection_bindings: Vec<ConnectionBinding>,
}

/// `parse_export` / `build_export` / `list_export_tree` request.
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct PathArg {
    pub path: String,
    /// Optional process env for dbt (`DWH_PG_DSN`, …) from destination connection.
    #[serde(default)]
    #[ts(optional)]
    pub env: Option<HashMap<String, String>>,
    #[ts(optional)]
    pub connections: Option<Vec<ConnectionDef>>,
    #[ts(optional)]
    pub destination_connection_id: Option<String>,
    /// When true, update last-opened session path (Open / Restore). Peek loads stay false.
    #[serde(default)]
    #[ts(optional)]
    pub remember: Option<bool>,
}

/// `parse_export` / `build_export` response (offline dbt CLI run).
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
pub struct DbtCommandOutcome {
    pub ok: bool,
    pub log: String,
}

// ---------------------------------------------------------------------------
// Postgres
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct ConnStrArgs {
    pub connection_string: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct DescribeArgs {
    pub connection_string: String,
    pub schema: String,
    pub table_name: String,
}

// ---------------------------------------------------------------------------
// References (ADR-0025)
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceStatusesArgs {
    pub project_file: String,
    #[serde(default)]
    #[ts(as = "Option<Vec<ProjectReference>>", optional)]
    pub references: Vec<ProjectReference>,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct MakeReferenceArgs {
    pub project_file: String,
    pub owner_file: String,
    pub alias: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct RelinkReferenceArgs {
    pub project_file: String,
    pub reference: ProjectReference,
    pub owner_file: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct RefreshReferenceArgs {
    pub project_file: String,
    pub project_uid: String,
    pub reference_id: String,
    #[serde(default)]
    #[ts(as = "Option<Vec<ProjectReference>>", optional)]
    pub references: Vec<ProjectReference>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ConnectionBinding>>", optional)]
    pub connection_bindings: Vec<ConnectionBinding>,
    pub workspace: Workspace,
    #[serde(default)]
    #[ts(as = "Option<Vec<SourceDef>>", optional)]
    pub sources: Vec<SourceDef>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ConnectionDef>>", optional)]
    pub connections: Vec<ConnectionDef>,
    #[serde(default)]
    #[ts(optional)]
    pub execution_engine: Option<WarehouseDialect>,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceConsumersArgs {
    pub workspace: Workspace,
    pub reference_id: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct CopyReferencedArgs {
    pub project_file: String,
    #[serde(default)]
    #[ts(as = "Option<Vec<ProjectReference>>", optional)]
    pub references: Vec<ProjectReference>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ConnectionBinding>>", optional)]
    pub connection_bindings: Vec<ConnectionBinding>,
    #[serde(default)]
    #[ts(as = "Option<Vec<ConnectionDef>>", optional)]
    pub connections: Vec<ConnectionDef>,
    #[serde(default)]
    #[ts(optional)]
    pub execution_engine: Option<WarehouseDialect>,
    pub reference_id: String,
    pub kind: ObjectKind,
    pub object_id: String,
    pub new_local_id: String,
    pub new_name: String,
}

// ---------------------------------------------------------------------------
// LLM / settings / workspace bootstrap
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct SetLlmArgs {
    pub base_url: String,
    pub model: String,
    #[serde(default)]
    #[ts(optional)]
    pub api_key: Option<String>,
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub clear_api_key: bool,
}

/// `get_llm_config` / `set_llm_config` response. Never carries the API key itself.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
pub struct LlmPublicConfig {
    pub base_url: String,
    pub model: String,
    pub api_key_set: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct LlmChatArgs {
    /// OpenAI-compatible chat messages, forwarded verbatim.
    #[ts(type = "Array<unknown>")]
    pub messages: Vec<Value>,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
pub struct LlmChatResult {
    pub content: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct SetAppSettingsArgs {
    pub settings: AppSettings,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct GlobalConnectionsArgs {
    pub connections: Vec<ConnectionDef>,
}

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct DemoArgs {
    pub name: String,
}
