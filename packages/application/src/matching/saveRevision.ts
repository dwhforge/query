/** Decision/plan/evidence revision token for Matching save/commit gates. */
import type { MatchingTabSession } from "./types";

/** Navigation/filter changes are allowed; decision/plan/evidence changes are not. */
export function matchingSaveRevision(session: MatchingTabSession): string {
  return JSON.stringify([
    session.id, session.targetMapId, session.executionMode, session.generation, session.plan,
    session.proposals, session.candidates, session.decisions,
    session.explicitReplaceKeys, session.mapBaseline,
  ]);
}

