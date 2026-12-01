//! Export Rust IR wire types to TypeScript (ADR-0029).
//!
//! Run via `scripts/export-ts-types.sh` or `cargo run -p dwh-pipeline --bin export-ts`.
//! Host DTOs are appended by `export-ts-host` (same script).
//!
//! Also writes `constants.ts` — Rust-owned format version and Serde default fixtures
//! (ADR-0056 zero-manual mapping / Z1). Do not hand-mirror these in Application.

use std::path::PathBuf;

use dwh_pipeline::{
    ApplyKeyMapOutputBinding, CheckDeltaAttribution, CheckRun, ConfirmedBinding, Destination,
    DbtTarget, DeriveMode, ExecutionEngine, FilePathKind, ImportColumn, KeyMapAuthoringContext,
    KeyMapDef, KeyMapEntry, KeyMapRowId, KeyMapStorage, MappingCheck, MappingKeyDiagnosis, Materialization,
    ObjectKind, ObjectTarget, PgImportOutcome, PgImportPlan, PgImportRegistry, PgRelationSnapshot,
    PlannedRelation, Project, QueryEditArgs, QueryEditResponse, QueryExecution, S3Params, TransformationStep, PROJECT_FORMAT_VERSION,
};
use ts_rs::TS;

fn write_constants(out: &PathBuf) {
    let default_destination =
        serde_json::to_string(&Destination::default()).expect("serialize Destination::default");
    let default_key_map_storage =
        serde_json::to_string(&KeyMapStorage::default()).expect("serialize KeyMapStorage::default");
    let default_s3 =
        serde_json::to_string(&S3Params::default()).expect("serialize S3Params::default");
    let default_file_path_kind =
        serde_json::to_string(&FilePathKind::default()).expect("serialize FilePathKind::default");
    let default_execution_engine =
        serde_json::to_string(&ExecutionEngine::default()).expect("serialize ExecutionEngine");
    let default_query_execution =
        serde_json::to_string(&QueryExecution::default()).expect("serialize QueryExecution");
    let default_materialization =
        serde_json::to_string(&Materialization::default()).expect("serialize Materialization");
    let default_dbt_target =
        serde_json::to_string(&DbtTarget::default()).expect("serialize DbtTarget");
    let default_derive_mode =
        serde_json::to_string(&DeriveMode::default()).expect("serialize DeriveMode");
    let default_from_column =
        serde_json::to_string(&KeyMapDef::new("", "").from_columns[0]).expect("serialize from_column");
    let default_key_map_skeleton = serde_json::to_string(&KeyMapDef::new("", ""))
        .expect("serialize KeyMapDef::new skeleton");

    let body = format!(
        r#"/* eslint-disable */
/**
 * Generated from Rust via `scripts/export-ts-types.sh` (ADR-0056 Z1).
 * Rust-owned constants and Serde default fixtures — do not edit or hand-mirror.
 */
export const PROJECT_FORMAT_VERSION = {ver} as const;
export const DEFAULT_FROM_COLUMN = {from_col} as const;
export const DEFAULT_FILE_PATH_KIND = {path_kind} as const;
export const DEFAULT_EXECUTION_ENGINE = {engine} as const;
export const DEFAULT_QUERY_EXECUTION = {qexec} as const;
export const DEFAULT_MATERIALIZATION = {mat} as const;
export const DEFAULT_DBT_TARGET = {dbt} as const;
export const DEFAULT_DERIVE_MODE = {derive} as const;
export const DEFAULT_KEY_MAP_STORAGE = {storage} as const;
export const DEFAULT_DESTINATION = {dest} as const;
export const DEFAULT_S3_PARAMS = {s3} as const;
/** Rust `KeyMapDef::new("", "")` skeleton (empty id/name — overlay before use). */
export const DEFAULT_KEY_MAP_SKELETON = {keymap} as const;
"#,
        ver = PROJECT_FORMAT_VERSION,
        from_col = default_from_column,
        path_kind = default_file_path_kind,
        engine = default_execution_engine,
        qexec = default_query_execution,
        mat = default_materialization,
        dbt = default_dbt_target,
        derive = default_derive_mode,
        storage = default_key_map_storage,
        dest = default_destination,
        s3 = default_s3,
        keymap = default_key_map_skeleton,
    );
    std::fs::write(out.join("constants.ts"), body).expect("write constants.ts");
}

fn main() {
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../packages/contracts");
    std::fs::create_dir_all(&out).expect("create generated dir");

    MappingCheck::export_all_to(&out).expect("export MappingCheck");
    CheckRun::export_all_to(&out).expect("export CheckRun");
    CheckDeltaAttribution::export_all_to(&out).expect("export CheckDeltaAttribution");
    KeyMapAuthoringContext::export_all_to(&out).expect("export KeyMapAuthoringContext");
    ApplyKeyMapOutputBinding::export_all_to(&out).expect("export ApplyKeyMapOutputBinding");

    // ADR-0056 Phase 0: strong wire roots (export_all_to pulls transitive deps).
    Project::export_all_to(&out).expect("export Project");
    KeyMapDef::export_all_to(&out).expect("export KeyMapDef");
    KeyMapEntry::export_all_to(&out).expect("export KeyMapEntry");
    KeyMapRowId::export_all_to(&out).expect("export KeyMapRowId");
    PgImportRegistry::export_all_to(&out).expect("export PgImportRegistry");
    // ADR-0056 Z2: PgImport plan / diagnose / outcome roots (pulls ImportColumn, ConfirmedBinding, …).
    PgImportPlan::export_all_to(&out).expect("export PgImportPlan");
    PlannedRelation::export_all_to(&out).expect("export PlannedRelation");
    ConfirmedBinding::export_all_to(&out).expect("export ConfirmedBinding");
    ImportColumn::export_all_to(&out).expect("export ImportColumn");
    PgRelationSnapshot::export_all_to(&out).expect("export PgRelationSnapshot");
    MappingKeyDiagnosis::export_all_to(&out).expect("export MappingKeyDiagnosis");
    PgImportOutcome::export_all_to(&out).expect("export PgImportOutcome");
    ObjectKind::export_all_to(&out).expect("export ObjectKind");
    ObjectTarget::export_all_to(&out).expect("export ObjectTarget");
    TransformationStep::export_all_to(&out).expect("export TransformationStep");

    // ADR-0056 Phase C: Query Editing domain commands.
    QueryEditArgs::export_all_to(&out).expect("export QueryEditArgs");
    QueryEditResponse::export_all_to(&out).expect("export QueryEditResponse");

    write_constants(&out);

    // Index is finalized by export-ts-host after this bin runs.
    eprintln!("exported pipeline IR → {}", out.display());
}
