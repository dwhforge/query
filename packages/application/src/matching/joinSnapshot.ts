/**
 * ADR-0051 live JOIN acquisition wire types (Application SoT).
 * Formerly in UI bridge.ts.
 */
import type { ConnectionDef, SourceDef, Workspace } from "../models/pipeline";
import type { ProjectRefContext } from "../rpc/hostOperations";
import type { MatchingLookupPage, MatchingRetrieveResult } from "./hostTypes";
import type { MatchingPlanDraft } from "./types";

/** Stateless, bounded live JOIN acquisition; never persisted. */
export type MatchingJoinSnapshot = {
  sessionId: string;
  runId: string;
  evidenceRevision: number;
  plan: MatchingPlanDraft;
  acquisition: {
    queryId: string;
    joinIndex: number;
    rightQueryId: string;
    scope: "unmatched" | "all";
    sourceFields: string[];
    targetFields: string[];
    sourceRows: { mapKey: string[]; fields: Record<string, string>; affectedSourceRows: number }[];
    targetRows: {
      targetId: string;
      identityValues: string[];
      fields: Record<string, string>;
      outputValues: string[];
      occurrences: number;
    }[];
    sourceKeyCap: number;
    targetRowCap: number;
    targetOccurrences: number;
    complete: boolean;
  };
  retrieval: MatchingRetrieveResult;
};

export type MatchingAcquireJoinArgs = ProjectRefContext & {
  workspace: Workspace;
  connections: ConnectionDef[];
  sources: SourceDef[];
  queryId: string;
  joinIndex: number;
  sessionId: string;
  runId: string;
  evidenceRevision: number;
  plan: MatchingJoinSnapshot["plan"];
  mode: "trial" | "mass";
  scope: "unmatched" | "all";
  sourceParts?: string[];
  allowExpand: boolean;
  llmBudgetRemaining: number;
};

export type MatchingJoinLookupResult = {
  sessionId: string;
  runId: string;
  evidenceRevision: number;
  sourceParts: string[];
  page: MatchingLookupPage;
  total: number;
  pageSize: number;
  universeCount: number;
  universeCap: number;
  candidates: {
    candidateId: string;
    targetId: string;
    outputValues: string[];
    identityParts: string[];
    fields: Record<string, string>;
    occurrences: number;
    score: number | null;
    fieldScores: (number | null)[];
  }[];
};
