/* eslint-disable */
/**
 * Generated from Rust `dwh_host::command_catalog` (ADR-0056).
 * Do not edit by hand — regenerate via `scripts/export-ts-types.sh`.
 */
import type {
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
  DatasetMatchingProgress,
  DatasetMatchingRun,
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
  JoinKeyFuzzySuggestResult,
  JoinKeyNearMiss,
  JoinPrepareProgress,
  JoinPrepareResult,
  JoinPrepareStatus,
  KeyMapFuzzyArgs,
  KeyMapFuzzySuggest,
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
  MatchingPausedRestore,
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
  SemanticApprovedRow,
  SemanticCandidatePage,
  SemanticCandidatesRequest,
  SemanticCheckpointSummary,
  SemanticDecisionRequest,
  SemanticHostPrepareArgs,
  SemanticHostProgressArgs,
  SemanticLeftPage,
  SemanticLeftPageRequest,
  SemanticRunArgs,
  SemanticRunReceipt,
  SemanticVerification,
  SemanticVerifyRequest,
  SetAppSettingsArgs,
  SetLlmArgs,
  SyncKeyMapsArgs,
  SyncKeyMapsOut,
  Workspace,
} from "./index";

/** Dynamic JSON payload (SQL rows, opaque tool output). Documented exception. */
export type JsonValue = unknown;

/** Request DTO not yet generated from Rust (exception register: see UNTYPED_HOST_COMMAND_TYPES). */
export type UntypedArgs = object;

/** Catalog commands whose request/response DTO has no generated ts-rs type yet. */
export const UNTYPED_HOST_COMMAND_TYPES: ReadonlyArray<readonly [command: string, tsType: string]> = [
];

