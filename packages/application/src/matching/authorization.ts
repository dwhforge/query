/** Request construction and reply correlation shared by Review Changes and both Save producers.
 * Domain eligibility and merge classification remain in Rust. */
import type { MatchingAuthorizeBasicSaveArgs, MatchingAuthorizeJoinSaveArgs,
  MatchingAuthorizeJoinSaveResult, MatchingJoinTuplesVerified, MatchingJoinVerified, MatchingMapRowSnapshot } from "@dwhforge/contracts";
import type { MappingProjection } from "./relationships";
import { mapKeyToken, requireStringTuple, type MatchingTabSession } from "./types";

/** Basic tuple verify may surface null parts; Advanced verify uses plain strings. */
export type MatchingVerificationReply = MatchingJoinVerified | MatchingJoinTuplesVerified;

export function matchingMapRows(projection?: MappingProjection): MatchingMapRowSnapshot[] {
  if (!projection?.complete) throw new Error(projection?.coverage ?? "Mapping baseline is unavailable.");
  return projection.rows.map(row => ({ fromParts: requireStringTuple(row.fromParts), outputValues: requireStringTuple(row.outputValues) }));
}

export function matchingAuthorizationRequest(session: MatchingTabSession,
  context: { projectUid?: string; projectFile?: string | null }, rows: MatchingMapRowSnapshot[]):
  { producer: "advanced"; args: MatchingAuthorizeJoinSaveArgs } | { producer: "basic"; args: MatchingAuthorizeBasicSaveArgs } {
  const run = session.advancedRun ?? session.basicRun;
  if (!run || !session.plan) throw new Error("Find matches first.");
  const proposals = new Map(session.proposals.map(p => [p.proposalId, p]));
  const args: MatchingAuthorizeJoinSaveArgs = {
    projectUid: context.projectUid, projectFile: context.projectFile ?? undefined,
    sessionId: session.id, runId: run.id, evidenceRevision: run.evidenceRevision,
    decisions: session.decisions.filter(d => d.kind === "confirm_proposed" || d.kind === "choose_alternative").map(d => ({
      proposalId: d.proposalId, kind: d.kind, candidateId: d.candidateId ?? undefined,
      confirmMode: d.origin === "high_confidence_bulk" ? "automatic" : "manual",
      manualLookup: session.advancedRun && d.candidateId ? proposals.get(d.proposalId)?.manualLookups?.[d.candidateId] : undefined,
    })),
    // JOIN Apply is local, against this same immutable document snapshot. The
    // Apply planner rechecks the exact live outputs from Rust's merge items.
    // Do not store a second copy of these rows in the review session.
    mapBaseline: rows, mapLive: rows,
    explicitReplaceKeys: session.explicitReplaceKeys.map(token => {
      const parts: unknown = JSON.parse(token);
      if (!Array.isArray(parts) || !parts.every(part => typeof part === "string")) throw new Error("Invalid replacement key.");
      return parts;
    }),
  };
  return session.advancedRun ? { producer: "advanced", args }
    : { producer: "basic", args: { ...args, plan: session.plan, scoreCutoff: session.basicRun!.scoreCutoff } };
}

/** Authorization must describe exactly the requested decision identities, not merely the same count. */
export function authorizationMatchesReview(session: MatchingTabSession, reply: MatchingAuthorizeJoinSaveResult): boolean {
  const run = session.advancedRun ?? session.basicRun;
  if (!run || reply.sessionId !== session.id || reply.runId !== run.id || reply.evidenceRevision !== run.evidenceRevision) return false;
  if (!reply.ok) return true;
  const decisions = session.decisions.filter(d => d.kind === "confirm_proposed" || d.kind === "choose_alternative");
  const expected = new Map(decisions.map(d => [mapKeyToken(d.mapKey), d.candidateId]));
  if (!expected.size || expected.size !== decisions.length || expected.size !== reply.materialized.length) return false;
  for (const row of reply.materialized) {
    const key = mapKeyToken(row.sourceParts);
    if (expected.get(key) !== row.candidateId) return false;
    expected.delete(key);
  }
  return expected.size === 0;
}

/** Verification must return the exact authorized tuples, once each (order is immaterial). */
export function verificationMatchesAuthorization(
  authorized: MatchingAuthorizeJoinSaveResult,
  verified: MatchingVerificationReply,
): boolean {
  if (!authorized.ok || authorized.sessionId !== verified.sessionId || authorized.runId !== verified.runId ||
    authorized.evidenceRevision !== verified.evidenceRevision || authorized.materialized.length !== verified.materialized.length) return false;
  const expected = new Map(authorized.materialized.map(row => [mapKeyToken(row.sourceParts), row]));
  if (expected.size !== authorized.materialized.length) return false;
  for (const row of verified.materialized) {
    const sourceParts = row.sourceParts.map((part) => part ?? "");
    const outputValues = row.outputValues.map((part) => part ?? "");
    const key = mapKeyToken(sourceParts), old = expected.get(key);
    if (!old || old.candidateId !== row.candidateId || mapKeyToken(old.outputValues) !== mapKeyToken(outputValues)) return false;
    expected.delete(key);
  }
  return expected.size === 0;
}

export function matchingAuthorizationRefusal(reply: MatchingAuthorizeJoinSaveResult): string {
  return reply.blockedReason
    ? `Save blocked: ${reply.blockedReason}. Resolve conflicts or grant explicit replace.`
    : "Host merge classify blocked Save. Draft retained.";
}
