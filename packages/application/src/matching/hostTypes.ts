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

export type MatchingLookupPage = { text: string; offset: number };

export type MatchingJoinVerifyDecision = {
  manualLookup?: MatchingLookupPage;
  candidateId: string;
  sourceParts: string[];
  outputValues: string[];
  runId: string;
  evidenceRevision: number;
};

export type MatchingJoinVerified = {
  sessionId: string;
  runId: string;
  evidenceRevision: number;
  materialized: { sourceParts: string[]; outputValues: string[]; candidateId: string }[];
};

export type DatasetApprovedMappingPage = {
  rows: { mapKey: string; outputs: string; targetIdentity: string }[];
  page: number; pageSize: number; total: number;
};