export type HostCommandMap = {
  graph_project: { request: GraphProjectArgs; response: GraphProjection };
  join_prepare_progress: { request: EmptyArgs; response: JoinPrepareProgress };
  join_prepare_status: { request: JoinDiagArgs; response: JoinPrepareStatus };
  cancel_running_query: { request: EmptyArgs; response: boolean };
  get_llm_config: { request: EmptyArgs; response: LlmPublicConfig };
  set_llm_config: { request: SetLlmArgs; response: LlmPublicConfig };
  llm_chat: { request: LlmChatArgs; response: LlmChatResult };
  matching_caps: { request: EmptyArgs; response: MatchingCapsDto };
  matching_retrieve: { request: MatchingRetrieveRequest; response: MatchingRetrieveResult };
  matching_validate_llm_intake: { request: MatchingLlmIntakeArgs; response: MatchingCandidate };
  matching_accept_draft: { request: MatchingDraftAcceptArgs; response: MatchingDraftAcceptResult };
  matching_plan_commit: { request: MatchingPlanCommitArgs; response: MatchingPlanCommitResult };
  matching_authorize_join_save: { request: MatchingAuthorizeJoinSaveArgs; response: MatchingAuthorizeJoinSaveResult };
  matching_authorize_basic_save: { request: MatchingAuthorizeBasicSaveArgs; response: MatchingAuthorizeJoinSaveResult };
  matching_auto_eligible: { request: MatchingAutoEligibleArgs; response: MatchingAutoEligibleResult };
  matching_basic_auto_eligible: { request: MatchingBasicAutoEligibleArgs; response: MatchingAutoEligibleResult };
  matching_run_cache_evict: { request: MatchingRunCacheEvictArgs; response: MatchingRunCacheEvictResult };
  matching_register_run_candidates: { request: MatchingRegisterRunCandidatesArgs; response: MatchingRegisterRunCandidatesResult };
  preview_workspace: { request: PreviewArgs; response: PreviewResult };
  preview_pipeline: { request: PreviewArgs; response: PreviewResult };
  describe_workspace: { request: PreviewArgs; response: PreviewResult };
  join_diagnostics: { request: JoinDiagArgs; response: JoinDiagnostics };
  join_key_near_miss: { request: JoinDiagArgs; response: JoinKeyNearMiss };
  explain_join_key: { request: ExplainKeyArgs; response: ExplainJoinKeyResult };
  explain_join_rows: { request: ExplainArgs; response: ExplainJoinRowsResult };
  blame_unmatched_key: { request: BlameKeyArgs; response: BlameUnmatchedKeyResult };
  join_key_fuzzy_suggest: { request: JoinDiagArgs; response: JoinKeyFuzzySuggestResult };
  key_map_fuzzy_suggest: { request: KeyMapFuzzyArgs; response: KeyMapFuzzySuggest };
  matching_verify_join_tuples: { request: JoinDiagArgs; response: MatchingJoinTuplesVerified };
  matching_lookup_join_candidates: { request: MatchingAcquireJoinArgs; response: MatchingJoinLookupResult };
  matching_acquire_join: { request: MatchingAcquireJoinArgs; response: MatchingJoinSnapshot };
  matching_verify_join_candidates: { request: MatchingAcquireJoinArgs; response: MatchingJoinVerified };
  matching_semantic_prepare: { request: SemanticHostPrepareArgs; response: SemanticRunReceipt };
  matching_semantic_candidates: { request: SemanticCandidatesRequest; response: SemanticCandidatePage };
  matching_semantic_verify: { request: SemanticVerifyRequest; response: SemanticVerification };
  matching_semantic_decide: { request: SemanticDecisionRequest; response: boolean };
  matching_semantic_left_page: { request: SemanticLeftPageRequest; response: SemanticLeftPage };
  matching_semantic_approved: { request: SemanticRunArgs; response: SemanticApprovedRow[] };
  matching_semantic_finalize: { request: SemanticRunArgs; response: DatasetMatchingRun };
  matching_semantic_drop: { request: SemanticRunArgs; response: boolean };
  matching_semantic_checkpoint: { request: SemanticHostProgressArgs; response: string };
  matching_semantic_restore: { request: SemanticHostProgressArgs; response: SemanticRunReceipt };
  matching_semantic_discard_checkpoint: { request: SemanticHostProgressArgs; response: boolean };
  matching_semantic_list_checkpoints: { request: MatchingProgressListArgs; response: SemanticCheckpointSummary[] };
  matching_dataset_estimate: { request: MatchingDatasetArgs; response: DatasetMatchingEstimate };
  matching_dataset_evaluate: { request: MatchingDatasetArgs; response: DatasetMatchingRun };
  matching_dataset_start: { request: MatchingDatasetArgs; response: DatasetMatchingProgress };
  matching_dataset_advance: { request: MatchingDatasetPageArgs; response: DatasetMatchingProgress };
  matching_dataset_page: { request: MatchingDatasetPageArgs; response: DatasetMatchingPage };
  matching_dataset_candidates: { request: MatchingDatasetPageArgs; response: DatasetMatchingPage };
  matching_dataset_drop: { request: MatchingDatasetPageArgs; response: MatchingDatasetReleased };
  matching_dataset_decide: { request: DatasetReviewRequest; response: DatasetReviewStats };
  matching_dataset_confirm_clear: { request: MatchingDatasetPageArgs; response: DatasetReviewStats };
  matching_dataset_review_stats: { request: MatchingDatasetPageArgs; response: DatasetReviewStats };
  matching_dataset_approved_page: { request: MatchingDatasetPageArgs; response: DatasetApprovedMappingPage };
  matching_dataset_compare: { request: MatchingDatasetPageArgs; response: DatasetMatchingComparison };
  matching_progress_save: { request: MatchingProgressArgs; response: MatchingCheckpoint };
  matching_progress_pause: { request: MatchingProgressArgs; response: string };
  matching_progress_discard: { request: MatchingProgressArgs; response: boolean };
  matching_progress_resume_paused: { request: MatchingProgressArgs; response: MatchingPausedRestore };
  matching_progress_restore: { request: MatchingProgressArgs; response: MatchingCheckpoint };
  matching_progress_list: { request: MatchingProgressListArgs; response: MatchingProgressSummary[] };
  matching_dataset_publish_source: { request: MatchingPublishSourceArgs; response: MatchingPublicationReceipt };
  matching_dataset_publication_history: { request: MatchingDatasetPageArgs; response: MatchingPublicationHistoryRow[] };
  prepare_join_inputs: { request: JoinDiagArgs; response: JoinPrepareResult };
  preview_prepared_join_side: { request: PrepSideArgs; response: PreviewResult };
  clear_join_prepare: { request: EmptyArgs; response: boolean };
  install_dbt_venv: { request: EmptyArgs; response: DbtInstallResult };
  read_key_map: { request: KeyMapWhArgs; response: KeyMapReadResult };
  write_key_map: { request: KeyMapWhArgs; response: KeyMapWriteResult };
  sync_key_maps_from_export: { request: SyncKeyMapsArgs; response: SyncKeyMapsOut };
  push_key_map_to_export: { request: PushKeyMapArgs; response: KeyMapSeedPushResult };
  remove_key_map_from_export: { request: RemoveKeyMapSeedArgs; response: KeyMapSeedRemoveResult };
  preview_dbt_model: { request: PreviewDbtArgs; response: PreviewDbtModel };
  export_dbt: { request: ExportArgs; response: ExportResult };
  parse_export: { request: PathArg; response: DbtCommandOutcome };
  build_export: { request: PathArg; response: DbtCommandOutcome };
  list_export_tree: { request: PathArg; response: string[] };
  list_postgres_objects: { request: ConnStrArgs; response: PostgresObject[] };
  pg_import_fingerprint: { request: PgImportFingerprintArgs; response: PgImportFingerprintResult };
  scan_postgres_import: { request: PgImportScanArgs; response: PgImportScanHit[] };
  diagnose_postgres_mapping: { request: PgImportDiagnoseArgs; response: MappingKeyDiagnosis };
  commit_pg_import: { request: PgImportCommitArgs; response: PgImportOutcome };
  describe_postgres_object: { request: DescribeArgs; response: PostgresColumn[] };
  test_postgres_connection: { request: ConnStrArgs; response: null };
  reference_statuses: { request: ReferenceStatusesArgs; response: ReferenceStatus[] };
  make_project_reference: { request: MakeReferenceArgs; response: ProjectReference };
  relink_reference: { request: RelinkReferenceArgs; response: ProjectReference };
  refresh_reference: { request: RefreshReferenceArgs; response: ProjectReference };
  reference_consumers: { request: ReferenceConsumersArgs; response: string[] };
  copy_referenced_object: { request: CopyReferencedArgs; response: CopiedObject };
  save_project_tool: { request: SaveProjectArgs; response: ProjectContext };
  save_project: { request: SaveProjectArgs; response: ProjectContext };
  load_project: { request: LoadProjectArgs; response: ProjectContext };
  get_last_project_path: { request: EmptyArgs; response: (string | null) };
  get_app_settings: { request: EmptyArgs; response: AppSettings };
  set_app_settings: { request: SetAppSettingsArgs; response: null };
  dbt_setup_status: { request: EmptyArgs; response: DbtSetupStatus };
  dbt_install_script: { request: EmptyArgs; response: DbtInstallScript };
  get_global_connections: { request: EmptyArgs; response: ConnectionDef[] };
  set_global_connections: { request: GlobalConnectionsArgs; response: null };
  load_demo_workspace: { request: DemoArgs; response: Workspace };
  load_sample_workspace: { request: EmptyArgs; response: Workspace };
  list_help_labs: { request: EmptyArgs; response: HelpLabCard[] };
  query_edit: { request: QueryEditArgs; response: QueryEditResponse };
  mapping_tuple_plan: { request: MappingTuplePlanArgs; response: MappingTuplePlanResponse };
  mapping_apply_plan: { request: MappingApplyArgs; response: MappingApplyResponse };
  mapping_create_plan: { request: MappingCreateArgs; response: MappingCreateResponse };
  mapping_check_gate: { request: MappingCheckGateArgs; response: MappingCheckGateResponse };
  host_api_info: { request: EmptyArgs; response: HostApiInfo };
};

export type HostCommandName = keyof HostCommandMap;

export type HostCommandRequest<C extends HostCommandName> = HostCommandMap[C]["request"];
export type HostCommandResponse<C extends HostCommandName> = HostCommandMap[C]["response"];

/** RPC protocol version for framed JSON-RPC (not project format_version). */
export const HOST_RPC_PROTOCOL_VERSION = 1 as const;

/** Fingerprint of the Rust command catalog — clients detect incompatible Hosts. */
export const HOST_API_FINGERPRINT = "hcf_74bb4563e29ffb8b" as const;
