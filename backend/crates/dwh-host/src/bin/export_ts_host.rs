//! Export host wire types to TypeScript (ADR-0029).

use std::path::PathBuf;

use dwh_host::commands::keymap::KeyMapWhArgs;
use dwh_host::commands::matching::{
    MatchingAcquireJoinArgs, MatchingAuthorizeBasicSaveArgs, MatchingAuthorizeDecision,
    MatchingAuthorizeJoinSaveArgs, MatchingAuthorizeJoinSaveResult, MatchingAutoEligibleArgs,
    MatchingAutoEligibleResult, MatchingBasicAutoEligibleArgs, MatchingRegisterBinding,
    MatchingCapsDto, MatchingDatasetPageArgs, MatchingDraftAcceptArgs, MatchingRunCacheEvictArgs,
    MatchingDraftAcceptResult, MatchingJoinLookupResult, MatchingJoinSnapshot,
    MatchingJoinVerified, MatchingLlmIntakeArgs, MatchingLookupPage, MatchingPlanCommitArgs,
    MatchingPersistPlanReceipt, MatchingPlanCommitResult, MatchingProgressArgs,
    MatchingProgressListArgs, MatchingPublishSourceArgs, MatchingRegisterRunCandidatesArgs,
    MatchingRegisterRunCandidatesResult,
};
use dwh_host::commands::pg_import::{
    PgImportCommitArgs, PgImportDiagnoseArgs, PgImportScanArgs, PgImportScanHit,
};
use dwh_host::commands::project::{LoadProjectArgs, ProjectContext, SaveProjectArgs};
use dwh_host::error::HostError;
use dwh_engine::{
    BlameUnmatchedKeyResult, DatasetApprovedMappingPage, DatasetMatchingComparison,
    DatasetMatchingEstimate, DatasetMatchingPage, DatasetMatchingRequest, DatasetMatchingRun,
    DatasetReviewRequest, DatasetReviewStats, ExplainJoinKeyResult, ExplainJoinRowsResult,
    JoinDiagnostics, JoinKeyFuzzySuggest, JoinKeyNearMiss, JoinKeySide, JoinKeyTuple,
    JoinPrepareProgress, JoinPrepareResult, JoinPrepareStatus, JoinRowExplanation, JoinTupleReport,
    KeyMapDirtyBaseline, KeyMapDirtyDelta, KeyMapReadResult, KeyMapWriteResult,
    LLM_CANDIDATES_PER_KEY, LLM_RETRIES_PER_REQUEST, LOCAL_TARGET_UNIVERSE_ROWS,
    MASS_RUN_UNIQUE_KEYS, MAX_LLM_CALLS_PER_RUN, MatchingCandidateObservation, MatchingCheckpoint,
    MatchingJoinAcquisition, MatchingJoinScope, MatchingMergeItem, MatchingPlan,
    MatchingProgressSummary, MatchingPublicationHistoryRow, MatchingPublicationReceipt,
    MatchingRetrieveRequest, MatchingRetrieveResult, MatchingScoreEdge, PARALLEL_LLM_REQUESTS,
    PreviewResult, RETRIEVAL_SHORTLIST_PER_KEY, TRIAL_UNIQUE_KEYS,
};
use std::path::Path;
use ts_rs::TS;

