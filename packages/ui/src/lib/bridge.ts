import type {
  ConnectionBinding,
  ConnectionDef,
  KeyMapDef,
  ObjectKind,
  PreviewResult,
  Project,
  ProjectReference,
  QueryDef,
  SourceDef,
  TransformationStep,
  WarehouseDialect,
  Workspace,
} from "../types/pipeline";
import { getHostPlatform } from "../platform";
import {
  checkHostApiCompat, createGraphEvidenceStore, createHostOperations, createMappingService, createQueryEditingService, keyMapWhArgs, projectRefArgs,
  type GraphEvidenceRequest, type HostClient, type HostCommandName, type HostCommandRequest, type HostCommandResponse, type MappingService, type ProjectRefContext, type QueryEditingService,
} from "@dwhforge/application";
export { projectRefContext } from "@dwhforge/application";
export type { ProjectRefContext, PreviewWorkspaceOpts } from "@dwhforge/application";
import type {
  AppSettings as HostAppSettings,
  MatchingJoinTuplesVerified,
  MatchingDatasetReleased,
} from "@dwhforge/contracts";
import type {
  JoinPrepareResult,
  JoinPrepareStatus,
  JoinPrepareProgress,
  JoinDiagSample,
  JoinDiagnostics,
} from "@dwhforge/application/diagnostics/joinHost";
export type {
  JoinPrepareResult,
  JoinPrepareStatus,
  JoinPrepareProgress,
  JoinDiagSample,
  JoinDiagnostics,
};
export {
  formatJoinPrepareHint,
  formatJoinPrepareStatusHint,
} from "@dwhforge/application/diagnostics/joinHost";

import type {
  FuzzyFieldSample,
  FuzzyKeySample,
  FuzzyAliasExample,
  FuzzyChatContext,
  FuzzyPair,
  JoinTupleRequest,
  JoinTupleValue,
  JoinTupleCandidate,
  JoinTupleReport,
  JoinKeyFuzzySuggest,
  DatasetMatchingPlan,
  KeyMapReadResult,
  KeyMapSaveResult,
  MatchingRetrieveResult,
  MatchingLookupPage,
  MatchingJoinVerifyDecision,
  MatchingJoinVerified,
  DatasetMatchingRequest,
  DatasetMatchingEstimate,
  DatasetMatchingRun,
  DatasetMatchingProgress,
  DatasetMatchRow,
  DatasetMatchingPage,
  DatasetReviewStats,
  DatasetApprovedMappingPage,
  DatasetMatchingComparison,
  MatchingCheckpoint,
  MatchingProgressSummary,
  MatchingPublicationReceipt,
  MatchingPublicationHistoryRow,
  ExplainJoinRowsResult,
  ExplainJoinKeyResult,
  BlameUnmatchedKeyResult,
  JoinKeySide,
  JoinKeyTuple,
  JoinRowExplanation,
  NearMissSide,
  NearMissHypothesis,
  JoinKeyNearMiss,
  MatchingLlmIntakeArgs,
  MatchingDraftAcceptArgs,
  MatchingDraftAcceptResult,
  MatchingPlanCommitArgs,
  MatchingPlanCommitResult,
  MatchingCandidate,
  MatchingRetrieveRequest,
  MatchingRunCacheEvictArgs,
} from "@dwhforge/application/matching/hostTypes";
export type {
  FuzzyFieldSample,
  FuzzyKeySample,
  FuzzyAliasExample,
  FuzzyChatContext,
  FuzzyPair,
  JoinTupleRequest,
  JoinTupleValue,
  JoinTupleCandidate,
  JoinTupleReport,
  JoinKeyFuzzySuggest,
  DatasetMatchingPlan,
  KeyMapReadResult,
  KeyMapSaveResult,
  MatchingRetrieveResult,
  MatchingLookupPage,
  MatchingJoinVerifyDecision,
  MatchingJoinVerified,
  DatasetMatchingRequest,
  DatasetMatchingEstimate,
  DatasetMatchingRun,
  DatasetMatchingProgress,
  DatasetMatchRow,
  DatasetMatchingPage,
  DatasetReviewStats,
  DatasetApprovedMappingPage,
  DatasetMatchingComparison,
  MatchingCheckpoint,
  MatchingProgressSummary,
  MatchingPublicationReceipt,
  MatchingPublicationHistoryRow,
  ExplainJoinRowsResult,
  ExplainJoinKeyResult,
  BlameUnmatchedKeyResult,
  JoinKeySide,
  JoinKeyTuple,
  JoinRowExplanation,
  NearMissSide,
  NearMissHypothesis,
  JoinKeyNearMiss,
  MatchingLlmIntakeArgs,
  MatchingDraftAcceptArgs,
  MatchingDraftAcceptResult,
  MatchingPlanCommitArgs,
  MatchingPlanCommitResult,
  MatchingRetrieveRequest,
};

/**
 * One Application client; platform resolution stays lazy for bootstrap and component tests.
 * First RPC (except the handshake itself) verifies Host catalog fingerprint (ADR-0056).
 */
let hostApiCompat: Promise<void> | null = null;
function ensureHostApiCompat(platform: { invoke: HostClient["invoke"] }): Promise<void> {
  if (!hostApiCompat) {
    hostApiCompat = checkHostApiCompat({ invoke: platform.invoke.bind(platform) } as HostClient).then(() => undefined);
  }
  return hostApiCompat;
}

