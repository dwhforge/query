/** Final Matching commit via host gates + map merge intent (ADR-0044). */
import type {
  MatchingCandidate,
  MatchingDraftAcceptArgs,
  MatchingDraftAcceptResult,
  MatchingPlanCommitArgs,
  MatchingPlanCommitResult,
  MatchingProposal,
} from "./hostTypes";
import {
  buildFinalDiff,
  summarizeFinalDiff,
} from "./reviewLogic";
import {
  requireStringTuple,
  type MatchingCandidateView,
  type MatchingDecisionView,
  type MatchingProposalView,
  type MatchingTabSession,
  type MatchingTuple,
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

function tupleHasNull(parts: MatchingTuple): boolean {
  return parts.some((p) => p === null);
}

/**
 * Wire only the proposal under decision — observational nulls on unrelated
 * proposals must not block materialization of a valid selected decision.
 */
function wireProposalForDecision(
  sessionId: string,
  p: MatchingProposalView,
): MatchingProposal | { error: string } {
  if (tupleHasNull(p.mapKey)) {
    return { error: "selected_proposal_has_null_map_key" };
  }
  return {
    proposalId: p.proposalId,
    sessionId,
    mapKey: requireStringTuple(p.mapKey),
    affectedSourceRows: p.affectedSourceRows,
    proposedCandidateId: p.proposedCandidateId ?? undefined,
    alternativeCandidateIds: p.alternativeCandidateIds,
    state: p.state,
    // Preserve fixture provenance — Host refuses materialization (DemoEvidenceRefused).
    provenance: p.provenance,
    semanticPlanRevision: p.semanticPlanRevision,
    evidenceRevision: p.evidenceRevision,
    searchIncomplete: p.searchIncomplete,
  };
}

function wireCandidateForDecision(
  sessionId: string,
  c: MatchingCandidateView,
): MatchingCandidate | { error: string } {
  if (tupleHasNull(c.outputValues)) {
    return { error: "selected_candidate_has_null_outputs" };
  }
  return {
    candidateId: c.candidateId,
    sessionId,
    targetId: c.targetId,
    outputValues: requireStringTuple(c.outputValues),
    evidenceRevision: c.evidenceRevision,
  };
}

function confirmingDecisions(session: MatchingTabSession): MatchingDecisionView[] {
  return session.decisions.filter((d) => {
    if (d.kind !== "confirm_proposed" && d.kind !== "choose_alternative") return false;
    if (session.proposals.find((p) => p.proposalId === d.proposalId)?.state === "saved") {
      return false;
    }
    return true;
  });
}

/**
 * Re-validate each draft decision on the host, plan commit, refuse partial Save.
 * Returns upserts for the App to merge into the Mapping via existing Save.
 *
 * Registry sent to the Host is scoped to each decision's proposal + referenced
 * candidates so unrelated nullable observational evidence cannot block a valid
 * selected materialization. Authoritative eligibility remains Host-side.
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
  // Demo session never authorizes Mapping writes — Host also refuses fixture provenance.
  if (session.executionMode === "demo") {
    return { ok: false, reason: "demo_evidence_refused", session };
  }
  const plan = session.plan;
  const materialized = [];
  for (const d of confirmingDecisions(session)) {
    const proposalView = session.proposals.find((p) => p.proposalId === d.proposalId);
    if (!proposalView) {
      return { ok: false, reason: "unknown_proposal", session };
    }
    const wiredProposal = wireProposalForDecision(session.id, proposalView);
    if ("error" in wiredProposal) {
      return { ok: false, reason: wiredProposal.error, session };
    }
    const candidateIds = new Set<string>();
    if (d.candidateId) candidateIds.add(d.candidateId);
    if (proposalView.proposedCandidateId) candidateIds.add(proposalView.proposedCandidateId);
    for (const id of proposalView.alternativeCandidateIds) candidateIds.add(id);

    const candidates: MatchingCandidate[] = [];
    for (const id of candidateIds) {
      const view = session.candidates.find((c) => c.candidateId === id);
      if (!view) continue;
      // Only the decided candidate must be writable; other shortlist rows may stay
      // observational (nullable) and are omitted from the Host registry subset.
      if (id !== d.candidateId && tupleHasNull(view.outputValues)) continue;
      const wired = wireCandidateForDecision(session.id, view);
      if ("error" in wired) {
        return { ok: false, reason: wired.error, session };
      }
      candidates.push(wired);
    }

    try {
      if (tupleHasNull(d.mapKey)) {
        return { ok: false, reason: "selected_decision_has_null_map_key", session };
      }
      const res = await gates.acceptDraft({
        sessionId: session.id,
        plan,
        proposals: [wiredProposal],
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
