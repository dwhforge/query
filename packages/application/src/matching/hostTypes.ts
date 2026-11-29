/**
 * Matching / Suggest wire shapes used by Application workflows (ADR-0055 / ADR-0056 Z3).
 * Prefer generated `@dwhforge/contracts` — this module re-exports for call-site stability.
 */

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
  MatchingPlan as DatasetMatchingPlan,
  MatchingPlan,
  MatchingRetrieveRequest,
  MatchingRetrieveResult,
  KeyMapReadResult,
  MatchingLookupPage,
  MatchingJoinVerifyDecision,
  MatchingJoinVerified,
  DatasetMatchingRequest,
  DatasetMatchingEstimate,
  DatasetMatchingRun,
  DatasetMatchRow,
  DatasetMatchingPage,
  DatasetReviewRequest,
  DatasetReviewStats,
  DatasetApprovedMappingPage,
  DatasetApprovedMappingRow,
  DatasetMatchingComparison,
  MatchingCheckpoint,
  MatchingCheckpointPlan,
  MatchingProgressSummary,
  MatchingProgressArgs,
  MatchingProgressListArgs,
  MatchingDatasetPageArgs,
  MatchingPublishSourceArgs,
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
  MatchingMergeItem,
  MatchingMergeOutcome,
  MaterializedDecision,
  LlmIntakeRequest,
  MatchingCandidate,
  MatchingProposal,
  MatchingDecision,
  MatchingMapRowSnapshot,
  MatchingProvenance,
  MatchingProposalState,
  MatchingDecisionKind,
  MatchingConfirmMode,
  MatchingRunCacheEvictArgs,
} from "@dwhforge/contracts";

/** Structured outcome of Save (local AST always written; external sync varies). */
export type KeyMapSaveResult = {
  local: "saved";
  external: "synced" | "skipped" | "conflict" | "error" | "none";
  message: string;
  contentHash?: string;
};
