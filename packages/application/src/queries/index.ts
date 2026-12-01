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
} from "./service";
export { QUALITY_JOIN } from "./qualityIds";
export { resolveQueryDestination, type QueryDestination, type OpenQueryOptions } from "./queryNavigation";
export { pairsToOn, type JoinKeyPair } from "./joinKeys";
export { projectGraph, upstreamClosure, reverseClosure } from "./graphAuthority";
export {
  GraphEvidenceError, createGraphEvidenceStore, ensureGraphEvidence, peekGraphEvidence, requireGraphEvidence,
  bindGraphEvidence, isGraphEvidenceFor, assertGraphEvidence, upstreamOf, stepEdges, basisFor,
  directUpstreamIds, walkUpstreamFromProjection,
  type GraphEvidenceRequest, type GraphEvidenceStore,
} from "./graphEvidence";