const hostClient: HostClient = {
  async invoke<C extends HostCommandName>(
    command: C,
    args?: HostCommandRequest<C>,
  ): Promise<HostCommandResponse<C>> {
    const platform = getHostPlatform();
    if (command !== "host_api_info") {
      await ensureHostApiCompat(platform);
    }
    const e2e = String(import.meta.env.DWH_E2E ?? "") === "1";
    let e2eBridge: typeof import("./e2eBridge") | null = null;
    let previewHold: ReturnType<
      typeof import("./e2eBridge").e2eClaimPreviewHold
    > = null;
    let joinHold: ReturnType<
      typeof import("./e2eBridge").e2eClaimJoinHold
    > = null;
    if (e2e) {
      e2eBridge = await import("./e2eBridge");
      await e2eBridge.e2eMaybeHoldDescribe(command);
      previewHold = e2eBridge.e2eClaimPreviewHold(command);
      joinHold = e2eBridge.e2eClaimJoinHold(command);
      await previewHold?.pending;
    }
    try {
      const decoded = await platform.invoke(command, args as object | undefined);
      if (joinHold) {
        joinHold.start();
        await joinHold.pending;
        if (joinHold.error) throw new Error(joinHold.error);
        if ("result" in joinHold) return joinHold.result as HostCommandResponse<C>;
      }
      return decoded as HostCommandResponse<C>;
    } finally {
      e2eBridge?.e2eNotifyDescribeSettled(command);
      previewHold?.settle();
      joinHold?.settle();
    }
  },
};
const hostOps = createHostOperations(hostClient);
/**
 * Rust graph evidence for the current Project revision (ADR-0056). The renderer only holds
 * Rust's answers; `require` throws when evidence is missing/stale (no local graph walk).
 */
const graphEvidenceStore = createGraphEvidenceStore();
export const graphEvidence = {
  ensure: (workspace: Workspace, request?: GraphEvidenceRequest) => graphEvidenceStore.ensure(hostClient, workspace, request),
  peek: (workspace: Workspace, request?: GraphEvidenceRequest) => graphEvidenceStore.peek(workspace, request),
  require: (workspace: Workspace, request?: GraphEvidenceRequest) => graphEvidenceStore.require(workspace, request),
};
/** Query Editing (Rust `query_edit`) bound to the UI Host client and an explicit snapshot. */
export function queryEditingFor(project: Project): QueryEditingService {
  return createQueryEditingService(hostClient, project);
}
/** Mapping domain authority (Rust `mapping_*` commands, ADR-0056) bound to the UI Host client. */
const mappingService: MappingService = createMappingService(hostClient);
export function mappingServiceFor(): MappingService {
  return mappingService;
}
const invoke = hostOps.invoke;

/** Host Option fields are `T | undefined`, never JSON null. */
function omitNulls<T extends Record<string, unknown>>(
  obj: T,
): { [K in keyof T as null extends T[K] ? never : K]: Exclude<T[K], null> } & {
  [K in keyof T as null extends T[K] ? K : never]?: Exclude<T[K], null>;
} {
  const out: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(obj)) {
    if (v !== null) out[k] = v;
  }
  return out as never;
}


export type DbtTarget = "v1" | "v2";
function datasetContext(workspace: Workspace, connections: ConnectionDef[], sources: SourceDef[], projectRef: ProjectRefContext, request: DatasetMatchingRequest) {
  return { workspace, connections, sources, ...projectRefArgs(projectRef), request };
}
export function matchingDatasetEstimate(workspace: Workspace, connections: ConnectionDef[], sources: SourceDef[], projectRef: ProjectRefContext, request: DatasetMatchingRequest): Promise<DatasetMatchingEstimate> {
  return invoke("matching_dataset_estimate", datasetContext(workspace, connections, sources, projectRef, request));
}
export function matchingDatasetEvaluate(workspace: Workspace, connections: ConnectionDef[], sources: SourceDef[], projectRef: ProjectRefContext, request: DatasetMatchingRequest): Promise<DatasetMatchingRun> {
  return invoke("matching_dataset_evaluate", datasetContext(workspace, connections, sources, projectRef, request));
}
/** One library-owned semantic engine used with Host-acquired datasets.
 * Generated type contracts are deliberately regenerated by the consumer. */