/// Append Rust matching caps into `constants.ts` (written earlier by export-ts).
fn append_matching_caps_constants(out: &Path) {
    let path = out.join("constants.ts");
    let existing = std::fs::read_to_string(&path).unwrap_or_else(|_| {
        String::from("/* eslint-disable */\n/** Generated constants — do not edit. */\n")
    });
    if existing.contains("MATCHING_CAPS") {
        return;
    }
    let block = format!(
        r#"
/** ADR-0044 Matching run caps — SoT in dwh-engine matching/caps.rs (ADR-0056 Z3). */
export const MATCHING_CAPS = {{
  trialUniqueKeys: {trial},
  massRunUniqueKeys: {mass},
  retrievalShortlistPerKey: {shortlist},
  llmCandidatesPerKey: {llm_cand},
  localTargetUniverseRows: {universe},
  parallelLlmRequests: {parallel},
  llmRetriesPerRequest: {retries},
  maxLlmCallsPerRun: {max_llm},
}} as const;
"#,
        trial = TRIAL_UNIQUE_KEYS,
        mass = MASS_RUN_UNIQUE_KEYS,
        shortlist = RETRIEVAL_SHORTLIST_PER_KEY,
        llm_cand = LLM_CANDIDATES_PER_KEY,
        universe = LOCAL_TARGET_UNIVERSE_ROWS,
        parallel = PARALLEL_LLM_REQUESTS,
        retries = LLM_RETRIES_PER_REQUEST,
        max_llm = MAX_LLM_CALLS_PER_RUN,
    );
    std::fs::write(&path, existing + &block).expect("append MATCHING_CAPS");
}

