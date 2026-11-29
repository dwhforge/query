import type { MatchingTabSession } from "./types";

/** Outcome of Matching → Mapping Save orchestration (Basic / Advanced / refused). */
export type MatchingSaveResult =
  | { status: "saved" | "no_changes"; message: string; session: MatchingTabSession }
  | { status: "conflict" | "refused" | "error"; message: string; session?: MatchingTabSession };