export function matchingSemanticPrepare(workspace:Workspace,connections:ConnectionDef[],sources:SourceDef[],
  projectRef:ProjectRefContext, request:DatasetMatchingRequest, compiledPlan:unknown, approvedContext:unknown) {
  return invoke("matching_semantic_prepare", {
    dataset:datasetContext(workspace,connections,sources,projectRef,request),
    semantic:{compiledPlan,approvedContext},
  }) as Promise<import("@dwhforge/contracts").SemanticRunReceipt>;
}
export function matchingSemanticCandidates(args:import("@dwhforge/contracts").SemanticCandidatesRequest) {
  return invoke("matching_semantic_candidates",args) as Promise<import("@dwhforge/contracts").SemanticCandidatePage>;
}
export function matchingSemanticLeftPage(args:import("@dwhforge/contracts").SemanticLeftPageRequest) {
  return invoke("matching_semantic_left_page",args) as Promise<import("@dwhforge/contracts").SemanticLeftPage>;
}
export function matchingSemanticVerify(args:import("@dwhforge/contracts").SemanticVerifyRequest) {
  return invoke("matching_semantic_verify",args) as Promise<import("@dwhforge/contracts").SemanticVerification>;
}
export function matchingSemanticDecide(args:import("@dwhforge/contracts").SemanticDecisionRequest) {
  return invoke("matching_semantic_decide",args);
}
export function matchingSemanticApproved(args:{runId:string;evidenceRevision:string}) {
  return invoke("matching_semantic_approved",args);
}
export function matchingSemanticFinalize(args:{runId:string;evidenceRevision:string}) {
  return invoke("matching_semantic_finalize",args) as Promise<DatasetMatchingRun>;
}
export function matchingSemanticDrop(args:{runId:string;evidenceRevision:string}) {
  return invoke("matching_semantic_drop",args);
}
export function matchingSemanticCheckpoint(projectRef:ProjectRefContext,slot:string,
  run:{runId:string;evidenceRevision:string},expectedCheckpointRevision?:string) {
  const projectFile=projectRef.projectFile;
  const projectUid=projectRef.projectUid;
  if (!projectFile || !projectUid) throw new Error("Save project before semantic checkpoint");
  return invoke("matching_semantic_checkpoint",{projectFile,projectUid,
    slot,runId:run.runId,evidenceRevision:run.evidenceRevision,
    expectedCheckpointRevision}) as Promise<string>;
}
export function matchingSemanticRestore(projectRef:ProjectRefContext,slot:string) {
  const projectFile=projectRef.projectFile;
  const projectUid=projectRef.projectUid;
  if (!projectFile || !projectUid) throw new Error("Save project before semantic restore");
  return invoke("matching_semantic_restore",{projectFile,projectUid,
    slot,runId:"",evidenceRevision:""}) as Promise<import("@dwhforge/contracts").SemanticRunReceipt>;
}
export function matchingSemanticListCheckpoints(projectRef:ProjectRefContext) {
  const projectFile=projectRef.projectFile;
  const projectUid=projectRef.projectUid;
  if (!projectFile || !projectUid) return Promise.resolve([] as import("@dwhforge/contracts").SemanticCheckpointSummary[]);
  return invoke("matching_semantic_list_checkpoints", {projectFile, projectUid}) as
    Promise<import("@dwhforge/contracts").SemanticCheckpointSummary[]>;
}
export function matchingSemanticDiscardCheckpoint(projectRef:ProjectRefContext,slot:string,
  expectedCheckpointRevision:string) {
  const projectFile=projectRef.projectFile;
  const projectUid=projectRef.projectUid;
  if (!projectFile || !projectUid) throw new Error("Save project before deleting semantic checkpoint");
  return invoke("matching_semantic_discard_checkpoint",{projectFile,projectUid,
    slot,runId:"",evidenceRevision:"",expectedCheckpointRevision}) as Promise<boolean>;
}
export function matchingDatasetStart(workspace: Workspace, connections: ConnectionDef[], sources: SourceDef[], projectRef: ProjectRefContext, request: DatasetMatchingRequest): Promise<DatasetMatchingProgress> {
  return invoke("matching_dataset_start", datasetContext(workspace, connections, sources, projectRef, request));
}
export function matchingProgressPause(args: {
  projectFile: string; projectUid: string; slot: string; runId: string;
  plan: import("@dwhforge/contracts").MatchingCheckpointPlan;
  expectedRevision?: string | null;
}): Promise<string> {
  return invoke("matching_progress_pause", omitNulls(args));
}
/** Discard the persisted paused checkpoint by its exact observed revision. */
export function matchingProgressDiscard(args: { projectFile: string; projectUid: string;
  slot: string; expectedRevision: string }): Promise<boolean> {
  return invoke("matching_progress_discard", { ...args, finished: false });
}

export function matchingProgressResumePaused(args: {
  projectFile: string; projectUid: string; slot: string;
}): Promise<import("@dwhforge/contracts").MatchingPausedRestore> {
  return invoke("matching_progress_resume_paused", args);
}
export function matchingDatasetAdvance(runId: string): Promise<DatasetMatchingProgress> {
  return invoke("matching_dataset_advance", { runId, page: 0, pageSize: 50 });
}
export function matchingDatasetPage(runId: string, page = 0, pageSize = 50, filter = "all"): Promise<DatasetMatchingPage> {
  return invoke("matching_dataset_page", { runId, page, pageSize, filter });
}
export function matchingDatasetCandidates(runId: string, leftId: number, page = 0, pageSize = 50): Promise<DatasetMatchingPage> {
  return invoke("matching_dataset_candidates", { runId, leftId, page, pageSize });
}
export function matchingDatasetDrop(runId: string): Promise<MatchingDatasetReleased> {
  return invoke("matching_dataset_drop", { runId, page: 0, pageSize: 50 });
}
export function matchingDatasetDecide(args: { runId: string; leftId: number; rightId?: number | null; action: "confirm" | "reject" | "defer" | "no_target" | "clear" }): Promise<DatasetReviewStats> {
  return invoke("matching_dataset_decide", omitNulls({
    runId: args.runId,
    leftId: args.leftId,
    rightId: args.rightId,
    action: args.action,
  }));
}
export function matchingDatasetConfirmClear(runId: string): Promise<DatasetReviewStats> {
  return invoke("matching_dataset_confirm_clear", { runId, page: 0, pageSize: 50 });
}
export function matchingDatasetReviewStats(runId: string): Promise<DatasetReviewStats> {
  return invoke("matching_dataset_review_stats", { runId, page: 0, pageSize: 50 });
}
export function matchingDatasetApprovedPage(runId: string, page = 0, pageSize = 200): Promise<DatasetApprovedMappingPage> {
  return invoke("matching_dataset_approved_page", { runId, page, pageSize });
}
/** Durable SQL-backed review checkpoints; the Host persists Parquet without
 * sending candidate sets or decision arrays to the renderer. */
