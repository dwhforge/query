/** @dwhforge/application — deliberate public surface (ADR-0055). */
export type { HostClient } from "./ports/hostClient";
export * from "./models/pipeline";
export * from "./models/pgImport";
export type { KeyMapDirtyBaseline, KeyMapDirtyDelta } from "./mappings/dirtyDelta";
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
