//! Typed Host command registry (ADR-0029 / ADR-0056).
//!
//! Each registration binds **name + Request + Response + handler + execution
//! metadata**. TypeScript names come from [`crate::ts_wire::TsWire`] on the Rust
//! types — a handler returning `MatchingCandidate` cannot be catalogued as
//! `MatchingRetrieveResult` without a compile error.
//!
//! The registry is the **only** dispatch table and the **only** command inventory:
//! [`HostState::dispatch`](crate::api::HostState) has no legacy `match` arms, and
//! `command_catalog` helpers derive metadata from [`REGISTRY`] (no second name table).

use crate::api::HostState;
use crate::error::RpcError;
use serde_json::Value;

/// Erased invoke entry used at runtime.
pub struct CommandRegistration {
    pub meta: crate::command_catalog::CommandMeta,
    pub invoke: fn(&HostState, Value) -> Result<Value, RpcError>,
}

/// Build a [`CommandRegistration`] with compile-time Request/Response checking.
///
/// Empty args arrive as JSON `null` from some clients — treated as `{}`.
///
/// Arguments: name, ExecClass, HeavyLane, mutates, DbAffinity, reader_inline, Req, Res, handler.
/// This is the **only** authoritative command declaration (ADR-0056).
#[macro_export]
macro_rules! register_cmd {
    (
        $invoke_fn:ident,
        $name:literal,
        $exec:expr,
        $lane:expr,
        $mutates:expr,
        $affinity:expr,
        $reader_inline:expr,
        $Req:ty,
        $Res:ty,
        $handler:expr
    ) => {{
        fn $invoke_fn(
            state: &$crate::api::HostState,
            args: serde_json::Value,
        ) -> Result<serde_json::Value, $crate::error::RpcError> {
            let args = if args.is_null() {
                serde_json::Value::Object(serde_json::Map::new())
            } else {
                args
            };
            let req: $Req = serde_json::from_value(args).map_err(|e| {
                $crate::error::RpcError::from($crate::error::HostError::validation(e.to_string()))
            })?;
            let handler: fn(
                &$crate::api::HostState,
                $Req,
            ) -> Result<$Res, $crate::error::RpcError> = $handler;
            let res: $Res = handler(state, req)?;
            serde_json::to_value(res).map_err(|e| $crate::error::RpcError::internal(e.to_string(), "serialize_response"))
        }
        $crate::command_registry::CommandRegistration {
            meta: $crate::command_catalog::CommandMeta {
                name: $name,
                exec: $exec,
                lane: $lane,
                mutates: $mutates,
                db_affinity: $affinity,
                reader_inline: $reader_inline,
                request_ts: <$Req as $crate::ts_wire::TsWire>::TS_NAME,
                response_ts: <$Res as $crate::ts_wire::TsWire>::TS_NAME,
            },
            invoke: $invoke_fn,
        }
    }};
}

pub fn lookup(name: &str) -> Option<&'static CommandRegistration> {
    REGISTRY.iter().find(|c| c.meta.name == name)
}

/// Transport tests and clients expect this exact lowercase wording.
pub fn unknown_command(cmd: &str) -> RpcError {
    RpcError::unsupported(format!("unknown command '{cmd}'"))
}

/// Typed dispatch when registered; `None` → unknown command.
pub fn try_dispatch(state: &HostState, cmd: &str, args: Value) -> Option<Result<Value, RpcError>> {
    lookup(cmd).map(|reg| (reg.invoke)(state, args))
}

pub fn dispatch(state: &HostState, cmd: &str, args: Value) -> Result<Value, RpcError> {
    try_dispatch(state, cmd, args).unwrap_or_else(|| Err(unknown_command(cmd)))
}

pub fn registrations() -> &'static [CommandRegistration] {
    REGISTRY
}

use crate::command_catalog::DbAffinity::{DbFree, DuckDb, ExternalIo};
use crate::command_catalog::ExecClass::{AsyncDetach, Heavy, Inline};
use crate::command_catalog::HeavyLane::{Analysis, Mutation, Preview};
use crate::handlers;
use crate::settings_io::AppSettings;
use crate::wire_dto::BlameKeyArgs;
use dwh_engine::BlameUnmatchedKeyResult;
use crate::wire_dto::ConnStrArgs;
use dwh_pipeline::ConnectionDef;
use dwh_pipeline::CopiedObject;
use crate::wire_dto::CopyReferencedArgs;
use dwh_engine::DatasetApprovedMappingPage;
use dwh_engine::DatasetMatchingComparison;
use dwh_engine::DatasetMatchingEstimate;
use dwh_engine::DatasetMatchingPage;
use dwh_engine::DatasetMatchingProgress;
use dwh_engine::MatchingPausedRestore;
use dwh_engine::{SemanticPrepareRequest,SemanticRunReceipt,SemanticCandidatesRequest,
    SemanticCandidate,SemanticCandidatePage,SemanticVerifyRequest,SemanticVerification,
    SemanticDecisionRequest,SemanticApprovedRow,SemanticRunArgs,SemanticLeftPageRequest,
    SemanticLeftPage,SemanticCheckpointRequest,SemanticCheckpointSummary};