export function matchingProgressSave(args: {
  projectFile: string; projectUid: string;
  slot: string; label: string; run: DatasetMatchingRun; plan: MatchingCheckpoint["plan"]; finished: boolean;
  expectedRevision?: string | null;
}): Promise<MatchingCheckpoint> {
  return invoke("matching_progress_save", omitNulls({
    projectFile: args.projectFile,
    projectUid: args.projectUid,
    slot: args.slot,
    label: args.label,
    run: args.run,
    plan: args.plan,
    finished: args.finished,
    expectedRevision: args.expectedRevision,
  }));
}
export function matchingProgressRestore(args: { projectFile: string; projectUid: string; slot: string }): Promise<MatchingCheckpoint> {
  return invoke("matching_progress_restore", { ...args, finished: false });
}
export function matchingProgressList(args: { projectFile: string; projectUid: string }): Promise<MatchingProgressSummary[]> {
  return invoke("matching_progress_list", args);
}
export function matchingDatasetPublishSource(args: {
  runId: string;
  workspace: Workspace; keyMapId: string; connectionString: string;
  importRegistry?: import("./pgImport").PgImportRegistry | null; maxBatches: number;
}): Promise<MatchingPublicationReceipt> {
  return invoke("matching_dataset_publish_source", omitNulls({
    runId: args.runId,
    workspace: args.workspace,
    keyMapId: args.keyMapId,
    connectionString: args.connectionString,
    importRegistry: args.importRegistry,
    maxBatches: args.maxBatches,
  }));
}
export function matchingDatasetPublicationHistory(runId: string): Promise<MatchingPublicationHistoryRow[]> {
  return invoke("matching_dataset_publication_history", { runId, page: 0, pageSize: 50 });
}
export function matchingDatasetCompare(runId: string, otherRunId: string): Promise<DatasetMatchingComparison> {
  return invoke("matching_dataset_compare", { runId, otherRunId, page: 0, pageSize: 50 });
}

// Common RPC operations are bound once and shared with CLI/Application.
export const { previewWorkspace, describeWorkspace, cancelRunningQuery,
  prepareJoinInputs, joinPrepareStatus, joinPrepareProgress, joinDiagnostics, saveProject } = hostOps;

export function clearJoinPrepare(): Promise<boolean> {
  return invoke("clear_join_prepare", {});
}

/** Rust pages distinct, typed JOIN tuples over full inputs, not preview LIMIT. */
export type JoinKeyPage = {
  host_query_id: string;
  join_step_index: number;
  side: "left" | "right";
  key_columns: string[];
  unmatched_only: boolean;
  offset: number;
  limit: number;
  total_keys: number;
  has_more: boolean;
  rows: { parts: unknown[]; source_rows: number }[];
};

export function joinKeyPage(args: {
  workspace: Workspace;
  hostQueryId: string;
  joinStepIndex: number;
  connections: ConnectionDef[];
  sources: SourceDef[];
  projectRef?: ProjectRefContext;
  side: "left" | "right";
  unmatchedOnly: boolean;
  search: string;
  offset: number;
  limit: number;
}): Promise<JoinKeyPage> {
  return invoke("join_key_page", {
    workspace: args.workspace,
    hostQueryId: args.hostQueryId,
    joinStepIndex: args.joinStepIndex,
    connections: args.connections,
    sources: args.sources,
    ...projectRefArgs(args.projectRef),
    side: args.side,
    unmatchedOnly: args.unmatchedOnly,
    search: args.search,
    offset: args.offset,
    limit: args.limit,
  });
}

export function previewPreparedJoinSide(
  side: "left" | "right",
  limit = 50,
  keyFilter?: {
    keyColumns: string[];
    /** Distinct join-key tuples (JSON-serializable cell values). */
    keyTuples: unknown[][];
  },
): Promise<PreviewResult> {
  return invoke("preview_prepared_join_side", {
    side,
    limit,
    keyColumns: keyFilter?.keyColumns,
    keyTuples: keyFilter?.keyTuples,
  });
}

export type PreviewDbtModel = {
  query_id: string;
  model_name: string;
  sql: string;
};

export function previewDbtModel(
  workspace: Workspace,
  queryId: string,
  targetDialect: WarehouseDialect = "duckdb",
  connections: ConnectionDef[] = [],
  sources: SourceDef[] = [],
  projectRef?: ProjectRefContext,
): Promise<PreviewDbtModel> {
  return invoke("preview_dbt_model", {
    workspace,
    queryId,
    targetDialect,
    connections,
    sources,
    ...projectRefArgs(projectRef),
  });
}

export function previewPipeline(
  steps: TransformationStep[],
  connections: ConnectionDef[] = [],
): Promise<PreviewResult> {
  return invoke("preview_pipeline", { steps, connections });
}



export function explainJoinRows(
  workspace: Workspace,
  hostQueryId: string,
  joinStepIndex: number,
  opts: {
    keys?: JoinKeyTuple[];
    previewOffsets?: number[];
  },
  connections: ConnectionDef[] = [],
  sources: SourceDef[] = [],
  projectRef?: ProjectRefContext,
): Promise<ExplainJoinRowsResult> {
  return invoke("explain_join_rows", {
    workspace,
    hostQueryId,
    joinStepIndex,
    keys: opts.keys ?? [],
    ...(opts.previewOffsets != null ? { previewOffsets: opts.previewOffsets } : {}),
    connections,
    sources,
    ...projectRefArgs(projectRef),
  });
}

export function explainJoinKey(
  workspace: Workspace,
  hostQueryId: string,
  joinStepIndex: number,
  side: JoinKeySide,
  keyValues: unknown[],
  connections: ConnectionDef[] = [],
  sources: SourceDef[] = [],
  projectRef?: ProjectRefContext,
): Promise<ExplainJoinKeyResult> {
  return invoke("explain_join_key", {
    workspace,
    hostQueryId,
    joinStepIndex,
    side,
    keyValues,
    connections,
    sources,
    ...projectRefArgs(projectRef),
  });
}

export function blameUnmatchedKey(
  workspace: Workspace,
  hostQueryId: string,
  joinStepIndex: number,
  side: JoinKeySide,
  keyValues: unknown[],
  connections: ConnectionDef[] = [],
  sources: SourceDef[] = [],
  projectRef?: ProjectRefContext,
): Promise<BlameUnmatchedKeyResult> {
  return invoke("blame_unmatched_key", {
    workspace,
    hostQueryId,
    joinStepIndex,
    side,
    keyValues,
    connections,
    sources,
    ...projectRefArgs(projectRef),
  });
}

