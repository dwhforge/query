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
  MatchingRetrieveResult,
  KeyMapReadResultDto as KeyMapReadResult,
} from "@dwhforge/contracts";

/** Structured outcome of Save (local AST always written; external sync varies). */
export type KeyMapSaveResult = {
  local: "saved";
  external: "synced" | "skipped" | "conflict" | "error" | "none";
  message: string;
  contentHash?: string;
};

export type {
  MatchingLookupPage,
  MatchingJoinVerifyDecision,
  MatchingJoinVerified,
} from "@dwhforge/contracts";

export type DatasetApprovedMappingPage = {
  rows: { mapKey: string; outputs: string; targetIdentity: string }[];
  page: number; pageSize: number; total: number;
};