use crate::commands::matching::{SemanticHostPrepareArgs,SemanticHostProgressArgs};
use dwh_engine::DatasetMatchingRun;
use dwh_engine::DatasetReviewRequest;
use dwh_engine::DatasetReviewStats;
use crate::wire_dto::DbtCommandOutcome;
use crate::dbt_setup::DbtInstallResult;
use crate::dbt_setup::DbtInstallScript;
use crate::dbt_setup::DbtSetupStatus;
use crate::wire_dto::DemoArgs;
use crate::wire_dto::DescribeArgs;
use crate::dto::EmptyArgs;
use crate::wire_dto::ExplainArgs;
use dwh_engine::ExplainJoinKeyResult;
use dwh_engine::ExplainJoinRowsResult;
use crate::wire_dto::ExplainKeyArgs;
use crate::wire_dto::ExportArgs;
use dwh_pipeline::ExportResult;
use crate::wire_dto::GlobalConnectionsArgs;
use crate::dto::GraphProjectArgs;
use dwh_pipeline::graph_authoring::GraphProjection;
use crate::demo_help_labs::HelpLabCard;
use crate::dto::HostApiInfo;
use crate::wire_dto::{JoinDiagArgs, JoinKeyPageArgs};
use dwh_engine::JoinKeyPage;
use dwh_engine::JoinDiagnostics;
use dwh_engine::KeyMapFuzzySuggest;
use crate::wire_dto::JoinKeyFuzzySuggestResult;
use dwh_engine::JoinKeyNearMiss;
use dwh_engine::JoinPrepareProgress;
use dwh_engine::JoinPrepareResult;
use dwh_engine::JoinPrepareStatus;
use crate::wire_dto::KeyMapFuzzyArgs;
use dwh_engine::KeyMapReadResult;
use crate::wire_dto::KeyMapSeedPushResult;
use crate::wire_dto::KeyMapSeedRemoveResult;
use crate::commands::keymap::KeyMapWhArgs;
use dwh_engine::KeyMapWriteResult;
use crate::wire_dto::LlmChatArgs;
use crate::wire_dto::LlmChatResult;
use crate::wire_dto::LlmPublicConfig;
use crate::commands::project::LoadProjectArgs;
use crate::wire_dto::MakeReferenceArgs;
use crate::commands::mapping::MappingApplyArgs;
use crate::commands::mapping::MappingApplyResponse;
use crate::commands::mapping::MappingCheckGateArgs;
use crate::commands::mapping::MappingCheckGateResponse;
use crate::commands::mapping::MappingCreateArgs;
use crate::commands::mapping::MappingCreateResponse;
use dwh_pipeline::pg_import::MappingKeyDiagnosis;
use crate::commands::mapping::MappingTuplePlanArgs;
use crate::commands::mapping::MappingTuplePlanResponse;
use crate::commands::matching::MatchingAcquireJoinArgs;
use crate::commands::matching::MatchingAuthorizeBasicSaveArgs;
use crate::commands::matching::MatchingAuthorizeJoinSaveArgs;
use crate::commands::matching::MatchingAuthorizeJoinSaveResult;
use crate::commands::matching::MatchingAutoEligibleArgs;
use crate::commands::matching::MatchingAutoEligibleResult;
use crate::commands::matching::MatchingBasicAutoEligibleArgs;
use dwh_engine::MatchingCandidate;
use crate::commands::matching::MatchingCapsDto;
use dwh_engine::MatchingCheckpoint;
use crate::wire_dto::MatchingDatasetArgs;
use crate::commands::matching::MatchingDatasetPageArgs;
use crate::wire_dto::MatchingDatasetReleased;
use crate::commands::matching::MatchingDraftAcceptArgs;
use crate::commands::matching::MatchingDraftAcceptResult;
use crate::commands::matching::MatchingJoinLookupResult;
use crate::commands::matching::MatchingJoinSnapshot;
use crate::wire_dto::MatchingJoinTuplesVerified;
use crate::commands::matching::MatchingJoinVerified;
use crate::commands::matching::MatchingLlmIntakeArgs;
use crate::commands::matching::MatchingPlanCommitArgs;
use crate::commands::matching::MatchingPlanCommitResult;
use crate::commands::matching::MatchingProgressArgs;
use crate::commands::matching::MatchingProgressListArgs;
use dwh_engine::MatchingProgressSummary;
use dwh_engine::MatchingPublicationHistoryRow;
use dwh_engine::MatchingPublicationReceipt;
use crate::commands::matching::MatchingPublishSourceArgs;
use crate::commands::matching::MatchingRegisterRunCandidatesArgs;
use crate::commands::matching::MatchingRegisterRunCandidatesResult;
use dwh_engine::MatchingRetrieveRequest;
use dwh_engine::MatchingRetrieveResult;
use crate::commands::matching::MatchingRunCacheEvictArgs;
use crate::commands::matching::MatchingRunCacheEvictResult;
use crate::wire_dto::PathArg;
use crate::commands::pg_import::PgImportCommitArgs;
use crate::commands::pg_import::PgImportDiagnoseArgs;
use crate::commands::pg_import::PgImportFingerprintArgs;
use crate::commands::pg_import::PgImportFingerprintResult;
use dwh_pipeline::pg_import::PgImportOutcome;
use crate::commands::pg_import::PgImportScanArgs;
use crate::commands::pg_import::PgImportScanHit;
use dwh_engine::PostgresColumn;
use dwh_engine::PostgresObject;
use crate::wire_dto::PrepSideArgs;
use crate::wire_dto::PreviewArgs;
use crate::wire_dto::PreviewDbtArgs;
use dwh_pipeline::PreviewDbtModel;
use dwh_engine::PreviewResult;
use crate::commands::project::ProjectContext;
use dwh_pipeline::ProjectReference;
use crate::wire_dto::PushKeyMapArgs;
use dwh_pipeline::QueryEditArgs;
use dwh_pipeline::QueryEditResponse;
use crate::wire_dto::ReferenceConsumersArgs;
use dwh_pipeline::ReferenceStatus;
use crate::wire_dto::ReferenceStatusesArgs;
use crate::wire_dto::RefreshReferenceArgs;
use crate::wire_dto::RelinkReferenceArgs;
use crate::wire_dto::RemoveKeyMapSeedArgs;
use crate::commands::project::SaveProjectArgs;
use crate::wire_dto::SetAppSettingsArgs;
use crate::wire_dto::SetLlmArgs;
use crate::wire_dto::SyncKeyMapsArgs;
use crate::wire_dto::SyncKeyMapsOut;
use dwh_pipeline::Workspace;