export function joinKeyNearMiss(
  workspace: Workspace,
  hostQueryId: string,
  joinStepIndex: number,
  connections: ConnectionDef[] = [],
  sources: SourceDef[] = [],
  projectRef?: ProjectRefContext,
): Promise<JoinKeyNearMiss> {
  return invoke("join_key_near_miss", {
    workspace,
    hostQueryId,
    joinStepIndex,
    connections,
    sources,
    ...projectRefArgs(projectRef),
  });
}

export type JoinKeyFuzzySuggestWithIdentity = JoinKeyFuzzySuggest & {
  matchingSessionId?: string;
  runId?: string;
  evidenceRevision?: number;
};

export function joinKeyFuzzySuggest(
  workspace: Workspace,
  hostQueryId: string,
  joinStepIndex: number,
  connections: ConnectionDef[] = [],
  sources: SourceDef[] = [],
  /** Per-column Suggest when Join has multiple ON keys (ADR-0024). */
  keyIndex?: number | null,
  /** Composite-map mode: Join key indices forming From + which slot is fuzzy. */
  composite?: { indices: number[]; fuzzySlot: number } | null,
  projectRef?: ProjectRefContext,
  tuple?: JoinTupleRequest,
  matchingSessionId?: string,
): Promise<JoinKeyFuzzySuggestWithIdentity> {
  return invoke("join_key_fuzzy_suggest", {
    workspace,
    hostQueryId,
    joinStepIndex,
    connections,
    sources,
    ...(tuple ? { tuple } : {}),
    ...(keyIndex != null ? { keyIndex } : {}),
    ...(composite
      ? {
          compositeIndices: composite.indices,
          compositeFuzzySlot: composite.fuzzySlot,
        }
      : {}),
    ...(matchingSessionId ? { matchingSessionId } : {}),
    ...projectRefArgs(projectRef),
  });
}

/** ADR-0051: Host re-acquires Basic inputs and materializes exact selected tuples. */
export function matchingVerifyJoinTuples(args: {
  workspace: Workspace; hostQueryId: string; joinStepIndex: number;
  connections: ConnectionDef[]; sources: SourceDef[]; projectRef?: ProjectRefContext;
  verification: {
    sessionId: string; runId: string; semanticRevision: number; expectedSemanticRevision: number;
    evidenceRevision: number;
    decisions: { candidateId: string; sourceParts: (string | null)[]; outputValues: (string | null)[];
      runId: string; evidenceRevision: number }[];
  };
}): Promise<MatchingJoinTuplesVerified> {
  const { projectRef, ...rest } = args;
  return invoke("matching_verify_join_tuples", { ...rest, tuple: {}, ...projectRefArgs(projectRef) });
}

export function matchingAuthorizeJoinSave(
  args: import("@dwhforge/contracts").MatchingAuthorizeJoinSaveArgs,
): Promise<import("@dwhforge/contracts").MatchingAuthorizeJoinSaveResult> {
  return invoke("matching_authorize_join_save", args);
}

export function matchingAuthorizeBasicSave(
  args: import("@dwhforge/contracts").MatchingAuthorizeBasicSaveArgs,
): Promise<import("@dwhforge/contracts").MatchingAuthorizeJoinSaveResult> {
  return invoke("matching_authorize_basic_save", args);
}

export function matchingAutoEligible(
  args: import("@dwhforge/contracts").MatchingAutoEligibleArgs,
): Promise<import("@dwhforge/contracts").MatchingAutoEligibleResult> {
  return invoke("matching_auto_eligible", args);
}

export function matchingBasicAutoEligible(
  args: import("@dwhforge/contracts").MatchingBasicAutoEligibleArgs,
): Promise<import("@dwhforge/contracts").MatchingAutoEligibleResult> {
  return invoke("matching_basic_auto_eligible", args);
}

export type LlmConfig = {
  base_url: string;
  model: string;
  api_key_set: boolean;
};

export type LlmChatMessage = {
  role: "system" | "user" | "assistant";
  content: string;
};

export function getLlmConfig(): Promise<LlmConfig> {
  return invoke("get_llm_config");
}

export function setLlmConfig(input: {
  baseUrl: string;
  model: string;
  apiKey?: string;
  clearApiKey?: boolean;
}): Promise<LlmConfig> {
  return invoke("set_llm_config", {
    baseUrl: input.baseUrl,
    model: input.model,
    apiKey: input.apiKey,
    clearApiKey: input.clearApiKey ?? false,
  });
}

export function llmChat(
  messages: LlmChatMessage[],
): Promise<{ content: string }> {
  return invoke("llm_chat", { messages });
}

export type KeyMapSyncResult = {
  updated_maps: number;
  created_maps: number;
  seed_files: string[];
};

export function syncKeyMapsFromExport(
  workspace: Workspace,
  exportPath: string,
): Promise<{ workspace: Workspace; result: KeyMapSyncResult }> {
  return invoke("sync_key_maps_from_export", { workspace, exportPath });
}

export function pushKeyMapToExport(
  exportPath: string,
  keyMap: import("../types/pipeline").KeyMapDef,
): Promise<{ path: string }> {
  return invoke("push_key_map_to_export", { exportPath, keyMap });
}

/** Delete seeds/map_*.csv (+ manifest entry) so seed→KeyMap sync does not recreate the map. */
export function removeKeyMapFromExport(
  exportPath: string,
  mapId: string,
): Promise<{ path: string | null }> {
  return invoke("remove_key_map_from_export", { exportPath, mapId });
}

/** Engine KeyMap write receipt (ADR-0056 Z4 — no Host Dto wrapper). */
export type KeyMapWriteResult = import("@dwhforge/contracts").KeyMapWriteResult;

/** Shim → @dwhforge/application (ADR-0055). */
import type {
  KeyMapDirtyBaseline,
  KeyMapDirtyDelta,
} from "@dwhforge/application";
export type { KeyMapDirtyBaseline, KeyMapDirtyDelta };

