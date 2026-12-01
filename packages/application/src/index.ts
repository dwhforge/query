/** @dwhforge/application — deliberate public surface (ADR-0055). */
export type { HostClient } from "./ports/hostClient";
export * from "./models/pipeline";
export * from "./models/pgImport";
export type { KeyMapDirtyBaseline, KeyMapDirtyDelta, KeyMapRowId } from "./mappings/dirtyDelta";
export { validFromIdentity, keyMapRowIdentityKey } from "./mappings/dirtyDelta";
export {
  createQueryEditingService,
  acceptQueryEditResult,
  type QueryEditAcceptance,
  type QueryEditingService,
  type QueryEditResult,
  type QueryEditError,
  type QueryEditOp,
  type QuerySelection,
  type QueryRemovalConsequence,
  type PrepareRemoveQueryResult,
  QUALITY_JOIN,
  resolveQueryDestination,
  type QueryDestination,
  type OpenQueryOptions,
  pairsToOn,
  type JoinKeyPair,
  projectGraph,
  upstreamClosure,
  reverseClosure,
  GraphEvidenceError,
  createGraphEvidenceStore,
  bindGraphEvidence,
  isGraphEvidenceFor,
  assertGraphEvidence,
  upstreamOf,
  stepEdges,
  basisFor,
  directUpstreamIds,
  walkUpstreamFromProjection,
  type GraphEvidenceRequest,
  type GraphEvidenceStore,
} from "./queries/index";

export {
  createMappingService,
  acceptMappingResult,
  commitMappingProjectEdit,
  STALE_MAPPING_RESULT,
  type MappingService,
  type AppliedMap,
  type MappingCommitPolicy,
  type MappingCommitAccept,
  type Refused as MappingRefusal,
} from "./mappings/mappingHost";

export { createApplication, type Application, type ApplicationOptions } from "./createApplication";
export {
  createHostOperations,
  projectRefContext,
  projectRefArgs,
  type HostOperations,
  type ProjectRefContext,
  type PreviewWorkspaceOpts,
} from "./rpc/hostOperations";
export { createInvoker } from "./rpc/createInvoker";
export type { TypedInvoker, WireInvoke, HostCommandName, HostCommandRequest, HostCommandResponse } from "./rpc/typedInvoke";
export { checkHostApiCompat, assertHostApiCompatible, HostApiMismatchError } from "./rpc/hostApiCompat";
export {
  HostRpcError,
  unpackInvokeReply,
  normalizeHostReject,
  isHostRpcError,
  isHostCancelled,
  isHostConflict,
  isHostNotFound,
  isHostPermissionDenied,
  type InvokeReply,
} from "./rpc/hostRpc";
export { saveProjectArgs, keyMapWhArgs } from "./rpc/hostArgs";
export {
  evaluateSet,
  compareSetEvaluations,
  setTupleKey,
  type SetEvaluation,
  type SetEvaluationInput,
  type SetEvaluationRow,
  type EvaluationOutcome,
  type EvaluationComparison,
} from "./matching/setEvaluation";
export {
  estimateAcquiredEvaluation,
  validateEstimateSamplePercent,
  DEFAULT_ESTIMATE_SAMPLE_PERCENT,
} from "./matching/estimateSampling";
export * from "./matching/abortable";
export * from "./matching/cascade";
export * from "./matching/attributeSuggestions";
export {
  projectFingerprint,
  labProject,
  replaceProject,
  type SwitchDecision,
  type ReplacementState,
} from "./projects/lifecycle";
export {
  projectContext,
  contextProject,
  contextRootPath,
  type ProjectContext,
} from "./projects/openContext";