// TypeScript names: identical to the Rust identifier (ts-rs default) — rename breaks the build.
crate::ts_wire_idents!(
    AppSettings,
    BlameKeyArgs,
    BlameUnmatchedKeyResult,
    ConnStrArgs,
    ConnectionDef,
    CopiedObject,
    CopyReferencedArgs,
    DatasetApprovedMappingPage,
    DatasetMatchingComparison,
    DatasetMatchingEstimate,
    DatasetMatchingPage,
    DatasetMatchingRun,
    DatasetMatchingProgress,
    MatchingPausedRestore,
    SemanticHostPrepareArgs,SemanticHostProgressArgs,SemanticPrepareRequest,SemanticRunReceipt,
    SemanticCandidatesRequest,SemanticCandidate,SemanticCandidatePage,SemanticVerifyRequest,
    SemanticVerification,SemanticDecisionRequest,SemanticApprovedRow,SemanticRunArgs,
    SemanticLeftPageRequest,SemanticLeftPage,SemanticCheckpointRequest,SemanticCheckpointSummary,
    DatasetReviewRequest,
    DatasetReviewStats,
    DbtCommandOutcome,
    DbtInstallResult,
    DbtInstallScript,
    DbtSetupStatus,
    DemoArgs,
    DescribeArgs,
    EmptyArgs,
    ExplainArgs,
    ExplainJoinKeyResult,
    ExplainJoinRowsResult,
    ExplainKeyArgs,
    ExportArgs,
    ExportResult,
    GlobalConnectionsArgs,
    GraphProjectArgs,
    GraphProjection,
    HelpLabCard,
    HostApiInfo,
    JoinDiagArgs,
    JoinDiagnostics,
    JoinKeyPageArgs,
    JoinKeyPage,
    KeyMapFuzzySuggest,
    JoinKeyFuzzySuggestResult,
    JoinKeyNearMiss,
    JoinPrepareProgress,
    JoinPrepareResult,
    JoinPrepareStatus,
    KeyMapFuzzyArgs,
    KeyMapReadResult,
    KeyMapSeedPushResult,
    KeyMapSeedRemoveResult,
    KeyMapWhArgs,
    KeyMapWriteResult,
    LlmChatArgs,
    LlmChatResult,
    LlmPublicConfig,
    LoadProjectArgs,
    MakeReferenceArgs,
    MappingApplyArgs,
    MappingApplyResponse,
    MappingCheckGateArgs,
    MappingCheckGateResponse,
    MappingCreateArgs,
    MappingCreateResponse,
    MappingKeyDiagnosis,
    MappingTuplePlanArgs,
    MappingTuplePlanResponse,
    MatchingAcquireJoinArgs,
    MatchingAuthorizeBasicSaveArgs,
    MatchingAuthorizeJoinSaveArgs,
    MatchingAuthorizeJoinSaveResult,
    MatchingAutoEligibleArgs,
    MatchingAutoEligibleResult,
    MatchingBasicAutoEligibleArgs,
    MatchingCandidate,
    MatchingCapsDto,
    MatchingCheckpoint,
    MatchingDatasetArgs,
    MatchingDatasetPageArgs,
    MatchingDatasetReleased,
    MatchingDraftAcceptArgs,
    MatchingDraftAcceptResult,
    MatchingJoinLookupResult,
    MatchingJoinSnapshot,
    MatchingJoinTuplesVerified,
    MatchingJoinVerified,
    MatchingLlmIntakeArgs,
    MatchingPlanCommitArgs,
    MatchingPlanCommitResult,
    MatchingProgressArgs,
    MatchingProgressListArgs,
    MatchingProgressSummary,
    MatchingPublicationHistoryRow,
    MatchingPublicationReceipt,
    MatchingPublishSourceArgs,
    MatchingRegisterRunCandidatesArgs,
    MatchingRegisterRunCandidatesResult,
    MatchingRetrieveRequest,
    MatchingRetrieveResult,
    MatchingRunCacheEvictArgs,
    MatchingRunCacheEvictResult,
    PathArg,
    PgImportCommitArgs,
    PgImportDiagnoseArgs,
    PgImportFingerprintArgs,
    PgImportFingerprintResult,
    PgImportOutcome,
    PgImportScanArgs,
    PgImportScanHit,
    PostgresColumn,
    PostgresObject,
    PrepSideArgs,
    PreviewArgs,
    PreviewDbtArgs,
    PreviewDbtModel,
    PreviewResult,
    ProjectContext,
    ProjectReference,
    PushKeyMapArgs,
    QueryEditArgs,
    QueryEditResponse,
    ReferenceConsumersArgs,
    ReferenceStatus,
    ReferenceStatusesArgs,
    RefreshReferenceArgs,
    RelinkReferenceArgs,
    RemoveKeyMapSeedArgs,
    SaveProjectArgs,
    SetAppSettingsArgs,
    SetLlmArgs,
    SyncKeyMapsArgs,
    SyncKeyMapsOut,
    Workspace,
);

