/** Matching workspace session (ADR-0044) — in-process only until persistence ADR. */
import type { JoinNavigationTarget } from "./navigationTypes";
import type { JoinTupleReport } from "./hostTypes";
import type { TupleBatchCommitReceipt } from "../lib/joinLensBatchCommit";
import type {
  MatchingDecisionKind,
  MatchingFieldRole,
  MatchingFinalDiffRow as HostMatchingFinalDiffRow,
  MatchingPlan,
  MatchingPlanComparison,
  MatchingProposalState,
  MatchingProvenance,
  MatchingScopeKind,
} from "@dwhforge/contracts";

export type MatchingTuple = (string | null)[];
export type MatchingEdge = {
  candidateId: string;
  metric: "join_tuple_similarity" | "contextual";
  score: number | null;
  fieldScores: (number | null)[];
  origins: MatchingProvenance[];
  rationale?: string;
};
export type MatchingJoinBinding = {
  readonly projectIdentity: string;
  readonly contextFingerprint: string;
  readonly hostQueryId: string;
  readonly joinStepIndex: number;
  readonly leftOn: readonly string[];
  readonly rightOn: readonly string[];
  readonly rightQueryId: string;
};
export type MatchingBasicRun = {
  id: string;
  evidenceRevision: number;
  scoreCutoff: number;
  /** Immutable producer evidence, never a decision ledger. */
  report: JoinTupleReport;
};

/** Plan shape is the generated MatchingPlan (ADR-0056 Z3); draft alias for session shell. */
export type {
  MatchingScopeKind,
  MatchingFieldRole,
  MatchingPlanComparison,
  MatchingProposalState,
  MatchingDecisionKind,
  MatchingProvenance,
};
export type MatchingPlanDraft = MatchingPlan;

/**
 * Session/review candidate — UI composition over generated contracts:
 * materializable fields from `MatchingCandidate`, observational from
 * `MatchingCandidateObservation` / score edges; plus nullable display tuples.
 * Do not maintain parallel domain IR — prefer contracts for wire-equivalent fields.
 */
export type MatchingCandidateView = {
  candidateId: string;
  targetId: string;
  outputValues: MatchingTuple;
  identityParts?: MatchingTuple;
  occurrences?: number;
  runId?: string;
  /** Display fields for detail panel */
  fields: Record<string, string | null>;
  evidenceRevision: number;
};

export type MatchingEvidenceNote = {
  field: string;
  note: string;
};

/**
 * Session/review proposal — nullable mapKey + evidence UI.
 * Not interchangeable with wire `MatchingProposal` (string mapKey, no evidence notes).
 */
export type MatchingProposalView = {
  proposalId: string;
  mapKey: MatchingTuple;
  sourceValues: Record<string, string | null>;
  affectedSourceRows: number;
  proposedCandidateId: string | null;
  alternativeCandidateIds: string[];
  state: MatchingProposalState;
  /** Producer status; Basic review status is derived from the ledger. */
  suggestionState?: MatchingProposalState;
  provenance: MatchingProvenance;
  semanticPlanRevision: number;
  evidenceRevision: number;
  searchIncomplete: boolean;
  evidence: MatchingEvidenceNote[];
  edges?: MatchingEdge[];
  /** Source/run-bound manual lookup evidence, never another decision ledger. */
  manualLookups?: Record<string, { text: string; offset: number }>;
  coverage?: {
    sourceTotal: number | null; sourceRetrieved: number; sourceTruncated: boolean;
    rightTotal: number | null; rightRetrieved: number; rightTruncated: boolean;
    competitorsScored: number; competitorsUnknown: number; shortlistOmitted: number;
    promptOmitted?: number;
  };
  runId?: string;
  userTouched?: boolean;
};

/**
 * Session decision ledger entry — nullable mapKey + UI origin metadata.
 * Wire `MatchingDecision` is the host-gated subset (string mapKey, no bulk origin).
 */
export type MatchingDecisionView = {
  mapKey: MatchingTuple;
  kind: MatchingDecisionKind;
  candidateId: string | null;
  proposalId: string;
  expectedSemanticRevision: number;
  expectedEvidenceRevision?: number;
  expectedRunId?: string;
  revision?: number;
  origin?: "review" | "high_confidence_bulk" | "reviewed_bulk";
  bulkToken?: string;
};

/**
 * Session run metrics with nested caps (UI layout).
 * Wire `MatchingRunMetrics` is flat host retrieve metrics — not a duplicate domain model.
 */
export type MatchingRunMetrics = {
  mode: "trial" | "mass";
  keysRequested: number;
  keysProcessed: number;
  keysUnprocessed: number;
  candidatesScored: number;
  llmCalls: number;
  llmRetries: number;
  durationMs: number;
  stopReason: "complete" | "budget" | "cancelled" | "universe_cap" | null;
  caps: {
    keyCap: number;
    shortlistPerKey: number;
    llmPerKey: number;
    maxLlmCalls: number;
    localUniverse: number;
  };
};

