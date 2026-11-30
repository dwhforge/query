/* eslint-disable */
/**
 * Generated from Rust `dwh_host::command_catalog` (ADR-0056).
 * Do not edit by hand — regenerate via `scripts/export-ts-types.sh`.
 */
import type {
  BlameUnmatchedKeyResult,
  ConnectionDef,
  DatasetApprovedMappingPage,
  DatasetMatchingComparison,
  DatasetMatchingEstimate,
  DatasetMatchingPage,
  DatasetMatchingRun,
  DatasetReviewStats,
  EmptyArgs,
  ExplainJoinKeyResult,
  ExplainJoinRowsResult,
  GraphProjectArgs,
  GraphProjection,
  HostApiInfo,
  JoinDiagnostics,
  JoinKeyFuzzySuggest,
  JoinKeyNearMiss,
  JoinPrepareProgress,
  JoinPrepareResult,
  JoinPrepareStatus,
  KeyMapReadResult,
  KeyMapWhArgs,
  KeyMapWriteResult,
  LoadProjectArgs,
  MappingApplyArgs,
  MappingApplyResponse,
  MappingCheckGateArgs,
  MappingCheckGateResponse,
  MappingCreateArgs,
  MappingCreateResponse,
  MappingTuplePlanArgs,
  MappingTuplePlanResponse,
  MatchingAcquireJoinArgs,
  MatchingAuthorizeBasicSaveArgs,
  MatchingAuthorizeDecision,
  MatchingAuthorizeJoinSaveArgs,
  MatchingAuthorizeJoinSaveResult,
  MatchingAutoEligibleArgs,
  MatchingAutoEligibleResult,
  MatchingBasicAutoEligibleArgs,
  MatchingCapsDto,
  MatchingCheckpoint,
  MatchingDatasetPageArgs,
  MatchingDraftAcceptArgs,
  MatchingDraftAcceptResult,
  MatchingJoinLookupResult,
  MatchingJoinSnapshot,
  MatchingJoinVerified,
  MatchingLlmIntakeArgs,
  MatchingPlanCommitArgs,
  MatchingPlanCommitResult,
  MatchingProgressArgs,
  MatchingProgressListArgs,
  MatchingPublicationHistoryRow,
  MatchingPublicationReceipt,
  MatchingPublishSourceArgs,
  MatchingRegisterRunCandidatesArgs,
  MatchingRegisterRunCandidatesResult,
  MatchingRetrieveRequest,
  MatchingRetrieveResult,
  MatchingRunCacheEvictArgs,
  PgImportCommitArgs,
  PgImportDiagnoseArgs,
  PgImportScanArgs,
  PgImportScanHit,
  PreviewResult,
  Project,
  ProjectContext,
  QueryEditArgs,
  QueryEditResponse,
  SaveProjectArgs,
} from "./index";

/** Dynamic JSON payload (SQL rows, opaque tool output). Documented exception. */
export type JsonValue = unknown;

/** Request DTO not yet generated from Rust (exception register: see UNTYPED_HOST_COMMAND_TYPES). */
export type UntypedArgs = object;

/** Catalog commands whose request/response DTO has no generated ts-rs type yet. */
export const UNTYPED_HOST_COMMAND_TYPES: ReadonlyArray<readonly [command: string, tsType: string]> = [
  ["join_prepare_status", "JoinDiagArgs"],
  ["get_llm_config", "LlmPublicConfig"],
  ["set_llm_config", "SetLlmArgs"],
  ["set_llm_config", "LlmPublicConfig"],
  ["llm_chat", "LlmChatArgs"],
  ["preview_workspace", "PreviewArgs"],
  ["preview_pipeline", "PreviewArgs"],
  ["describe_workspace", "PreviewArgs"],
  ["join_diagnostics", "JoinDiagArgs"],
  ["join_key_near_miss", "JoinDiagArgs"],
  ["explain_join_key", "ExplainKeyArgs"],
  ["explain_join_rows", "ExplainArgs"],
  ["blame_unmatched_key", "BlameKeyArgs"],
  ["join_key_fuzzy_suggest", "JoinDiagArgs"],
  ["key_map_fuzzy_suggest", "KeyMapFuzzyArgs"],
  ["matching_verify_join_tuples", "JoinDiagArgs"],
  ["matching_dataset_estimate", "MatchingDatasetArgs"],
  ["matching_dataset_evaluate", "MatchingDatasetArgs"],
  ["matching_dataset_compare", "MatchingDatasetArgs"],
  ["prepare_join_inputs", "JoinDiagArgs"],
  ["preview_prepared_join_side", "PrepSideArgs"],
  ["sync_key_maps_from_export", "SyncKeyMapsArgs"],
  ["sync_key_maps_from_export", "SyncKeyMapsOut"],
  ["push_key_map_to_export", "PushKeyMapArgs"],
  ["remove_key_map_from_export", "RemoveKeyMapSeedArgs"],
  ["preview_dbt_model", "PreviewDbtArgs"],
  ["export_dbt", "ExportArgs"],
  ["export_dbt", "ExportDbtResult"],
  ["parse_export", "PathArg"],
  ["build_export", "PathArg"],
  ["list_export_tree", "PathArg"],
  ["list_postgres_objects", "ConnStrArgs"],
  ["describe_postgres_object", "DescribeArgs"],
  ["test_postgres_connection", "ConnStrArgs"],
  ["reference_statuses", "ReferenceStatusesArgs"],
  ["make_project_reference", "MakeReferenceArgs"],
  ["relink_reference", "RelinkReferenceArgs"],
  ["refresh_reference", "RefreshReferenceArgs"],
  ["reference_consumers", "ReferenceConsumersArgs"],
  ["copy_referenced_object", "CopyReferencedArgs"],
  ["get_app_settings", "AppSettingsDto"],
  ["set_app_settings", "AppSettingsDto"],
  ["set_app_settings", "AppSettingsDto"],
  ["set_global_connections", "GlobalConnectionsArgs"],
  ["load_demo_workspace", "DemoArgs"],
];

