//! Export Rust IR wire types to TypeScript (ADR-0029).
//!
//! Run via `scripts/export-ts-types.sh` or `cargo run -p dwh-pipeline --bin export-ts`.
//! Host DTOs are appended by `export-ts-host` (same script).

use std::path::PathBuf;

use dwh_pipeline::{
    ApplyKeyMapOutputBinding, CheckDeltaAttribution, CheckRun, KeyMapAuthoringContext, KeyMapDef,
    KeyMapEntry, MappingCheck, ObjectTarget, PgImportRegistry, Project, TransformationStep,
};
use ts_rs::TS;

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
    PgImportRegistry::export_all_to(&out).expect("export PgImportRegistry");
    ObjectTarget::export_all_to(&out).expect("export ObjectTarget");
    TransformationStep::export_all_to(&out).expect("export TransformationStep");

    // Index is finalized by export-ts-host after this bin runs.
    eprintln!("exported pipeline IR → {}", out.display());
}