export function writeKeyMap(
  keyMap: import("../types/pipeline").KeyMapDef,
  connectionString: string,
  expectedContentHash?: string | null,
  delta?: KeyMapDirtyDelta | null,
  importRegistry?: import("./pgImport").PgImportRegistry | null,
): Promise<KeyMapWriteResult> {
  // Pass project.pg_import as-is (including null/undefined). Host refuses
  // omitted registry; do not invent an empty permissive object.
  return invoke(
    "write_key_map",
    keyMapWhArgs({
      keyMap,
      connectionString,
      expectedContentHash,
      delta,
      importRegistry,
    }),
  );
}

export function readKeyMap(
  keyMap: import("../types/pipeline").KeyMapDef,
  connectionString: string,
  opts?: {
    limit?: number;
    offset?: number;
    fromPrefix?: string;
    /**
     * Exact From-tuple equality (Confirm baselines). Not a prefix page —
     * absence in the result means the key is absent in WH for that batch.
     */
    fromExact?: string[][];
  },
): Promise<KeyMapReadResult> {
  return invoke(
    "read_key_map",
    keyMapWhArgs({
      keyMap,
      connectionString,
      limit: opts?.limit,
      offset: opts?.offset,
      fromPrefix: opts?.fromPrefix,
      fromExact: opts?.fromExact,
    }),
  );
}

export interface ExportResult {
  path: string;
  files: string[];
  dbt_parse_ok: boolean;
  dbt_parse_log: string;
}

export function exportDbt(
  pipelineName: string,
  workspace: Workspace,
  outputDir: string,
  dbtTarget: DbtTarget = "v1",
  targetDialect: WarehouseDialect = "duckdb",
  connections: ConnectionDef[] = [],
  executionEngine?: WarehouseDialect,
  destinationKind?: WarehouseDialect,
  destinationConnectionId?: string,
  destinationSchema?: string,
  outputs?: string[],
  /** UI progress: write files only; call `parseExport` as a second phase. */
  skipParse?: boolean,
  sources: SourceDef[] = [],
  projectRef?: ProjectRefContext,
): Promise<ExportResult> {
  const ref = projectRefArgs(projectRef);
  return invoke("export_dbt", {
    pipelineName,
    workspace,
    outputDir,
    dbtTarget,
    targetDialect,
    connections,
    sources,
    executionEngine: executionEngine ?? targetDialect ?? ref.executionEngine,
    destinationKind: destinationKind ?? targetDialect,
    destinationConnectionId,
    destinationSchema: destinationSchema?.trim() || "public",
    outputs: outputs ?? [],
    skipParse: skipParse ?? false,
    projectFile: ref.projectFile,
    projectUid: ref.projectUid,
    references: ref.references,
    connectionBindings: ref.connectionBindings,
  });
}

/** Env for generated profiles (`DWH_PG_DSN` / `DWH_PG_PASSWORD`) from destination PG connection. */
export function dbtEnvFromConnections(
  connections: ConnectionDef[],
  destinationConnectionId?: string,
): Record<string, string> {
  const preferred = destinationConnectionId?.trim();
  const conn =
    (preferred
      ? connections.find((c) => c.id === preferred)
      : undefined) ??
    connections.find((c) => c.kind === "postgres");
  const dsn = conn?.postgres?.connection_string?.trim();
  if (!dsn) return {};
  const env: Record<string, string> = { DWH_PG_DSN: dsn };
  const m = dsn.match(/^postgres(?:ql)?:\/\/[^:]+:([^@]+)@/i);
  if (m?.[1]) env.DWH_PG_PASSWORD = m[1];
  return env;
}

export function parseExport(
  exportPath: string,
  connections: ConnectionDef[] = [],
  destinationConnectionId?: string,
): Promise<{
  ok: boolean;
  log: string;
}> {
  return invoke("parse_export", {
    path: exportPath,
    env: dbtEnvFromConnections(connections, destinationConnectionId),
    connections,
    destinationConnectionId,
  });
}

export function buildExport(
  exportPath: string,
  connections: ConnectionDef[] = [],
  destinationConnectionId?: string,
): Promise<{
  ok: boolean;
  log: string;
}> {
  return invoke("build_export", {
    path: exportPath,
    env: dbtEnvFromConnections(connections, destinationConnectionId),
    connections,
    destinationConnectionId,
  });
}

export function listExportTree(path: string): Promise<string[]> {
  return invoke("list_export_tree", { path });
}

export type DemoWorkspaceName =
  | "sales"
  | "union"
  | "sql"
  | "right"
  | "keymap"
  | "keymap_crosswalk"
  | "keymap_dual"
  | "keymap_codes"
  | "keymap_hop"
  | "keymap_offer"
  | "keymap_pg"
  | "keymap_pg_dual"
  | "keymap_pg_seed"
  | "keymap_ref"
  | "keymap_mixed"
  | "keymap_parquet"
  | "recon_ship_sales";

export function loadDemoWorkspace(
  name: DemoWorkspaceName | string,
): Promise<Workspace> {
  return invoke("load_demo_workspace", { name });
}

export function listHelpLabs(): Promise<
  import("../help/labCatalog").HelpLabCard[]
> {
  return invoke("list_help_labs", {});
}

export function loadSampleWorkspace(): Promise<Workspace> {
  return loadDemoWorkspace("sales");
}

export interface PostgresObject {
  schema: string;
  name: string;
  kind: string;
}

export interface PostgresColumn {
  name: string;
  data_type: string;
  is_nullable: boolean;
  ordinal_position: number;
  /** IDENTITY / serial-like — wizard excludes by default (ADR-0022). */
  is_autogenerated?: boolean;
}

export function listPostgresObjects(
  connectionString: string,
): Promise<PostgresObject[]> {
  return invoke("list_postgres_objects", {
    connectionString,
  });
}