export type HostCommandMap = {
  graph_project: { request: GraphProjectArgs; response: GraphProjection };
  join_prepare_progress: { request: EmptyArgs; response: JoinPrepareProgress };
  join_prepare_status: { request: UntypedArgs; response: JoinPrepareStatus };
  cancel_running_query: { request: EmptyArgs; response: boolean };
  get_llm_config: { request: EmptyArgs; response: JsonValue };
  set_llm_config: { request: UntypedArgs; response: JsonValue };
  llm_chat: { request: UntypedArgs; response: JsonValue };
  matching_caps: { request: EmptyArgs; response: MatchingCapsDto };
  matching_retrieve: { request: MatchingRetrieveRequest; response: MatchingRetrieveResult };
  matching_validate_llm_intake: { request: MatchingLlmIntakeArgs; response: MatchingRetrieveResult };
  matching_accept_draft: { request: MatchingDraftAcceptArgs; response: MatchingDraftAcceptResult };
  matching_plan_commit: { request: MatchingPlanCommitArgs; response: MatchingPlanCommitResult };
  matching_authorize_join_save: { request: MatchingAuthorizeJoinSaveArgs; response: MatchingAuthorizeJoinSaveResult };
  matching_authorize_basic_save: { request: MatchingAuthorizeBasicSaveArgs; response: MatchingAuthorizeDecision };
  matching_auto_eligible: { request: MatchingAutoEligibleArgs; response: MatchingAutoEligibleResult };
  matching_basic_auto_eligible: { request: MatchingBasicAutoEligibleArgs; response: MatchingAutoEligibleResult };
  matching_run_cache_evict: { request: MatchingRunCacheEvictArgs; response: boolean };
  matching_register_run_candidates: { request: MatchingRegisterRunCandidatesArgs; response: MatchingRegisterRunCandidatesResult };
  preview_workspace: { request: UntypedArgs; response: PreviewResult };
  preview_pipeline: { request: UntypedArgs; response: PreviewResult };
  describe_workspace: { request: UntypedArgs; response: PreviewResult };
  join_diagnostics: { request: UntypedArgs; response: JoinDiagnostics };
  join_key_near_miss: { request: UntypedArgs; response: JoinKeyNearMiss };
  explain_join_key: { request: UntypedArgs; response: ExplainJoinKeyResult };
  explain_join_rows: { request: UntypedArgs; response: ExplainJoinRowsResult };
  blame_unmatched_key: { request: UntypedArgs; response: BlameUnmatchedKeyResult };
  join_key_fuzzy_suggest: { request: UntypedArgs; response: JoinKeyFuzzySuggest };
  key_map_fuzzy_suggest: { request: UntypedArgs; response: JoinKeyFuzzySuggest };
  matching_verify_join_tuples: { request: UntypedArgs; response: JsonValue };
  matching_lookup_join_candidates: { request: MatchingAcquireJoinArgs; response: MatchingJoinLookupResult };
  matching_acquire_join: { request: MatchingAcquireJoinArgs; response: MatchingJoinSnapshot };
  matching_verify_join_candidates: { request: MatchingAcquireJoinArgs; response: MatchingJoinVerified };
  matching_dataset_estimate: { request: UntypedArgs; response: DatasetMatchingEstimate };
  matching_dataset_evaluate: { request: UntypedArgs; response: DatasetMatchingRun };
  matching_dataset_page: { request: MatchingDatasetPageArgs; response: DatasetMatchingPage };
  matching_dataset_candidates: { request: MatchingDatasetPageArgs; response: JsonValue };
  matching_dataset_drop: { request: MatchingDatasetPageArgs; response: boolean };
  matching_dataset_decide: { request: MatchingDatasetPageArgs; response: JsonValue };
  matching_dataset_confirm_clear: { request: MatchingDatasetPageArgs; response: JsonValue };
  matching_dataset_review_stats: { request: MatchingDatasetPageArgs; response: DatasetReviewStats };
  matching_dataset_approved_page: { request: MatchingDatasetPageArgs; response: DatasetApprovedMappingPage };
  matching_dataset_compare: { request: UntypedArgs; response: DatasetMatchingComparison };
  matching_progress_save: { request: MatchingProgressArgs; response: MatchingCheckpoint };
  matching_progress_restore: { request: MatchingProgressArgs; response: MatchingCheckpoint };
  matching_progress_list: { request: MatchingProgressListArgs; response: MatchingCheckpoint[] };
  matching_dataset_publish_source: { request: MatchingPublishSourceArgs; response: MatchingPublicationReceipt };
  matching_dataset_publication_history: { request: EmptyArgs; response: MatchingPublicationHistoryRow[] };
  prepare_join_inputs: { request: UntypedArgs; response: JoinPrepareResult };
  preview_prepared_join_side: { request: UntypedArgs; response: PreviewResult };
  clear_join_prepare: { request: EmptyArgs; response: boolean };
  install_dbt_venv: { request: EmptyArgs; response: JsonValue };
  read_key_map: { request: KeyMapWhArgs; response: KeyMapReadResult };
  write_key_map: { request: KeyMapWhArgs; response: KeyMapWriteResult };
  sync_key_maps_from_export: { request: UntypedArgs; response: JsonValue };
  push_key_map_to_export: { request: UntypedArgs; response: JsonValue };
  remove_key_map_from_export: { request: UntypedArgs; response: JsonValue };
  preview_dbt_model: { request: UntypedArgs; response: PreviewResult };
  export_dbt: { request: UntypedArgs; response: JsonValue };
  parse_export: { request: UntypedArgs; response: JsonValue };
  build_export: { request: UntypedArgs; response: JsonValue };
  list_export_tree: { request: UntypedArgs; response: JsonValue };
  list_postgres_objects: { request: UntypedArgs; response: JsonValue };
  pg_import_fingerprint: { request: EmptyArgs; response: string };
  scan_postgres_import: { request: PgImportScanArgs; response: PgImportScanHit[] };
  diagnose_postgres_mapping: { request: PgImportDiagnoseArgs; response: JsonValue };
  commit_pg_import: { request: PgImportCommitArgs; response: JsonValue };
  describe_postgres_object: { request: UntypedArgs; response: JsonValue };
  test_postgres_connection: { request: UntypedArgs; response: boolean };
  reference_statuses: { request: UntypedArgs; response: JsonValue };
  make_project_reference: { request: UntypedArgs; response: JsonValue };
  relink_reference: { request: UntypedArgs; response: JsonValue };
  refresh_reference: { request: UntypedArgs; response: JsonValue };
  reference_consumers: { request: UntypedArgs; response: JsonValue };
  copy_referenced_object: { request: UntypedArgs; response: JsonValue };
  save_project_tool: { request: SaveProjectArgs; response: ProjectContext };
  save_project: { request: SaveProjectArgs; response: ProjectContext };
  load_project: { request: LoadProjectArgs; response: ProjectContext };
  get_last_project_path: { request: EmptyArgs; response: (string | null) };
  get_app_settings: { request: EmptyArgs; response: JsonValue };
  set_app_settings: { request: UntypedArgs; response: JsonValue };
  dbt_setup_status: { request: EmptyArgs; response: JsonValue };
  dbt_install_script: { request: EmptyArgs; response: JsonValue };
  get_global_connections: { request: EmptyArgs; response: ConnectionDef[] };
  set_global_connections: { request: UntypedArgs; response: boolean };
  load_demo_workspace: { request: UntypedArgs; response: Project };
  load_sample_workspace: { request: EmptyArgs; response: Project };
  list_help_labs: { request: EmptyArgs; response: JsonValue };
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
export const HOST_API_FINGERPRINT = "hcf_426ecfcf44d007d0" as const;
