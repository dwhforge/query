/** Final Matching commit via host gates + map merge intent (ADR-0044). */
import type {
  MatchingCandidate,
  MatchingDraftAcceptArgs,
  MatchingDraftAcceptResult,
  MatchingPlanCommitArgs,
  MatchingPlanCommitResult,
  MatchingProposal,
  MatchingProvenance,
} from "./hostTypes";
import {
  buildFinalDiff,
  summarizeFinalDiff,
} from "./reviewLogic";
import {
  requireStringTuple,
  type MatchingCandidateView,
  type MatchingProposalView,
  type MatchingTabSession,
} from "./types";

export type MatchingCommitResult =
  | {
      ok: true;
      upserts: { fromParts: string[]; outputValues: string[] }[];
      /** Validated keys including already_matches; not a persistence receipt. */
      acceptedKeys: string[][];
      session: MatchingTabSession;
      summary: ReturnType<typeof summarizeFinalDiff>;
    }
  | { ok: false; reason: string; session: MatchingTabSession };

/** Fixture provenance is demo/test scaffolding only — not a Rust domain enum. */
function wireProvenance(p: MatchingProposalView["provenance"]): MatchingProvenance {
  return p === "fixture" ? "manual" : p;
}

function wireProposal(sessionId: string, p: MatchingProposalView): MatchingProposal {
  return {
    proposalId: p.proposalId,
    sessionId,
    mapKey: requireStringTuple(p.mapKey),
    affectedSourceRows: p.affectedSourceRows,
    proposedCandidateId: p.proposedCandidateId ?? undefined,
    alternativeCandidateIds: p.alternativeCandidateIds,
    state: p.state,
    provenance: wireProvenance(p.provenance),
    semanticPlanRevision: p.semanticPlanRevision,
    evidenceRevision: p.evidenceRevision,
    searchIncomplete: p.searchIncomplete,
  };
}

function wireCandidate(sessionId: string, c: MatchingCandidateView): MatchingCandidate {
  return {
    candidateId: c.candidateId,
    sessionId,
    targetId: c.targetId,
    outputValues: requireStringTuple(c.outputValues),
    evidenceRevision: c.evidenceRevision,
  };
}

/**
 * Re-validate each draft decision on the host, plan commit, refuse partial Save.
 * Returns upserts for the App to merge into the Mapping via existing Save.
 */
export async function commitMatchingSession(
  session: MatchingTabSession,
  opts: { writeAllowed: boolean; writeRefusalReason?: string },
  gates: {
    acceptDraft: (args: MatchingDraftAcceptArgs) => Promise<MatchingDraftAcceptResult>;
    planCommit: (args: MatchingPlanCommitArgs) => Promise<MatchingPlanCommitResult>;
  },
): Promise<MatchingCommitResult> {
  if (!session.plan) {
    return { ok: false, reason: "plan_missing", session };
  }
  const plan = session.plan;
  const proposals = session.proposals.map((p) => wireProposal(session.id, p));
  const candidates = session.candidates.map((c) => wireCandidate(session.id, c));

  // Host draft-accept each confirming decision (forged-payload gate).
  const materialized = [];
  for (const d of session.decisions) {
    // Previously acknowledged rows are checked against live storage by persistence;
    // Saved proposals are deliberately not selectable at the host draft gate.
    if (session.proposals.find((p) => p.proposalId === d.proposalId)?.state === "saved") continue;
    if (d.kind !== "confirm_proposed" && d.kind !== "choose_alternative") {
      continue;
    }
    try {
      const res = await gates.acceptDraft({
        sessionId: session.id,
        plan,
        proposals,
        candidates,
        decision: {
          mapKey: requireStringTuple(d.mapKey),
          kind: d.kind,
          candidateId: d.candidateId ?? undefined,
          proposalId: d.proposalId,
          expectedSemanticRevision: d.expectedSemanticRevision,
        },
      });
      if (!res.accepted || !res.materialized) {
        return { ok: false, reason: "decision_not_materialized", session };
      }
      materialized.push(res.materialized);
    } catch (e) {
      return {
        ok: false,
        reason: typeof e === "string" ? e : String(e),
        session,
      };
    }
  }

  const commit = await gates.planCommit({
    decisions: materialized,
    baseline: session.mapBaseline,
    live: session.mapLive,
    explicitReplaceKeys: session.explicitReplaceKeys.map((t) => requireStringTuple(JSON.parse(t))),
    writeAllowed: opts.writeAllowed,
    writeRefusalReason: opts.writeRefusalReason ?? undefined,
  });

  if (!commit.ok) {
    return {
      ok: false,
      reason: commit.blockedReason ?? "commit_blocked",
      session,
    };
  }

  const upserts = commit.items
    .filter((i) => i.outcome === "add" || i.outcome === "replace")
    .map((i) => ({
      fromParts: i.mapKey,
      outputValues: i.proposedOutputs ?? [],
    }));

  const acceptedKeys =
    commit.items
      .filter((i) =>
        ["add", "replace", "already_matches"].includes(i.outcome),
      )
      .map((i) => i.mapKey);

  const summary = summarizeFinalDiff(buildFinalDiff(session));
  return { ok: true, upserts, acceptedKeys, session, summary };
}