export function describePostgresObject(
  connectionString: string,
  schema: string,
  tableName: string,
): Promise<PostgresColumn[]> {
  return invoke("describe_postgres_object", {
    connectionString,
    schema,
    tableName,
  });
}

export function testPostgresConnection(
  connectionString: string,
): Promise<void> {
  return invoke("test_postgres_connection", { connectionString }).then(() => undefined);
}

export function pgImportFingerprint(project: Project): Promise<{ fingerprint: string }> {
  return invoke("pg_import_fingerprint", { project });
}

export function scanPostgresImport(
  args: import("@dwhforge/contracts").PgImportScanArgs,
): Promise<import("@dwhforge/contracts").PgImportScanHit[]> {
  return invoke("scan_postgres_import", args);
}

export function diagnosePostgresMapping(
  args: import("@dwhforge/contracts").PgImportDiagnoseArgs,
): Promise<import("@dwhforge/contracts").MappingKeyDiagnosis> {
  return invoke("diagnose_postgres_mapping", args);
}

export function commitPgImport(
  args: import("@dwhforge/contracts").PgImportCommitArgs,
): Promise<import("@dwhforge/contracts").PgImportOutcome> {
  return invoke("commit_pg_import", args);
}

export type ReferenceState =
  | "ready"
  | "update_available"
  | "missing"
  | "identity_mismatch"
  | "incompatible_format"
  | "invalid_dependency_graph";

export type ReferenceStatus = {
  reference_id: string;
  state: ReferenceState;
  message: string;
};

export function referenceStatuses(
  projectFile: string,
  references: ProjectReference[],
): Promise<ReferenceStatus[]> {
  return invoke("reference_statuses", {
    projectFile,
    references,
  });
}

export function makeProjectReference(
  projectFile: string,
  ownerFile: string,
  alias: string,
): Promise<ProjectReference> {
  return invoke("make_project_reference", {
    projectFile,
    ownerFile,
    alias,
  });
}

export function relinkReference(
  projectFile: string,
  reference: ProjectReference,
  ownerFile: string,
): Promise<ProjectReference> {
  return invoke("relink_reference", {
    projectFile,
    reference,
    ownerFile,
  });
}

export function refreshReference(
  project: Project,
  referenceId: string,
  projectFile?: string | null,
): Promise<ProjectReference> {
  const file = projectFile?.trim();
  const uid = project.project_uid?.trim();
  if (!file) {
    return Promise.reject(new Error("refresh_reference requires a saved project file"));
  }
  if (!uid) {
    return Promise.reject(new Error("refresh_reference requires project_uid"));
  }
  return invoke("refresh_reference", {
    projectFile: file,
    projectUid: uid,
    referenceId,
    references: project.references ?? [],
    connectionBindings: project.connection_bindings ?? [],
    workspace: project.workspace,
    sources: project.sources,
    connections: project.connections,
    executionEngine: project.execution_engine ?? project.target_dialect,
  });
}

export function referenceConsumers(
  workspace: Workspace,
  referenceId: string,
): Promise<string[]> {
  return invoke("reference_consumers", { workspace, referenceId });
}

export type CopiedObject =
  | { kind: "query"; query: QueryDef }
  | { kind: "mapping"; key_map: KeyMapDef };

/** Absolutize paths, bind connections, rewrite deps (ADR-0025). */
export function copyReferencedObject(
  projectFile: string,
  references: ProjectReference[],
  referenceId: string,
  kind: ObjectKind,
  objectId: string,
  newLocalId: string,
  newName: string,
  opts?: {
    connectionBindings?: ConnectionBinding[];
    connections?: ConnectionDef[];
    executionEngine?: WarehouseDialect;
  },
): Promise<CopiedObject> {
  return invoke("copy_referenced_object", {
    projectFile,
    references,
    connectionBindings: opts?.connectionBindings ?? [],
    connections: opts?.connections ?? [],
    executionEngine: opts?.executionEngine,
    referenceId,
    kind,
    objectId,
    newLocalId,
    newName,
  });
}

/** Load a project file. Pass `remember: true` for Open / Restore (session MRU). */
export function loadProject(
  path: string,
  opts?: { remember?: boolean },
): Promise<import("@dwhforge/contracts").ProjectContext> {
  return hostOps.loadProject(path, opts?.remember);
}

export function getLastProjectPath(): Promise<string | null> {
  return invoke("get_last_project_path");
}

export interface LlmSettings {
  base_url: string;
  model: string;
  /** Always empty from get_app_settings. The key stays in settings.json. */
  api_key?: string;
}

/** Host-owned app settings (generated from Rust `settings_io::AppSettings`). */
export type AppSettings = HostAppSettings;

export const RECENT_PROJECTS_MAX = 10;

/** Move `path` to front of MRU (deduped, capped). */
export function pushRecentProject(
  recent: string[] | undefined,
  path: string,
): string[] {
  const abs = path.trim();
  if (!abs) return recent ?? [];
  const rest = (recent ?? []).filter((p) => p !== abs);
  return [abs, ...rest].slice(0, RECENT_PROJECTS_MAX);
}

export function getAppSettings(): Promise<AppSettings> {
  return invoke("get_app_settings");
}

export function setAppSettings(settings: AppSettings): Promise<void> {
  return invoke("set_app_settings", { settings }).then(() => undefined);
}

export type DbtSetupStatus = {
  found: boolean;
  dbtPath?: string | null;
  pythonOk: boolean;
  pythonPath?: string | null;
  suggestedVenv: string;
  dismissed: boolean;
};

export type DbtInstallResult = {
  venvPath: string;
  dbtPath: string;
  versionLine: string;
};

export type DbtInstallScript = {
  shell: string;
  script: string;
  suggestedVenv: string;
};