export type MatchingReviewFilter =
  | "needs_decision"
  /** Fuzzy + high-confidence LLM proposals — combined outcome before Save. */
  | "ready"
  | "ambiguous"
  | "incomplete_search"
  | "confirmed"
  /** Written into the Mapping this session. */
  | "saved"
  | "stale"
  | "all";

/** Generated Host FinalDiff row — no parallel handwritten domain IR. */
export type MatchingFinalDiffRow = HostMatchingFinalDiffRow;

export type MatchingTabSession = {
  id: string;
  title: string;
  /** In-process data origin; demo never authorizes a Mapping write. */
  executionMode: "live" | "demo";
  targetMapId?: string;
  entry: "lens" | "mapping" | "query";
  scope: MatchingScopeKind;
  joinBinding?: MatchingJoinBinding;
  basicRun?: MatchingBasicRun;
  /** Basic is the easy default. Advanced is enabled only by explicit plan confirmation. */
  matchingMode?: "basic" | "advanced";
  advancedRun?: {
    id: string; evidenceRevision: number;
    snapshot: import("./joinSnapshot").MatchingJoinSnapshot;
    request: Pick<import("./joinSnapshot").MatchingAcquireJoinArgs, "mode" | "scope" | "sourceParts" | "allowExpand" | "llmBudgetRemaining">;
  };
  advancedSettings?: { expand: boolean; rank: boolean };
  commitLifecycle?:
    | { status: "pending"; runId: string }
    | { status: "acknowledged"; runId: string; receipt: TupleBatchCommitReceipt }
    | { status: "stale"; reason: string };
  lensCtx?: {
    /** Captured once on entry, never rebound to the current canvas selection. */
    navigationTarget?: JoinNavigationTarget | null;
    hostQueryId: string;
    joinStepIndex: number;
    leftOn: string[];
    rightOn: string[];
    rightQueryId: string;
    /** Prefer FromQuery parent (e.g. pos_invoices), not the dirty Join query. */
    leftSourceQueryId?: string;
    sourceColumns?: string[];
    targetColumns?: string[];
  };
  /** Query ids for Source/Target combos (workspace). */
  queryOptions?: string[];
  instructionText: string;
  plan: MatchingPlanDraft | null;
  candidates: MatchingCandidateView[];
  proposals: MatchingProposalView[];
  decisions: MatchingDecisionView[];
  /** Map baseline at prepare (From token → outputs) — wire MatchingMapRowSnapshot shape. */
  mapBaseline: { fromParts: string[]; outputValues: string[] }[];
  mapLive: { fromParts: string[]; outputValues: string[] }[];
  /** Host authorize / Review Changes FinalDiff (SoT). */
  hostFinalDiff?: MatchingFinalDiffRow[];
  /** Host auto-eligible proposal ids (Basic or Advanced). */
  hostAutoEligibleIds?: string[];
  /** Last Host merge blocked reason from authorize preview. */
  hostBlockedReason?: string | null;
  runMetrics: MatchingRunMetrics | null;
  reviewFilter: MatchingReviewFilter;
  selectedProposalId: string | null;
  pageIndex: number;
  pageSize: number;
  hasUnsavedDecisions: boolean;
  chatCollapsed: boolean;
  /** Explicit replace agreements for keys (joined with \0) */
  explicitReplaceKeys: string[];
  llmPermissionGranted: boolean;
  generation: number;
};

export function newMatchingSessionId(): string {
  return `match_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 8)}`;
}

export function mapKeyToken(parts: readonly (string | null)[]): string {
  return JSON.stringify(parts);
}

/** Existing Mapping/contextual wire is string-only. Refuse, never coerce NULL. */
export function requireStringTuple(parts: MatchingTuple): string[] {
  if (parts.some(p => p === null)) throw new Error("NULL tuple parts cannot be written to Mapping.");
  return parts as string[];
}

export function requireStringFields(fields: Record<string, string | null>): Record<string, string> {
  if (Object.values(fields).some(v => v === null)) throw new Error("NULL contextual fields are not supported by this producer.");
  return fields as Record<string, string>;
}

export function emptyMatchingSession(
  partial: Omit<
    MatchingTabSession,
    | "executionMode"
    | "candidates"
    | "proposals"
    | "decisions"
    | "mapBaseline"
    | "mapLive"
    | "runMetrics"
    | "reviewFilter"
    | "selectedProposalId"
    | "pageIndex"
    | "pageSize"
    | "explicitReplaceKeys"
    | "llmPermissionGranted"
    | "generation"
  >,
): MatchingTabSession {
  return {
    ...partial,
    executionMode: "live",
    candidates: [],
    proposals: [],
    decisions: [],
    mapBaseline: [],
    mapLive: [],
    runMetrics: null,
    reviewFilter: "needs_decision",
    selectedProposalId: null,
    pageIndex: 0,
    pageSize: 50,
    explicitReplaceKeys: [],
    llmPermissionGranted: false,
    generation: 0,
  };
}
