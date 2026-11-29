/** @dwhforge/application — deliberate public surface (ADR-0055). */
export type { HostClient } from "./ports/hostClient";
export * from "./models/pipeline";
export * from "./models/pgImport";
export type { KeyMapDirtyBaseline, KeyMapDirtyDelta, KeyMapRowId } from "./mappings/dirtyDelta";
export { validFromIdentity, keyMapRowIdentityKey } from "./mappings/dirtyDelta";
export {
  createQueryEditingService,
  type QueryEditingService,
  type QueryEditResult,
  type QueryEditError,
  type QuerySelection,
  appendStep,
  applyJoin,
  deriveQuery,
  moveStep,
  prepareRemoveQuery,
  removeEdge,
  removeQuery,
  removeStep,
  replaceStep,
  directUpstreamQueryIds,
  extractQueryPlaceholders,
  QUALITY_JOIN,
  resolveQueryDestination,
  type QueryDestination,
  type OpenQueryOptions,
  pairsToOn,
  type JoinKeyPair,
} from "./queries/index";

export { createApplication, type Application, type ApplicationOptions } from "./createApplication";
export {
  createHostOperations,
  projectRefContext,
  type HostOperations,
  type ProjectRefContext,
  type PreviewWorkspaceOpts,
} from "./rpc/hostOperations";
export { createInvoker, type Invoker } from "./rpc/createInvoker";
export {
  HostRpcError,
  unpackInvokeReply,
  isTransportEnvelope,
  normalizeHostReject,
  isHostRpcError,
  isHostCancelled,
  isHostConflict,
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