export function dbtSetupStatus(): Promise<DbtSetupStatus> {
  return invoke("dbt_setup_status");
}

export function dbtInstallScript(): Promise<DbtInstallScript> {
  return invoke("dbt_install_script");
}

/** Create ~/.dwhforge-query/dbt-venv and pip-install dbt (may take minutes). */
export function installDbtVenv(): Promise<DbtInstallResult> {
  return invoke("install_dbt_venv");
}

/** App-global Connections (shells + secrets under ~/.dwhforge-query/). */
export function getGlobalConnections(): Promise<ConnectionDef[]> {
  return invoke("get_global_connections");
}

export function setGlobalConnections(
  connections: ConnectionDef[],
): Promise<void> {
  return invoke("set_global_connections", { connections }).then(() => undefined);
}

/** Electron dialog helpers. */
export function openDialog(opts?: {
  multiple?: boolean;
  directory?: boolean;
  filters?: { name: string; extensions: string[] }[];
}): Promise<string | string[] | null> {
  return getHostPlatform().open(opts);
}

export function saveDialog(opts?: {
  defaultPath?: string;
  filters?: { name: string; extensions: string[] }[];
}): Promise<string | null> {
  return getHostPlatform().save(opts);
}

export function revealItemInDir(path: string): Promise<void> {
  return getHostPlatform().revealItemInDir(path);
}

export type WindowAction =
  | "zoom-in"
  | "zoom-out"
  | "zoom-reset"
  | "toggle-fullscreen"
  | "close";

/** Electron window chrome (zoom / fullscreen / close). No-op if bridge lacks API. */
export function windowAction(action: WindowAction): Promise<void> {
  const dwh = getHostPlatform();
  if (!dwh?.windowAction) return Promise.resolve();
  return dwh.windowAction(action).then(() => undefined);
}

export type KeyMapMatchSource = {
  query_id: string;
  key_column: string;
  label_column?: string | null;
};

export type KeyMatchOptions = { score_cutoff: number; ambiguity_gap: number };
export type KeyMapFuzzySuggest = {
  left_rows: number;
  right_rows: number;
  unmatched: number;
  ambiguous: number;
  seconds: number;
  options: KeyMatchOptions;
  candidate_limited: boolean;
  suggestions: FuzzyPair[];
};

export function keyMapFuzzySuggest(
  workspace: Workspace,
  connections: ConnectionDef[],
  left: KeyMapMatchSource,
  right: KeyMapMatchSource,
  options: KeyMatchOptions,
): Promise<KeyMapFuzzySuggest> {
  const source = (value: KeyMapMatchSource) => {
    const label = value.label_column?.trim();
    return label
      ? { query_id: value.query_id, key_column: value.key_column, label_column: label }
      : { query_id: value.query_id, key_column: value.key_column };
  };
  return invoke("key_map_fuzzy_suggest", {
    workspace, connections, left: source(left), right: source(right), options,
  });
}

/** ADR-0044 / ADR-0056 Z3 — generated MatchingCapsDto. */
export type { MatchingCapsDto as MatchingCaps } from "@dwhforge/contracts";
import type { MatchingCapsDto } from "@dwhforge/contracts";

export function matchingCaps(): Promise<MatchingCapsDto> {
  return invoke("matching_caps", {});
}

/** ADR-0051: re-exported from Application (ADR-0055). */
import type {
  MatchingJoinSnapshot,
  MatchingAcquireJoinArgs,
  MatchingJoinLookupResult,
} from "@dwhforge/application/matching/joinSnapshot";
export type {
  MatchingJoinSnapshot,
  MatchingAcquireJoinArgs,
  MatchingJoinLookupResult,
};
export function matchingLookupJoinCandidates(args: MatchingAcquireJoinArgs & { lookup: {
  runId: string; evidenceRevision: number; sourceParts: string[]; page: MatchingLookupPage;
} }): Promise<MatchingJoinLookupResult> { return invoke("matching_lookup_join_candidates", args); }

export function matchingAcquireJoin(args: MatchingAcquireJoinArgs): Promise<MatchingJoinSnapshot> {
  return invoke("matching_acquire_join", args);
}
export function matchingVerifyJoinCandidates(args: MatchingAcquireJoinArgs & {
  verification: {
    expectedSemanticRevision: number;
    runId: string;
    evidenceRevision: number;
    decisions: MatchingJoinVerifyDecision[];
  };
}): Promise<MatchingJoinVerified> {
  return invoke("matching_verify_join_candidates", args);
}

/** Evict process-local Matching run evidence (tab close / project close / cancel). */
export function matchingRunCacheEvict(
  args: MatchingRunCacheEvictArgs,
): Promise<{ ok: boolean; cachedRuns: number; cachedBytes: number }> {
  return invoke("matching_run_cache_evict", args);
}

export function matchingRetrieve(
  args: MatchingRetrieveRequest,
): Promise<MatchingRetrieveResult> {
  return invoke("matching_retrieve", args);
}

export function matchingValidateLlmIntake(
  args: MatchingLlmIntakeArgs,
): Promise<MatchingCandidate> {
  return invoke("matching_validate_llm_intake", args);
}

/** Register expansion targets from Host run-cache acquisition evidence (no TS fabrication). */
export function matchingRegisterRunCandidates(
  args: import("@dwhforge/contracts").MatchingRegisterRunCandidatesArgs,
): Promise<import("@dwhforge/contracts").MatchingRegisterRunCandidatesResult> {
  return invoke("matching_register_run_candidates", args);
}

export function matchingAcceptDraft(
  args: MatchingDraftAcceptArgs,
): Promise<MatchingDraftAcceptResult> {
  return invoke("matching_accept_draft", args);
}

export function matchingPlanCommit(
  args: MatchingPlanCommitArgs,
): Promise<MatchingPlanCommitResult> {
  return invoke("matching_plan_commit", args);
}