fn main() {
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../packages/contracts");
    std::fs::create_dir_all(&out).expect("create generated dir");

    HostError::export_all_to(&out).expect("export HostError");
    SaveProjectArgs::export_all_to(&out).expect("export SaveProjectArgs");
    LoadProjectArgs::export_all_to(&out).expect("export LoadProjectArgs");
    ProjectContext::export_all_to(&out).expect("export ProjectContext");
    KeyMapWhArgs::export_all_to(&out).expect("export KeyMapWhArgs");
    KeyMapWriteResult::export_all_to(&out).expect("export KeyMapWriteResult");
    KeyMapReadResult::export_all_to(&out).expect("export KeyMapReadResult");
    MatchingMergeItem::export_all_to(&out).expect("export MatchingMergeItem");

    // ADR-0056 Phase 0: roots that may not be reachable from Save/KeyMap DTOs alone.
    KeyMapDirtyDelta::export_all_to(&out).expect("export KeyMapDirtyDelta");
    KeyMapDirtyBaseline::export_all_to(&out).expect("export KeyMapDirtyBaseline");

    // ADR-0056 Z2: PgImport Host DTOs.
    PgImportScanArgs::export_all_to(&out).expect("export PgImportScanArgs");
    PgImportCommitArgs::export_all_to(&out).expect("export PgImportCommitArgs");
    PgImportDiagnoseArgs::export_all_to(&out).expect("export PgImportDiagnoseArgs");
    PgImportScanHit::export_all_to(&out).expect("export PgImportScanHit");

    // ADR-0056 Z3: Matching Host DTOs.
    MatchingCapsDto::export_all_to(&out).expect("export MatchingCapsDto");
    append_matching_caps_constants(&out);
    MatchingPlan::export_all_to(&out).expect("export MatchingPlan");
    MatchingRetrieveRequest::export_all_to(&out).expect("export MatchingRetrieveRequest");
    MatchingRetrieveResult::export_all_to(&out).expect("export MatchingRetrieveResult");
    JoinKeyFuzzySuggest::export_all_to(&out).expect("export JoinKeyFuzzySuggest");
    JoinTupleReport::export_all_to(&out).expect("export JoinTupleReport");
    dwh_engine::JoinTupleRequest::export_all_to(&out).expect("export JoinTupleRequest");
    PreviewResult::export_all_to(&out).expect("export PreviewResult");
    dwh_engine::ColumnMetadata::export_all_to(&out).expect("export ColumnMetadata");
    JoinPrepareResult::export_all_to(&out).expect("export JoinPrepareResult");
    JoinPrepareStatus::export_all_to(&out).expect("export JoinPrepareStatus");
    JoinPrepareProgress::export_all_to(&out).expect("export JoinPrepareProgress");
    JoinDiagnostics::export_all_to(&out).expect("export JoinDiagnostics");
    MatchingJoinSnapshot::export_all_to(&out).expect("export MatchingJoinSnapshot");
    MatchingAcquireJoinArgs::export_all_to(&out).expect("export MatchingAcquireJoinArgs");
    MatchingJoinVerified::export_all_to(&out).expect("export MatchingJoinVerified");
    MatchingJoinLookupResult::export_all_to(&out).expect("export MatchingJoinLookupResult");
    MatchingLookupPage::export_all_to(&out).expect("export MatchingLookupPage");
    MatchingJoinAcquisition::export_all_to(&out).expect("export MatchingJoinAcquisition");
    MatchingJoinScope::export_all_to(&out).expect("export MatchingJoinScope");

    // ADR-0056 Z3: Dataset Matching, progress, publication, explain/near-miss, accept/commit/LLM.
    DatasetMatchingRequest::export_all_to(&out).expect("export DatasetMatchingRequest");
    DatasetMatchingEstimate::export_all_to(&out).expect("export DatasetMatchingEstimate");
    DatasetMatchingRun::export_all_to(&out).expect("export DatasetMatchingRun");
    DatasetMatchingPage::export_all_to(&out).expect("export DatasetMatchingPage");
    DatasetReviewRequest::export_all_to(&out).expect("export DatasetReviewRequest");
    DatasetReviewStats::export_all_to(&out).expect("export DatasetReviewStats");
    DatasetApprovedMappingPage::export_all_to(&out).expect("export DatasetApprovedMappingPage");
    DatasetMatchingComparison::export_all_to(&out).expect("export DatasetMatchingComparison");
    MatchingCheckpoint::export_all_to(&out).expect("export MatchingCheckpoint");
    MatchingProgressSummary::export_all_to(&out).expect("export MatchingProgressSummary");
    MatchingProgressArgs::export_all_to(&out).expect("export MatchingProgressArgs");
    MatchingProgressListArgs::export_all_to(&out).expect("export MatchingProgressListArgs");
    MatchingDatasetPageArgs::export_all_to(&out).expect("export MatchingDatasetPageArgs");
    MatchingPublishSourceArgs::export_all_to(&out).expect("export MatchingPublishSourceArgs");
    MatchingPublicationReceipt::export_all_to(&out).expect("export MatchingPublicationReceipt");
    MatchingPublicationHistoryRow::export_all_to(&out).expect("export MatchingPublicationHistoryRow");
    ExplainJoinRowsResult::export_all_to(&out).expect("export ExplainJoinRowsResult");
    ExplainJoinKeyResult::export_all_to(&out).expect("export ExplainJoinKeyResult");
    BlameUnmatchedKeyResult::export_all_to(&out).expect("export BlameUnmatchedKeyResult");
    JoinKeySide::export_all_to(&out).expect("export JoinKeySide");
    JoinKeyTuple::export_all_to(&out).expect("export JoinKeyTuple");
    JoinRowExplanation::export_all_to(&out).expect("export JoinRowExplanation");
    JoinKeyNearMiss::export_all_to(&out).expect("export JoinKeyNearMiss");
    MatchingLlmIntakeArgs::export_all_to(&out).expect("export MatchingLlmIntakeArgs");
    MatchingDraftAcceptArgs::export_all_to(&out).expect("export MatchingDraftAcceptArgs");
    MatchingDraftAcceptResult::export_all_to(&out).expect("export MatchingDraftAcceptResult");
    MatchingPlanCommitArgs::export_all_to(&out).expect("export MatchingPlanCommitArgs");
    MatchingPlanCommitResult::export_all_to(&out).expect("export MatchingPlanCommitResult");
    MatchingPersistPlanReceipt::export_all_to(&out).expect("export MatchingPersistPlanReceipt");
    MatchingAuthorizeJoinSaveArgs::export_all_to(&out).expect("export MatchingAuthorizeJoinSaveArgs");
    MatchingAuthorizeJoinSaveResult::export_all_to(&out)
        .expect("export MatchingAuthorizeJoinSaveResult");
    MatchingAuthorizeBasicSaveArgs::export_all_to(&out).expect("export MatchingAuthorizeBasicSaveArgs");
    MatchingAuthorizeDecision::export_all_to(&out).expect("export MatchingAuthorizeDecision");
    MatchingRegisterBinding::export_all_to(&out).expect("export MatchingRegisterBinding");
    MatchingAutoEligibleArgs::export_all_to(&out).expect("export MatchingAutoEligibleArgs");
    MatchingBasicAutoEligibleArgs::export_all_to(&out).expect("export MatchingBasicAutoEligibleArgs");
    MatchingAutoEligibleResult::export_all_to(&out).expect("export MatchingAutoEligibleResult");
    dwh_engine::MatchingFinalDiffRow::export_all_to(&out).expect("export MatchingFinalDiffRow");
    dwh_engine::MatchingFinalDiffSummary::export_all_to(&out)
        .expect("export MatchingFinalDiffSummary");
    dwh_engine::MatchingFinalDiffKind::export_all_to(&out).expect("export MatchingFinalDiffKind");
    MatchingRunCacheEvictArgs::export_all_to(&out).expect("export MatchingRunCacheEvictArgs");
    MatchingRegisterRunCandidatesArgs::export_all_to(&out)
        .expect("export MatchingRegisterRunCandidatesArgs");
    MatchingRegisterRunCandidatesResult::export_all_to(&out)
        .expect("export MatchingRegisterRunCandidatesResult");
    MatchingCandidateObservation::export_all_to(&out).expect("export MatchingCandidateObservation");
    MatchingScoreEdge::export_all_to(&out).expect("export MatchingScoreEdge");

    // ADR-0056 Phase 1c: Graph Authority + Host API handshake DTOs.
    dwh_pipeline::graph_authoring::GraphProjection::export_all_to(&out)
        .expect("export GraphProjection");
    dwh_pipeline::graph_authoring::GraphNode::export_all_to(&out).expect("export GraphNode");
    dwh_pipeline::graph_authoring::GraphEdge::export_all_to(&out).expect("export GraphEdge");
    dwh_pipeline::graph_authoring::GraphEdgeKind::export_all_to(&out).expect("export GraphEdgeKind");
    dwh_pipeline::graph_authoring::GraphBasisEvidence::export_all_to(&out)
        .expect("export GraphBasisEvidence");
    dwh_pipeline::graph_authoring::GraphBasisResult::export_all_to(&out)
        .expect("export GraphBasisResult");
    dwh_host::dto::GraphProjectArgs::export_all_to(&out).expect("export GraphProjectArgs");
    dwh_host::dto::EmptyArgs::export_all_to(&out).expect("export EmptyArgs");
    dwh_host::dto::HostApiInfo::export_all_to(&out).expect("export HostApiInfo");

    // ADR-0056 Phase D: Mapping domain commands (tuple plan, Apply, create wizard).
    dwh_host::commands::mapping::MappingTuplePlanArgs::export_all_to(&out).expect("export MappingTuplePlanArgs");
    dwh_host::commands::mapping::MappingTuplePlanResponse::export_all_to(&out)
        .expect("export MappingTuplePlanResponse");
    dwh_host::commands::mapping::MappingApplyArgs::export_all_to(&out).expect("export MappingApplyArgs");
    dwh_host::commands::mapping::MappingApplyResponse::export_all_to(&out).expect("export MappingApplyResponse");
    dwh_host::commands::mapping::MappingCreateArgs::export_all_to(&out).expect("export MappingCreateArgs");
    dwh_host::commands::mapping::MappingCreateResponse::export_all_to(&out).expect("export MappingCreateResponse");
    dwh_host::commands::mapping::MappingCheckGateArgs::export_all_to(&out).expect("export MappingCheckGateArgs");
    dwh_host::commands::mapping::MappingCheckGateResponse::export_all_to(&out)
        .expect("export MappingCheckGateResponse");

    // Barrel: every ts-rs file in the directory (stable order). No hand-listed types to forget.
    let mut names: Vec<String> = std::fs::read_dir(&out)
        .expect("read contracts dir")
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let path = e.path();
            if path.extension().and_then(|x| x.to_str()) != Some("ts") {
                return None;
            }
            let stem = path.file_stem()?.to_str()?.to_string();
            if stem == "index" {
                return None;
            }
            let head = std::fs::read_to_string(&path).ok()?;
            head.contains("generated by [ts-rs]").then_some(stem)
        })
        .collect();
    names.sort();

    // `commands.ts`: typed command map. Types without a generated ts-rs DTO degrade to
    // `UntypedArgs`/`JsonValue` and are listed in `UNTYPED_HOST_COMMAND_TYPES`.
    let generated: std::collections::HashSet<&str> = names.iter().map(String::as_str).collect();
    std::fs::write(
        out.join("commands.ts"),
        dwh_host::generate_commands_ts_with(&|t| generated.contains(t)),
    )
    .expect("write commands.ts");

    let mut index = String::from(
        "/* eslint-disable */\n/**\n * Generated from Rust via `scripts/export-ts-types.sh` (ADR-0029 / ADR-0056).\n * Do not edit by hand — regenerate instead.\n */\n",
    );
    // Rust-owned constants / Serde default fixtures (written by export-ts).
    if out.join("constants.ts").is_file() {
        index.push_str("export {\n  PROJECT_FORMAT_VERSION,\n  DEFAULT_FROM_COLUMN,\n  DEFAULT_FILE_PATH_KIND,\n  DEFAULT_EXECUTION_ENGINE,\n  DEFAULT_QUERY_EXECUTION,\n  DEFAULT_MATERIALIZATION,\n  DEFAULT_DBT_TARGET,\n  DEFAULT_DERIVE_MODE,\n  DEFAULT_KEY_MAP_STORAGE,\n  DEFAULT_DESTINATION,\n  DEFAULT_S3_PARAMS,\n  DEFAULT_KEY_MAP_SKELETON,\n  MATCHING_CAPS,\n} from \"./constants\";\n");
    }
    for name in &names {
        index.push_str(&format!("export type {{ {name} }} from \"./{name}\";\n"));
    }
    // Typed Host command map (generated from `command_catalog`).
    index.push_str(
        "\nexport type {\n  HostCommandMap,\n  HostCommandName,\n  HostCommandRequest,\n  HostCommandResponse,\n  JsonValue,\n  UntypedArgs,\n} from \"./commands\";\nexport {\n  HOST_API_FINGERPRINT,\n  HOST_RPC_PROTOCOL_VERSION,\n  UNTYPED_HOST_COMMAND_TYPES,\n} from \"./commands\";\n",
    );
    // Backward-compatible aliases for former opaque placeholders (ADR-0056 Phase 0).
    index.push_str(
        "\n/** @deprecated Use `Project`. */\nexport type { Project as WireProject } from \"./Project\";\n\
/** @deprecated Use `KeyMapDef`. */\nexport type { KeyMapDef as WireKeyMapDef } from \"./KeyMapDef\";\n\
/** @deprecated Use `KeyMapEntry`. */\nexport type { KeyMapEntry as WireKeyMapEntry } from \"./KeyMapEntry\";\n\
/** @deprecated Use `KeyMapDirtyDelta`. */\nexport type { KeyMapDirtyDelta as WireKeyMapDirtyDelta } from \"./KeyMapDirtyDelta\";\n\
/** @deprecated Use `PgImportRegistry`. */\nexport type { PgImportRegistry as WirePgImportRegistry } from \"./PgImportRegistry\";\n\
/** @deprecated Use `KeyMapWriteResult`. */\nexport type { KeyMapWriteResult as KeyMapWriteResultDto } from \"./KeyMapWriteResult\";\n\
/** @deprecated Use `KeyMapReadResult`. */\nexport type { KeyMapReadResult as KeyMapReadResultDto } from \"./KeyMapReadResult\";\n\
/** @deprecated Use `MatchingMergeItem`. */\nexport type { MatchingMergeItem as MatchingMergeItemDto } from \"./MatchingMergeItem\";\n",
    );
    std::fs::write(out.join("index.ts"), index).expect("write index.ts");
    eprintln!("exported host wire types → {}", out.display());
}
