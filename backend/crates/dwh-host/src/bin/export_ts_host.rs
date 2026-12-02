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
    MatchingProgressListArgs, MatchingPublishSourceArgs, SemanticHostPrepareArgs, SemanticHostProgressArgs, MatchingRegisterRunCandidatesArgs,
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
    MatchingPausedRestore,
    SemanticPrepareRequest,SemanticRunReceipt,SemanticCandidatesRequest,SemanticCandidate,
    SemanticCandidatePage,SemanticVerifyRequest,SemanticVerification,SemanticDecisionRequest,
    SemanticApprovedRow,SemanticRunArgs,SemanticCheckpointRequest,SemanticCheckpointSummary,
    SemanticLeftPageRequest,SemanticLeftPage,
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
    dwh_host::commands::pg_import::PgImportFingerprintArgs::export_all_to(&out)
        .expect("export PgImportFingerprintArgs");
    dwh_host::commands::pg_import::PgImportFingerprintResult::export_all_to(&out)
        .expect("export PgImportFingerprintResult");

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
    MatchingPausedRestore::export_all_to(&out).expect("export MatchingPausedRestore");
    SemanticHostPrepareArgs::export_all_to(&out).expect("semantic host prepare");
    SemanticHostProgressArgs::export_all_to(&out).expect("semantic host progress");
    SemanticPrepareRequest::export_all_to(&out).expect("semantic prepare");
    SemanticRunReceipt::export_all_to(&out).expect("semantic receipt");
    SemanticCandidatesRequest::export_all_to(&out).expect("semantic candidates request");
    SemanticCandidate::export_all_to(&out).expect("semantic candidate");
    SemanticCandidatePage::export_all_to(&out).expect("semantic candidate page");
    SemanticVerifyRequest::export_all_to(&out).expect("semantic verify request");
    SemanticVerification::export_all_to(&out).expect("semantic verification");
    SemanticDecisionRequest::export_all_to(&out).expect("semantic decision request");
    SemanticApprovedRow::export_all_to(&out).expect("semantic approved");
    SemanticRunArgs::export_all_to(&out).expect("semantic run args");
    SemanticCheckpointRequest::export_all_to(&out).expect("semantic checkpoint request");
    SemanticCheckpointSummary::export_all_to(&out).expect("semantic checkpoint summary");
    SemanticLeftPageRequest::export_all_to(&out).expect("semantic left page request");
    SemanticLeftPage::export_all_to(&out).expect("semantic left page");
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
    dwh_engine::MatchingCandidate::export_all_to(&out).expect("export MatchingCandidate");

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

    // Formerly-untyped Host request DTOs (wire_dto) — shrink UNTYPED_HOST_COMMAND_TYPES.
    use dwh_host::wire_dto::*;
    PreviewArgs::export_all_to(&out).expect("export PreviewArgs");
    PrepSideArgs::export_all_to(&out).expect("export PrepSideArgs");
    JoinDiagArgs::export_all_to(&out).expect("export JoinDiagArgs");
    JoinTupleVerification::export_all_to(&out).expect("export JoinTupleVerification");
    JoinTupleVerifyDecision::export_all_to(&out).expect("export JoinTupleVerifyDecision");
    ExplainArgs::export_all_to(&out).expect("export ExplainArgs");
    ExplainKeyArgs::export_all_to(&out).expect("export ExplainKeyArgs");
    BlameKeyArgs::export_all_to(&out).expect("export BlameKeyArgs");
    KeyMapFuzzyArgs::export_all_to(&out).expect("export KeyMapFuzzyArgs");
    MatchingDatasetArgs::export_all_to(&out).expect("export MatchingDatasetArgs");
    MatchingDatasetReleased::export_all_to(&out).expect("export MatchingDatasetReleased");
    MatchingJoinTuplesVerified::export_all_to(&out).expect("export MatchingJoinTuplesVerified");
    JoinKeyFuzzySuggestResult::export_all_to(&out).expect("export JoinKeyFuzzySuggestResult");
    SyncKeyMapsArgs::export_all_to(&out).expect("export SyncKeyMapsArgs");
    SyncKeyMapsOut::export_all_to(&out).expect("export SyncKeyMapsOut");
    PushKeyMapArgs::export_all_to(&out).expect("export PushKeyMapArgs");
    KeyMapSeedPushResult::export_all_to(&out).expect("export KeyMapSeedPushResult");
    RemoveKeyMapSeedArgs::export_all_to(&out).expect("export RemoveKeyMapSeedArgs");
    KeyMapSeedRemoveResult::export_all_to(&out).expect("export KeyMapSeedRemoveResult");
    PreviewDbtArgs::export_all_to(&out).expect("export PreviewDbtArgs");
    ExportArgs::export_all_to(&out).expect("export ExportArgs");
    dwh_pipeline::ExportResult::export_all_to(&out).expect("export ExportResult");
    PathArg::export_all_to(&out).expect("export PathArg");
    DbtCommandOutcome::export_all_to(&out).expect("export DbtCommandOutcome");
    ConnStrArgs::export_all_to(&out).expect("export ConnStrArgs");
    DescribeArgs::export_all_to(&out).expect("export DescribeArgs");
    ReferenceStatusesArgs::export_all_to(&out).expect("export ReferenceStatusesArgs");
    MakeReferenceArgs::export_all_to(&out).expect("export MakeReferenceArgs");
    RelinkReferenceArgs::export_all_to(&out).expect("export RelinkReferenceArgs");
    RefreshReferenceArgs::export_all_to(&out).expect("export RefreshReferenceArgs");
    ReferenceConsumersArgs::export_all_to(&out).expect("export ReferenceConsumersArgs");
    CopyReferencedArgs::export_all_to(&out).expect("export CopyReferencedArgs");
    SetLlmArgs::export_all_to(&out).expect("export SetLlmArgs");
    LlmPublicConfig::export_all_to(&out).expect("export LlmPublicConfig");
    LlmChatArgs::export_all_to(&out).expect("export LlmChatArgs");
    LlmChatResult::export_all_to(&out).expect("export LlmChatResult");
    SetAppSettingsArgs::export_all_to(&out).expect("export SetAppSettingsArgs");
    dwh_host::AppSettings::export_all_to(&out).expect("export AppSettings");
    GlobalConnectionsArgs::export_all_to(&out).expect("export GlobalConnectionsArgs");
    DemoArgs::export_all_to(&out).expect("export DemoArgs");
    dwh_engine::KeyMapMatchSource::export_all_to(&out).expect("export KeyMapMatchSource");
    dwh_engine::KeyMatchOptions::export_all_to(&out).expect("export KeyMatchOptions");
    dwh_pipeline::KeyMapSyncResult::export_all_to(&out).expect("export KeyMapSyncResult");

    // Typed registry responses that previously degraded to `JsonValue` / wrong catalog names.
    dwh_host::commands::matching::MatchingRunCacheEvictResult::export_all_to(&out)
        .expect("export MatchingRunCacheEvictResult");
    dwh_engine::KeyMapFuzzySuggest::export_all_to(&out).expect("export KeyMapFuzzySuggest");
    dwh_host::dbt_setup::DbtSetupStatus::export_all_to(&out).expect("export DbtSetupStatus");
    dwh_host::dbt_setup::DbtInstallScript::export_all_to(&out).expect("export DbtInstallScript");
    dwh_host::dbt_setup::DbtInstallResult::export_all_to(&out).expect("export DbtInstallResult");
    dwh_pipeline::PreviewDbtModel::export_all_to(&out).expect("export PreviewDbtModel");
    dwh_engine::PostgresObject::export_all_to(&out).expect("export PostgresObject");
    dwh_engine::PostgresColumn::export_all_to(&out).expect("export PostgresColumn");
    dwh_pipeline::ReferenceStatus::export_all_to(&out).expect("export ReferenceStatus");
    dwh_pipeline::CopiedObject::export_all_to(&out).expect("export CopiedObject");
    dwh_pipeline::ProjectReference::export_all_to(&out).expect("export ProjectReference");
    dwh_host::demo_help_labs::HelpLabCard::export_all_to(&out).expect("export HelpLabCard");
    dwh_pipeline::pg_import::MappingKeyDiagnosis::export_all_to(&out).expect("export MappingKeyDiagnosis");
    dwh_pipeline::pg_import::PgImportOutcome::export_all_to(&out).expect("export PgImportOutcome");
    dwh_pipeline::Workspace::export_all_to(&out).expect("export Workspace");
    dwh_pipeline::ConnectionDef::export_all_to(&out).expect("export ConnectionDef");
    dwh_pipeline::QueryEditArgs::export_all_to(&out).expect("export QueryEditArgs");
    dwh_pipeline::QueryEditResponse::export_all_to(&out).expect("export QueryEditResponse");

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
            if stem == "index" || stem == "commands" {
                return None;
            }
            let head = std::fs::read_to_string(&path).ok()?;
            head.contains("generated by [ts-rs]").then_some(stem)
        })
        .collect();
    names.sort();

    // Full wire fingerprint (command meta + transitive DTO bodies). Embed into the
    // Host binary via include_str!; also stamp HOST_API_FINGERPRINT in commands.ts.
    // Fail closed: incomplete/unreadable DTO graph → non-zero exit (no empty stand-ins).
    let fp = match dwh_host::compute_wire_fingerprint(&out) {
        Ok(fp) => fp,
        Err(e) => {
            eprintln!("error: wire fingerprint failed (incomplete contract graph): {e}");
            std::process::exit(1);
        }
    };
    let gen_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/generated");
    std::fs::create_dir_all(&gen_dir).expect("create generated/");
    std::fs::write(gen_dir.join("api_fingerprint.txt"), format!("{fp}\n"))
        .expect("write api_fingerprint.txt");
    eprintln!("api fingerprint → {fp}");

    // `commands.ts`: typed command map. Types without a generated ts-rs DTO degrade to
    // `UntypedArgs`/`JsonValue` and are listed in `UNTYPED_HOST_COMMAND_TYPES`.
    let generated: std::collections::HashSet<&str> = names.iter().map(String::as_str).collect();
    std::fs::write(
        out.join("commands.ts"),
        dwh_host::generate_commands_ts_with_fp(&|t| generated.contains(t), &fp),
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
