/** Local-only async ownership token, never telemetry or model prompt material. */
import type { MatchingTabSession } from "./types";

/** Navigation/filter changes are allowed; plan, binding, evidence and decisions are not. */
export function matchingSaveRevision(session: MatchingTabSession): string {
  const run = session.advancedRun ?? session.basicRun;
  return JSON.stringify([
    session.id, session.targetMapId, session.executionMode, session.generation,
    session.scope, session.joinBinding, run?.id, run?.evidenceRevision, session.plan,
    session.proposals, session.candidates, session.decisions, session.explicitReplaceKeys,
  ]);
}