crate::ts_wire!(Vec<ConnectionDef>, "ConnectionDef[]");
crate::ts_wire!(Vec<HelpLabCard>, "HelpLabCard[]");
crate::ts_wire!(Vec<SemanticApprovedRow>, "SemanticApprovedRow[]");
crate::ts_wire!(Vec<SemanticCheckpointSummary>, "SemanticCheckpointSummary[]");
crate::ts_wire!(Vec<MatchingProgressSummary>, "MatchingProgressSummary[]");
crate::ts_wire!(Vec<MatchingPublicationHistoryRow>, "MatchingPublicationHistoryRow[]");
crate::ts_wire!(Vec<PgImportScanHit>, "PgImportScanHit[]");
crate::ts_wire!(Vec<PostgresColumn>, "PostgresColumn[]");
crate::ts_wire!(Vec<PostgresObject>, "PostgresObject[]");
crate::ts_wire!(Vec<ReferenceStatus>, "ReferenceStatus[]");
crate::ts_wire!(Vec<String>, "string[]");

/// Typed command inventory — single authoritative declaration (ADR-0056).
pub static REGISTRY: &[CommandRegistration] = &[
    register_cmd!(inv_graph_project, "graph_project", Inline, None, false, DbFree, false, GraphProjectArgs, GraphProjection, handlers::graph_project),
    register_cmd!(inv_join_prepare_progress, "join_prepare_progress", Inline, None, false, DbFree, true, EmptyArgs, JoinPrepareProgress, handlers::join_prepare_progress),
    register_cmd!(inv_join_prepare_status, "join_prepare_status", AsyncDetach, None, false, DbFree, false, JoinDiagArgs, JoinPrepareStatus, handlers::join_prepare_status),
    register_cmd!(inv_cancel_running_query, "cancel_running_query", Inline, None, false, DbFree, true, EmptyArgs, bool, handlers::cancel_running_query),
    register_cmd!(inv_get_llm_config, "get_llm_config", Inline, None, false, DbFree, false, EmptyArgs, LlmPublicConfig, handlers::get_llm_config),
    register_cmd!(inv_set_llm_config, "set_llm_config", Inline, None, true, DbFree, false, SetLlmArgs, LlmPublicConfig, handlers::set_llm_config),
    register_cmd!(inv_llm_chat, "llm_chat", AsyncDetach, None, false, ExternalIo, false, LlmChatArgs, LlmChatResult, handlers::llm_chat),
    register_cmd!(inv_matching_caps, "matching_caps", Inline, None, false, DbFree, false, EmptyArgs, MatchingCapsDto, handlers::matching_caps),
    register_cmd!(inv_matching_retrieve, "matching_retrieve", Inline, None, false, DbFree, false, MatchingRetrieveRequest, MatchingRetrieveResult, handlers::matching_retrieve),
    register_cmd!(inv_matching_validate_llm_intake, "matching_validate_llm_intake", Inline, None, false, DbFree, false, MatchingLlmIntakeArgs, MatchingCandidate, handlers::matching_validate_llm_intake),
    register_cmd!(inv_matching_accept_draft, "matching_accept_draft", Inline, None, false, DbFree, false, MatchingDraftAcceptArgs, MatchingDraftAcceptResult, handlers::matching_accept_draft),
    register_cmd!(inv_matching_plan_commit, "matching_plan_commit", Inline, None, true, DbFree, false, MatchingPlanCommitArgs, MatchingPlanCommitResult, handlers::matching_plan_commit),
    register_cmd!(inv_matching_authorize_join_save, "matching_authorize_join_save", Inline, None, false, DbFree, false, MatchingAuthorizeJoinSaveArgs, MatchingAuthorizeJoinSaveResult, handlers::matching_authorize_join_save),
    register_cmd!(inv_matching_authorize_basic_save, "matching_authorize_basic_save", Inline, None, false, DbFree, false, MatchingAuthorizeBasicSaveArgs, MatchingAuthorizeJoinSaveResult, handlers::matching_authorize_basic_save),
    register_cmd!(inv_matching_auto_eligible, "matching_auto_eligible", Inline, None, false, DbFree, false, MatchingAutoEligibleArgs, MatchingAutoEligibleResult, handlers::matching_auto_eligible),
    register_cmd!(inv_matching_basic_auto_eligible, "matching_basic_auto_eligible", Inline, None, false, DbFree, false, MatchingBasicAutoEligibleArgs, MatchingAutoEligibleResult, handlers::matching_basic_auto_eligible),
    register_cmd!(inv_matching_run_cache_evict, "matching_run_cache_evict", Inline, None, true, DbFree, false, MatchingRunCacheEvictArgs, MatchingRunCacheEvictResult, handlers::matching_run_cache_evict),
    register_cmd!(inv_matching_register_run_candidates, "matching_register_run_candidates", Inline, None, true, DbFree, false, MatchingRegisterRunCandidatesArgs, MatchingRegisterRunCandidatesResult, handlers::matching_register_run_candidates),
    register_cmd!(inv_preview_workspace, "preview_workspace", Heavy, Some(Preview), false, DuckDb, false, PreviewArgs, PreviewResult, handlers::preview_workspace),
    register_cmd!(inv_preview_pipeline, "preview_pipeline", Heavy, Some(Preview), false, DuckDb, false, PreviewArgs, PreviewResult, handlers::preview_pipeline),
    register_cmd!(inv_describe_workspace, "describe_workspace", Heavy, Some(Preview), false, DuckDb, false, PreviewArgs, PreviewResult, handlers::describe_workspace),
    register_cmd!(inv_join_diagnostics, "join_diagnostics", Heavy, Some(Analysis), false, DuckDb, false, JoinDiagArgs, JoinDiagnostics, handlers::join_diagnostics),
    register_cmd!(inv_join_key_page, "join_key_page", Heavy, Some(Analysis), false, DuckDb, false, JoinKeyPageArgs, JoinKeyPage, handlers::join_key_page),
    register_cmd!(inv_join_key_near_miss, "join_key_near_miss", Heavy, Some(Analysis), false, DuckDb, false, JoinDiagArgs, JoinKeyNearMiss, handlers::join_key_near_miss),
    register_cmd!(inv_explain_join_key, "explain_join_key", Heavy, Some(Analysis), false, DuckDb, false, ExplainKeyArgs, ExplainJoinKeyResult, handlers::explain_join_key),
    register_cmd!(inv_explain_join_rows, "explain_join_rows", Heavy, Some(Analysis), false, DuckDb, false, ExplainArgs, ExplainJoinRowsResult, handlers::explain_join_rows),
    register_cmd!(inv_blame_unmatched_key, "blame_unmatched_key", Heavy, Some(Analysis), false, DuckDb, false, BlameKeyArgs, BlameUnmatchedKeyResult, handlers::blame_unmatched_key),
    register_cmd!(inv_join_key_fuzzy_suggest, "join_key_fuzzy_suggest", Heavy, Some(Analysis), false, DuckDb, false, JoinDiagArgs, JoinKeyFuzzySuggestResult, handlers::join_key_fuzzy_suggest),
    register_cmd!(inv_key_map_fuzzy_suggest, "key_map_fuzzy_suggest", AsyncDetach, None, false, DuckDb, false, KeyMapFuzzyArgs, KeyMapFuzzySuggest, handlers::key_map_fuzzy_suggest),
    register_cmd!(inv_matching_verify_join_tuples, "matching_verify_join_tuples", Heavy, Some(Analysis), false, DuckDb, false, JoinDiagArgs, MatchingJoinTuplesVerified, handlers::matching_verify_join_tuples),
    register_cmd!(inv_matching_lookup_join_candidates, "matching_lookup_join_candidates", Heavy, Some(Analysis), false, DuckDb, false, MatchingAcquireJoinArgs, MatchingJoinLookupResult, handlers::matching_lookup_join_candidates),
    register_cmd!(inv_matching_acquire_join, "matching_acquire_join", Heavy, Some(Analysis), false, DuckDb, false, MatchingAcquireJoinArgs, MatchingJoinSnapshot, handlers::matching_acquire_join),
    register_cmd!(inv_matching_verify_join_candidates, "matching_verify_join_candidates", Heavy, Some(Analysis), false, DuckDb, false, MatchingAcquireJoinArgs, MatchingJoinVerified, handlers::matching_verify_join_candidates),
    register_cmd!(inv_matching_semantic_prepare, "matching_semantic_prepare", Heavy, Some(Analysis), false, DuckDb, false, SemanticHostPrepareArgs, SemanticRunReceipt, handlers::matching_semantic_prepare),
    register_cmd!(inv_matching_semantic_candidates, "matching_semantic_candidates", Heavy, Some(Analysis), false, DuckDb, false, SemanticCandidatesRequest, SemanticCandidatePage, handlers::matching_semantic_candidates),
    register_cmd!(inv_matching_semantic_verify, "matching_semantic_verify", Heavy, Some(Analysis), false, DuckDb, false, SemanticVerifyRequest, SemanticVerification, handlers::matching_semantic_verify),
    register_cmd!(inv_matching_semantic_decide, "matching_semantic_decide", Heavy, Some(Mutation), true, DuckDb, false, SemanticDecisionRequest, bool, handlers::matching_semantic_decide),
    register_cmd!(inv_matching_semantic_left_page, "matching_semantic_left_page", Heavy, Some(Analysis), false, DuckDb, false, SemanticLeftPageRequest, SemanticLeftPage, handlers::matching_semantic_left_page),
    register_cmd!(inv_matching_semantic_approved, "matching_semantic_approved", Heavy, Some(Analysis), false, DuckDb, false, SemanticRunArgs, Vec<SemanticApprovedRow>, handlers::matching_semantic_approved),
    register_cmd!(inv_matching_semantic_finalize, "matching_semantic_finalize", Heavy, Some(Mutation), true, DuckDb, false, SemanticRunArgs, DatasetMatchingRun, handlers::matching_semantic_finalize),
    register_cmd!(inv_matching_semantic_drop, "matching_semantic_drop", Heavy, Some(Mutation), true, DuckDb, false, SemanticRunArgs, bool, handlers::matching_semantic_drop),
    register_cmd!(inv_matching_semantic_checkpoint, "matching_semantic_checkpoint", Heavy, Some(Mutation), true, DuckDb, false, SemanticHostProgressArgs, String, handlers::matching_semantic_checkpoint),
    register_cmd!(inv_matching_semantic_restore, "matching_semantic_restore", Heavy, Some(Mutation), true, DuckDb, false, SemanticHostProgressArgs, SemanticRunReceipt, handlers::matching_semantic_restore),
    register_cmd!(inv_matching_semantic_discard_checkpoint, "matching_semantic_discard_checkpoint", Heavy, Some(Mutation), true, DuckDb, false, SemanticHostProgressArgs, bool, handlers::matching_semantic_discard_checkpoint),
    register_cmd!(inv_matching_semantic_list_checkpoints, "matching_semantic_list_checkpoints", Heavy, Some(Analysis), false, DuckDb, false, MatchingProgressListArgs, Vec<SemanticCheckpointSummary>, handlers::matching_semantic_list_checkpoints),
    register_cmd!(inv_matching_dataset_estimate, "matching_dataset_estimate", Heavy, Some(Analysis), false, DuckDb, false, MatchingDatasetArgs, DatasetMatchingEstimate, handlers::matching_dataset_estimate),
    register_cmd!(inv_matching_dataset_evaluate, "matching_dataset_evaluate", Heavy, Some(Analysis), false, DuckDb, false, MatchingDatasetArgs, DatasetMatchingRun, handlers::matching_dataset_evaluate),
    register_cmd!(inv_matching_dataset_start, "matching_dataset_start", Heavy, Some(Analysis), false, DuckDb, false, MatchingDatasetArgs, DatasetMatchingProgress, handlers::matching_dataset_start),
    register_cmd!(inv_matching_dataset_advance, "matching_dataset_advance", Heavy, Some(Analysis), false, DuckDb, false, MatchingDatasetPageArgs, DatasetMatchingProgress, handlers::matching_dataset_advance),
    register_cmd!(inv_matching_dataset_page, "matching_dataset_page", Heavy, Some(Analysis), false, DuckDb, false, MatchingDatasetPageArgs, DatasetMatchingPage, handlers::matching_dataset_page),
    register_cmd!(inv_matching_dataset_candidates, "matching_dataset_candidates", Heavy, Some(Analysis), false, DuckDb, false, MatchingDatasetPageArgs, DatasetMatchingPage, handlers::matching_dataset_candidates),
    register_cmd!(inv_matching_dataset_drop, "matching_dataset_drop", Heavy, Some(Mutation), true, DuckDb, false, MatchingDatasetPageArgs, MatchingDatasetReleased, handlers::matching_dataset_drop),
    register_cmd!(inv_matching_dataset_decide, "matching_dataset_decide", Heavy, Some(Mutation), true, DuckDb, false, DatasetReviewRequest, DatasetReviewStats, handlers::matching_dataset_decide),
    register_cmd!(inv_matching_dataset_confirm_clear, "matching_dataset_confirm_clear", Heavy, Some(Mutation), true, DuckDb, false, MatchingDatasetPageArgs, DatasetReviewStats, handlers::matching_dataset_confirm_clear),
    register_cmd!(inv_matching_dataset_review_stats, "matching_dataset_review_stats", Heavy, Some(Analysis), false, DuckDb, false, MatchingDatasetPageArgs, DatasetReviewStats, handlers::matching_dataset_review_stats),
    register_cmd!(inv_matching_dataset_approved_page, "matching_dataset_approved_page", Heavy, Some(Analysis), false, DuckDb, false, MatchingDatasetPageArgs, DatasetApprovedMappingPage, handlers::matching_dataset_approved_page),
    register_cmd!(inv_matching_dataset_compare, "matching_dataset_compare", Heavy, Some(Analysis), false, DuckDb, false, MatchingDatasetPageArgs, DatasetMatchingComparison, handlers::matching_dataset_compare),
    register_cmd!(inv_matching_progress_save, "matching_progress_save", Heavy, Some(Mutation), true, DuckDb, false, MatchingProgressArgs, MatchingCheckpoint, handlers::matching_progress_save),
    register_cmd!(inv_matching_progress_pause, "matching_progress_pause", Heavy, Some(Mutation), true, DuckDb, false, MatchingProgressArgs, String, handlers::matching_progress_pause),
    register_cmd!(inv_matching_progress_discard, "matching_progress_discard", Heavy, Some(Mutation), true, DuckDb, false, MatchingProgressArgs, bool, handlers::matching_progress_discard),
    register_cmd!(inv_matching_progress_resume_paused, "matching_progress_resume_paused", Heavy, Some(Mutation), false, DuckDb, false, MatchingProgressArgs, MatchingPausedRestore, handlers::matching_progress_resume_paused),
    register_cmd!(inv_matching_progress_restore, "matching_progress_restore", Heavy, Some(Mutation), false, DuckDb, false, MatchingProgressArgs, MatchingCheckpoint, handlers::matching_progress_restore),
    register_cmd!(inv_matching_progress_list, "matching_progress_list", Heavy, Some(Analysis), false, DuckDb, false, MatchingProgressListArgs, Vec<MatchingProgressSummary>, handlers::matching_progress_list),
    register_cmd!(inv_matching_dataset_publish_source, "matching_dataset_publish_source", Heavy, Some(Mutation), true, DuckDb, false, MatchingPublishSourceArgs, MatchingPublicationReceipt, handlers::matching_dataset_publish_source),
    register_cmd!(inv_matching_dataset_publication_history, "matching_dataset_publication_history", Heavy, Some(Analysis), false, DuckDb, false, MatchingDatasetPageArgs, Vec<MatchingPublicationHistoryRow>, handlers::matching_dataset_publication_history),
    register_cmd!(inv_prepare_join_inputs, "prepare_join_inputs", Heavy, Some(Analysis), false, DuckDb, false, JoinDiagArgs, JoinPrepareResult, handlers::prepare_join_inputs),
    register_cmd!(inv_preview_prepared_join_side, "preview_prepared_join_side", Heavy, Some(Analysis), false, DuckDb, false, PrepSideArgs, PreviewResult, handlers::preview_prepared_join_side),
    register_cmd!(inv_clear_join_prepare, "clear_join_prepare", Inline, None, false, DuckDb, false, EmptyArgs, bool, handlers::clear_join_prepare),
    register_cmd!(inv_install_dbt_venv, "install_dbt_venv", Heavy, Some(Analysis), true, DuckDb, false, EmptyArgs, DbtInstallResult, handlers::install_dbt_venv),
    register_cmd!(inv_read_key_map, "read_key_map", Heavy, Some(Mutation), false, DuckDb, false, KeyMapWhArgs, KeyMapReadResult, handlers::read_key_map),
    register_cmd!(inv_write_key_map, "write_key_map", Heavy, Some(Mutation), true, DuckDb, false, KeyMapWhArgs, KeyMapWriteResult, handlers::write_key_map),
    register_cmd!(inv_sync_key_maps_from_export, "sync_key_maps_from_export", Inline, None, true, DuckDb, false, SyncKeyMapsArgs, SyncKeyMapsOut, handlers::sync_key_maps_from_export_cmd),
    register_cmd!(inv_push_key_map_to_export, "push_key_map_to_export", Inline, None, true, DuckDb, false, PushKeyMapArgs, KeyMapSeedPushResult, handlers::push_key_map_to_export_cmd),
    register_cmd!(inv_remove_key_map_from_export, "remove_key_map_from_export", Inline, None, true, DuckDb, false, RemoveKeyMapSeedArgs, KeyMapSeedRemoveResult, handlers::remove_key_map_from_export_cmd),
    register_cmd!(inv_preview_dbt_model, "preview_dbt_model", Inline, None, false, DuckDb, false, PreviewDbtArgs, PreviewDbtModel, handlers::preview_dbt_model),
    register_cmd!(inv_export_dbt, "export_dbt", Inline, None, true, DuckDb, false, ExportArgs, ExportResult, handlers::export_dbt),
    register_cmd!(inv_parse_export, "parse_export", Inline, None, false, DuckDb, false, PathArg, DbtCommandOutcome, handlers::parse_export),
    register_cmd!(inv_build_export, "build_export", Inline, None, true, DuckDb, false, PathArg, DbtCommandOutcome, handlers::build_export),
    register_cmd!(inv_list_export_tree, "list_export_tree", Inline, None, false, DuckDb, false, PathArg, Vec<String>, handlers::list_export_tree),
    register_cmd!(inv_list_postgres_objects, "list_postgres_objects", Inline, None, false, DuckDb, false, ConnStrArgs, Vec<PostgresObject>, handlers::list_postgres_objects),
    register_cmd!(inv_pg_import_fingerprint, "pg_import_fingerprint", Inline, None, false, DuckDb, false, PgImportFingerprintArgs, PgImportFingerprintResult, handlers::pg_import_fingerprint),
    register_cmd!(inv_scan_postgres_import, "scan_postgres_import", Inline, None, false, DuckDb, false, PgImportScanArgs, Vec<PgImportScanHit>, handlers::scan_postgres_import),
    register_cmd!(inv_diagnose_postgres_mapping, "diagnose_postgres_mapping", Inline, None, false, DuckDb, false, PgImportDiagnoseArgs, MappingKeyDiagnosis, handlers::diagnose_postgres_mapping),
    register_cmd!(inv_commit_pg_import, "commit_pg_import", Inline, None, true, DuckDb, false, PgImportCommitArgs, PgImportOutcome, handlers::commit_pg_import),
    register_cmd!(inv_describe_postgres_object, "describe_postgres_object", Inline, None, false, DuckDb, false, DescribeArgs, Vec<PostgresColumn>, handlers::describe_postgres_object),
    register_cmd!(inv_test_postgres_connection, "test_postgres_connection", Inline, None, false, DuckDb, false, ConnStrArgs, (), handlers::test_postgres_connection),
    register_cmd!(inv_reference_statuses, "reference_statuses", Inline, None, false, DuckDb, false, ReferenceStatusesArgs, Vec<ReferenceStatus>, handlers::reference_statuses_cmd),
    register_cmd!(inv_make_project_reference, "make_project_reference", Inline, None, false, DuckDb, false, MakeReferenceArgs, ProjectReference, handlers::make_project_reference_cmd),
    register_cmd!(inv_relink_reference, "relink_reference", Inline, None, false, DuckDb, false, RelinkReferenceArgs, ProjectReference, handlers::relink_reference_cmd),
    register_cmd!(inv_refresh_reference, "refresh_reference", Inline, None, false, DuckDb, false, RefreshReferenceArgs, ProjectReference, handlers::refresh_reference_cmd),
    register_cmd!(inv_reference_consumers, "reference_consumers", Inline, None, false, DuckDb, false, ReferenceConsumersArgs, Vec<String>, handlers::reference_consumers_cmd),
    register_cmd!(inv_copy_referenced_object, "copy_referenced_object", Inline, None, true, DuckDb, false, CopyReferencedArgs, CopiedObject, handlers::copy_referenced_object_cmd),
    register_cmd!(inv_save_project_tool, "save_project_tool", Inline, None, true, DuckDb, false, SaveProjectArgs, ProjectContext, handlers::save_project_tool),
    register_cmd!(inv_save_project, "save_project", Inline, None, true, DuckDb, false, SaveProjectArgs, ProjectContext, handlers::save_project),
    register_cmd!(inv_load_project, "load_project", Inline, None, false, DuckDb, false, LoadProjectArgs, ProjectContext, handlers::load_project),
    register_cmd!(inv_get_last_project_path, "get_last_project_path", Inline, None, false, DuckDb, false, EmptyArgs, Option<String>, handlers::get_last_project_path),
    register_cmd!(inv_get_app_settings, "get_app_settings", Inline, None, false, DuckDb, false, EmptyArgs, AppSettings, handlers::get_app_settings),
    register_cmd!(inv_set_app_settings, "set_app_settings", Inline, None, true, DuckDb, false, SetAppSettingsArgs, (), handlers::set_app_settings),
    register_cmd!(inv_dbt_setup_status, "dbt_setup_status", Inline, None, false, DuckDb, false, EmptyArgs, DbtSetupStatus, handlers::dbt_setup_status),
    register_cmd!(inv_dbt_install_script, "dbt_install_script", Inline, None, false, DuckDb, false, EmptyArgs, DbtInstallScript, handlers::dbt_install_script),
    register_cmd!(inv_get_global_connections, "get_global_connections", Inline, None, false, DuckDb, false, EmptyArgs, Vec<ConnectionDef>, handlers::get_global_connections),
    register_cmd!(inv_set_global_connections, "set_global_connections", Inline, None, true, DuckDb, false, GlobalConnectionsArgs, (), handlers::set_global_connections),
    register_cmd!(inv_load_demo_workspace, "load_demo_workspace", Inline, None, false, DuckDb, false, DemoArgs, Workspace, handlers::load_demo_workspace),
    register_cmd!(inv_load_sample_workspace, "load_sample_workspace", Inline, None, false, DuckDb, false, EmptyArgs, Workspace, handlers::load_sample_workspace),
    register_cmd!(inv_list_help_labs, "list_help_labs", Inline, None, false, DuckDb, false, EmptyArgs, Vec<HelpLabCard>, handlers::list_help_labs),
    register_cmd!(inv_query_edit, "query_edit", Inline, None, true, DbFree, false, QueryEditArgs, QueryEditResponse, handlers::query_edit),
    register_cmd!(inv_mapping_tuple_plan, "mapping_tuple_plan", Inline, None, false, DbFree, false, MappingTuplePlanArgs, MappingTuplePlanResponse, handlers::mapping_tuple_plan),
    register_cmd!(inv_mapping_apply_plan, "mapping_apply_plan", Inline, None, true, DbFree, false, MappingApplyArgs, MappingApplyResponse, handlers::mapping_apply_plan),
    register_cmd!(inv_mapping_create_plan, "mapping_create_plan", Inline, None, true, DbFree, false, MappingCreateArgs, MappingCreateResponse, handlers::mapping_create_plan),
    register_cmd!(inv_mapping_check_gate, "mapping_check_gate", Inline, None, true, DbFree, false, MappingCheckGateArgs, MappingCheckGateResponse, handlers::mapping_check_gate),
    register_cmd!(inv_host_api_info, "host_api_info", Inline, None, false, DbFree, false, EmptyArgs, HostApiInfo, handlers::host_api_info),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_catalog::{self, DbAffinity};
    use crate::ts_wire::TsWire;

    #[test]
    fn registry_names_unique() {
        let mut names: Vec<&str> = REGISTRY.iter().map(|c| c.meta.name).collect();
        let before = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(before, names.len());
        assert_eq!(command_catalog::commands().count(), REGISTRY.len());
    }

    #[test]
    fn every_registration_has_explicit_execution_policy() {
        for reg in REGISTRY {
            let m = &reg.meta;
            if m.reader_inline {
                assert!(
                    m.is_db_free(),
                    "{} reader_inline requires non-DuckDb affinity",
                    m.name
                );
                assert!(
                    !m.is_async_detach(),
                    "{} reader_inline must not async-detach",
                    m.name
                );
            }
            if m.is_heavy() {
                assert!(
                    matches!(m.db_affinity, DbAffinity::DuckDb),
                    "{} heavy must use DuckDb affinity",
                    m.name
                );
            }
        }
        assert_eq!(
            lookup("llm_chat").unwrap().meta.db_affinity,
            DbAffinity::ExternalIo
        );
        assert!(lookup("cancel_running_query").unwrap().meta.reader_inline);
    }

    #[test]
    fn semantic_matching_host_contract_is_typed() {
        let result=|cmd:&str| lookup(cmd).unwrap().meta.response_ts;
        assert_eq!(result("matching_semantic_prepare"),"SemanticRunReceipt");
        assert_eq!(result("matching_semantic_candidates"),"SemanticCandidatePage");
        assert_eq!(result("matching_semantic_verify"),"SemanticVerification");
        assert_eq!(result("matching_semantic_finalize"),"DatasetMatchingRun");
    }
    #[test]
    fn llm_intake_response_bound_to_matching_candidate() {
        assert_eq!(
            lookup("matching_validate_llm_intake").unwrap().meta.response_ts,
            MatchingCandidate::TS_NAME
        );
        assert_ne!(MatchingCandidate::TS_NAME, "MatchingRetrieveResult");
    }

    #[test]
    fn catalog_wire_fixes_match_actual_handler_types() {
        let r = |n: &str| lookup(n).unwrap().meta.response_ts;
        assert_eq!(r("matching_authorize_basic_save"), "MatchingAuthorizeJoinSaveResult");
        assert_eq!(r("matching_run_cache_evict"), "MatchingRunCacheEvictResult");
        assert_eq!(r("load_demo_workspace"), "Workspace");
        assert_eq!(r("load_sample_workspace"), "Workspace");
        assert_eq!(r("preview_dbt_model"), "PreviewDbtModel");
        assert_eq!(r("matching_progress_list"), "MatchingProgressSummary[]");
        assert_eq!(r("test_postgres_connection"), "null");
        assert_eq!(r("set_global_connections"), "null");
        assert_eq!(r("set_app_settings"), "null");
    }

    #[test]
    fn unknown_command_message_is_lowercase_and_plain() {
        let state = HostState::new().unwrap();
        let e = state.dispatch("definitely_not_a_command", serde_json::json!({})).unwrap_err();
        assert_eq!(e.message(), "unknown command 'definitely_not_a_command'");
        assert!(matches!(e.detail(), crate::error::HostError::Unsupported { .. }));
        let e = dispatch(&state, "nope", Value::Null).unwrap_err();
        assert_eq!(e.message(), "unknown command 'nope'");
    }

    #[test]
    fn null_args_are_treated_as_empty_object() {
        let state = HostState::new().unwrap();
        let v = state.dispatch("host_api_info", Value::Null).unwrap();
        assert_eq!(v["rpcProtocolVersion"], crate::dto::HOST_RPC_PROTOCOL_VERSION);
        let v = state.dispatch("matching_caps", Value::Null).unwrap();
        assert!(v["massRunUniqueKeys"].is_number());
    }
}
