/**
 * Matching / Suggest wire shapes used by Application workflows (ADR-0055).
 * Formerly embedded in UI bridge.ts — moved here so Matching can leave React.
 */

export type FuzzyFieldSample = {
  name: string;
  value: string;
};

export type FuzzyKeySample = {
  key: string;
  fields: FuzzyFieldSample[];
};

export type FuzzyAliasExample = {
  map_id: string;
  map_name: string;
  from: string;
  to: string;
};

export type FuzzyChatContext = {
  left_query_id: string;
  left_query_name: string;
  right_query_id: string;
  right_query_name: string;
  left_lineage: string;
  right_lineage: string;
  left_columns: { name: string; type: string }[];
  right_columns: { name: string; type: string }[];
  leftover_left_samples: FuzzyKeySample[];
  leftover_right_samples: FuzzyKeySample[];
  existing_aliases: FuzzyAliasExample[];
  right_to_universe?: string[];
  context_truncated?: boolean;
  /** Sibling name labels for Join keys — used when voiding LLM pairs into Auto. */
  left_key_labels?: Record<string, string>;
  right_key_labels?: Record<string, string>;
};

export type FuzzyPair = {
  from_key: string;
  to_key: string;
  score: number;
  edits: number;
  ambiguous: boolean;
  alt_to_key?: string | null;
  alt_score?: number | null;
  /** Sibling name/label when Join ON was an id (name_id_match lab / ADR-0028). */
  from_label?: string | null;
  to_label?: string | null;
  /** Composite From tuple when Suggest ran in composite-map mode (ADR-0024). */
  from_parts?: string[];
};

/** Read-only full tuple retrieval on the existing Suggest RPC. */
export type JoinTupleRequest = { source_parts?: (string | null)[] };
export type JoinTupleValue = { parts: (string | null)[]; occurrences: number };
export type JoinTupleCandidate = {
  right_index: number;
  score: number | null;
  field_scores: (number | null)[];
};
export type JoinTupleReport = {
  left_on: string[];
  right_on: string[];
  sources: { source: JoinTupleValue; candidates: JoinTupleCandidate[] }[];
  right_universe: JoinTupleValue[];
  left_distinct_total: number;
  left_occurrences_total: number;
  right_distinct_total: number;
  right_occurrences_total: number;
  left_truncated: boolean;
  right_truncated: boolean;
  tuple_cap: number;
};

export type JoinKeyFuzzySuggest = {
  host_query_id: string;
  join_step_index: number;
  left_on: string[];
  right_on: string[];
  metric: string;
  score_cutoff: number;
  suggestions: FuzzyPair[];
  leftover_left: string[];
  leftover_right: string[];
  scanned_left: number;
  scanned_right: number;
  unmatched_left_total: number;
  unmatched_right_total: number;
  truncated: boolean;
  disabled_reason?: string | null;
  chat_context: FuzzyChatContext;
  tuple_report?: JoinTupleReport | null;
};

export type DatasetMatchingPlan = {
  sourceRef: string;
  targetRef: string;
  mapKeyFields: string[];
  targetIdentityFields: string[];
  outputs: string[];
  comparisons: {
    sourceField: string;
    targetField: string;
    role: "hard_constraint" | "soft_signal" | "reference_context";
  }[];
  normalization: string[];
  ambiguity: "leave_for_manual" | "prefer_best_soft";
  scope: "full" | "selected" | "cohort";
  semanticRevision: number;
  uiRevision: number;
};

export type KeyMapReadResult = {
  entries: import("../models/pipeline").KeyMapEntry[];
  content_hash: string;
  total_count?: number | null;
};

/** Structured outcome of Save (local AST always written; external sync varies). */
export type KeyMapSaveResult = {
  local: "saved";
  external: "synced" | "skipped" | "conflict" | "error" | "none";
  message: string;
  contentHash?: string;
};

export type MatchingRetrieveResult = {
  candidates: {
    candidateId: string;
    sessionId: string;
    targetId: string;
    outputValues: string[];
    evidenceRevision: number;
  }[];
  proposals: {
    proposalId: string;
    sessionId: string;
    mapKey: string[];
    affectedSourceRows: number;
    proposedCandidateId?: string | null;
    alternativeCandidateIds: string[];
    state: string;
    provenance: string;
    semanticPlanRevision: number;
    evidenceRevision: number;
    searchIncomplete?: boolean;
  }[];
  metrics: {
    mode: string;
    keysRequested: number;
    keysProcessed: number;
    keysUnprocessed: number;
    candidatesScored: number;
    llmCalls: number;
    llmRetries: number;
    durationMs: number;
    stopReason?: string | null;
    keyCap: number;
    shortlistPerKey: number;
    llmPerKey: number;
    maxLlmCalls: number;
    localUniverse: number;
  };
  llmCandidateIdsByProposal: Record<string, string[]>;
  candidateScoresByProposal?: Record<
    string,
    { candidateId: string; score: number | null; fieldScores: (number | null)[] }[]
  >;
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
