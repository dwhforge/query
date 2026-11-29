/** Pure Matching review / bulk / counters (ADR-0044). */
import { proposalCascadeTier } from "./cascade";
import { confirmTupleMapping } from "../lib/joinLensConfirm";
import {
  mapKeyToken,
  type MatchingCandidateView,
  type MatchingDecisionKind,
  type MatchingDecisionView,
  type MatchingFinalDiffRow,
  type MatchingProposalState,
  type MatchingProposalView,
  type MatchingReviewFilter,
  type MatchingTabSession,
} from "./types";

/**
 * Ready = Fuzzy first (prove they're still there), then LLM picks.
 * Needs decision after LLM = model/manual residue first, Fuzzy last.
 */
function sortForReview(
  proposals: MatchingProposalView[],
  filter: MatchingReviewFilter,
): MatchingProposalView[] {
  const llmRan = proposals.some((p) => p.provenance === "llm");
  const rank = (p: MatchingProposalView) => {
    const t = proposalCascadeTier(p);
    if (filter === "ready") {
      if (t === "fuzzy" || p.provenance === "fuzzy") return 0;
      if (t === "leftover") return 1;
      if (p.provenance === "llm" || t === "llm") return 2;
      return 3;
    }
    if (llmRan && filter === "needs_decision") {
      if (p.provenance === "llm") return 0;
      if (t === "leftover") return 1;
      if (t === "manual") return 2;
      return 3;
    }
    if (t === "fuzzy") return 0;
    if (t === "leftover") return 1;
    if (t === "llm") return 2;
    return 3;
  };
  return [...proposals].sort((a, b) => rank(a) - rank(b));
}

/** Counts inside Ready: Fuzzy vs LLM vs Manual — same labels as the table. */
export function readyTierSplit(proposals: MatchingProposalView[]): {
  fuzzy: number;
  leftover: number;
  llm: number;
  other: number;
  total: number;
} {
  const ready = filterProposals(proposals, "ready");
  let fuzzy = 0;
  let leftover = 0;
  let llm = 0;
  let other = 0;
  for (const p of ready) {
    const t = proposalCascadeTier(p);
    if (t === "fuzzy") fuzzy += 1;
    else if (t === "leftover") leftover += 1;
    else if (t === "llm") llm += 1;
    else other += 1;
  }
  return { fuzzy, leftover, llm, other, total: ready.length };
}

export function filterProposals(
  proposals: MatchingProposalView[],
  filter: MatchingReviewFilter,
): MatchingProposalView[] {
  let list: MatchingProposalView[];
  switch (filter) {
    case "all":
      list = proposals;
      break;
    case "needs_decision":
      list = proposals.filter((p) =>
        ["proposed", "ambiguous", "no_candidates", "below_threshold", "incomplete_search"].includes(
          p.state,
        ),
      );
      break;
    case "ready":
      // Combined Fuzzy + LLM outcome: clear proposed picks ready to confirm/Save.
      list = proposals.filter(
        (p) =>
          p.state === "proposed" &&
          Boolean(p.proposedCandidateId) &&
          !p.searchIncomplete,
      );
      break;
    case "ambiguous":
      list = proposals.filter((p) => p.state === "ambiguous");
      break;
    case "incomplete_search":
      list = proposals.filter(
        (p) => p.state === "incomplete_search" || p.searchIncomplete,
      );
      break;
    case "confirmed":
      list = proposals.filter((p) => p.state === "confirmed_in_draft");
      break;
    case "saved":
      list = proposals.filter((p) => p.state === "saved");
      break;
    case "stale":
      list = proposals.filter((p) => p.state === "stale");
      break;
    default:
      list = proposals;
  }
  return sortForReview(list, filter);
}

export function matchingCounters(session: MatchingTabSession): {
  sourceRows: number;
  uniqueKeys: number;
  proposals: number;
  confirmed: number;
} {
  const keys = new Set(session.proposals.map((p) => mapKeyToken(p.mapKey)));
  const sourceRows = session.proposals.reduce(
    (n, p) => n + p.affectedSourceRows,
    0,
  );
  const confirmed = session.decisions.filter((d) =>
    ["confirm_proposed", "choose_alternative", "no_suitable_target"].includes(
      d.kind,
    ),
  ).length;
  return {
    sourceRows,
    uniqueKeys: keys.size,
    proposals: session.proposals.length,
    confirmed,
  };
}

export function pageSlice<T>(items: T[], pageIndex: number, pageSize: number): T[] {
  const start = pageIndex * pageSize;
  return items.slice(start, start + pageSize);
}

/** Host computes eligibility; the editor only removes touched/decided rows. */
export function highConfidenceIds(session: MatchingTabSession): string[] {
  if (!(session.basicRun || session.advancedRun) || session.commitLifecycle) return [];
  const decided = new Set(session.decisions.map(d => mapKeyToken(d.mapKey)));
  const eligible = new Set(session.proposals.filter(p => !p.userTouched && !decided.has(mapKeyToken(p.mapKey))).map(p => p.proposalId));
  return (session.hostAutoEligibleIds ?? []).filter(id => eligible.has(id));
}

export type BulkConfirmScope = "selection" | "page" | "filter";

export type BulkConfirmPreview = {
  scope: BulkConfirmScope;
  keyCount: number;
  affectedSourceRows: number;
  includedProposalIds: string[];
  excluded: { proposalId: string; reason: string }[];
};

const BULK_EXCLUDE_STATES: MatchingProposalState[] = [
  "below_threshold",
  "ambiguous",
  "incomplete_search",
  "stale",
  "confirmed_in_draft",
  "deferred",
  "rejected",
  "saved",
];

/** Ordinary bulk: only clear proposed (non-ambiguous) with a proposed candidate. */
export function previewBulkConfirm(
  session: MatchingTabSession,
  scope: BulkConfirmScope,
  selectedIds: string[],
): BulkConfirmPreview {
  const selected = new Set(selectedIds);
  const filtered = scope === "selection" ? session.proposals.filter(p => selected.has(p.proposalId))
    : filterProposals(session.proposals, session.reviewFilter);
  const pool = scope === "page" ? pageSlice(filtered, session.pageIndex, session.pageSize) : filtered;

  const included: MatchingProposalView[] = [];
  const excluded: BulkConfirmPreview["excluded"] = [];
  const seenKeys = new Set<string>();
  // Whole-run eligibility is invariant across this preview. Recomputing it for
  // every row makes a capped 200×200 tuple review unnecessarily quadratic.
  const eligibleIds = session.basicRun || session.advancedRun ? new Set(highConfidenceIds(session)) : null;
  const targetsByKey = new Map<string, Set<string>>();
  for (const p of pool) {
    if (!p.proposedCandidateId) continue;
    const key = mapKeyToken(p.mapKey);
    const targets = targetsByKey.get(key) ?? new Set<string>();
    targets.add(p.proposedCandidateId);
    targetsByKey.set(key, targets);
  }

  for (const p of pool) {
    if (eligibleIds && !eligibleIds.has(p.proposalId)) {
      excluded.push({ proposalId: p.proposalId, reason: "not_high_confidence" });
      continue;
    }
    if (BULK_EXCLUDE_STATES.includes(p.state)) {
      excluded.push({ proposalId: p.proposalId, reason: p.state });
      continue;
    }
    if (!p.proposedCandidateId) {
      excluded.push({ proposalId: p.proposalId, reason: "no_proposed_candidate" });
      continue;
    }
    const token = mapKeyToken(p.mapKey);
    if (seenKeys.has(token)) {
      excluded.push({ proposalId: p.proposalId, reason: "duplicate_key" });
      continue;
    }
    // Conflict: another proposal same key different target still in pool
    const conflict = (targetsByKey.get(token)?.size ?? 0) > 1;
    if (conflict) {
      excluded.push({ proposalId: p.proposalId, reason: "conflict_proposals" });
      continue;
    }
    seenKeys.add(token);
    included.push(p);
  }

  return {
    scope,
    keyCount: included.length,
    affectedSourceRows: included.reduce((n, p) => n + p.affectedSourceRows, 0),
    includedProposalIds: included.map((p) => p.proposalId),
    excluded,
  };
}

type DraftChange = { proposalId: string; kind: MatchingDecisionKind; candidateId: string | null };

/** One immutable editor update per action, including a thousand-row bulk action. */
function applyDraftChanges(session: MatchingTabSession, changes: DraftChange[],
  origin: MatchingDecisionView["origin"] = "review", bulkToken?: string): MatchingTabSession {
  const run = session.advancedRun ?? session.basicRun;
  if (run && session.commitLifecycle) return session;
  const proposals = new Map(session.proposals.map(p => [p.proposalId, p]));
  const candidates = new Map(session.candidates.map(c => [c.candidateId, c]));
  const decisions = new Map(session.decisions.map(d => [mapKeyToken(d.mapKey), d]));
  let revision = session.decisions.reduce((max, d) => Math.max(max, d.revision ?? 0), 0);
  let changed = false;
  for (const { proposalId, kind, candidateId } of changes) {
    const p = proposals.get(proposalId);
    if (!p || p.state === "stale") continue;
    const confirm = kind === "confirm_proposed" || kind === "choose_alternative";
    if (run && confirm) {
      const c = candidateId ? candidates.get(candidateId) : undefined;
      const b = session.joinBinding;
      if (!c || !p.alternativeCandidateIds.includes(c.candidateId) || !b
        || "error" in confirmTupleMapping([...b.leftOn], [...b.rightOn], p.mapKey, c.outputValues)) continue;
    }
    const key = mapKeyToken(p.mapKey);
    // Deleting before setting preserves the original append-on-edit ledger order.
    decisions.delete(key);
    decisions.set(key, {
      mapKey: p.mapKey, kind, candidateId, proposalId,
      expectedSemanticRevision: p.semanticPlanRevision,
      expectedEvidenceRevision: p.evidenceRevision, expectedRunId: p.runId,
      revision: ++revision, origin, ...(bulkToken ? { bulkToken } : {}),
    });
    const state = confirm ? "confirmed_in_draft" : kind === "defer" ? "deferred"
      : kind === "reject" || kind === "no_suitable_target" ? "rejected" : p.state;
    proposals.set(proposalId, { ...p, state, userTouched: true });
    changed = true;
  }
  return changed ? {
    ...session, proposals: [...proposals.values()], decisions: [...decisions.values()],
    hasUnsavedDecisions: true, hostFinalDiff: undefined, hostBlockedReason: null,
  } : session;
}

export function applyBulkConfirm(session: MatchingTabSession, preview: BulkConfirmPreview): MatchingTabSession {
  // Recompute the local projection so an old preview cannot overwrite later edits.
  const included = new Set(previewBulkConfirm(session, "selection", preview.includedProposalIds).includedProposalIds);
  const changes = session.proposals.filter(p => included.has(p.proposalId)).map(p => ({
    proposalId: p.proposalId, kind: "confirm_proposed" as const, candidateId: p.proposedCandidateId,
  }));
  return applyDraftChanges(session, changes, "high_confidence_bulk", `bulk:${Date.now()}:${session.decisions.length}`);
}

export function applyDecision(session: MatchingTabSession, proposalId: string,
  kind: MatchingDecisionKind, candidateId: string | null): MatchingTabSession {
  return applyDraftChanges(session, [{ proposalId, kind, candidateId }]);
}

export function candidateById(
  session: MatchingTabSession,
  id: string | null | undefined,
): MatchingCandidateView | undefined {
  if (!id) return undefined;
  return session.candidates.find((c) => c.candidateId === id);
}

/** JOIN-bound status is a read projection, never another authority for confirmation. */
export function deriveMatchingReview(session: MatchingTabSession): MatchingTabSession {
  if (!(session.advancedRun ?? session.basicRun)) return session;
  const byKey = new Map<string, MatchingTabSession["decisions"][number]>();
  for (const decision of session.decisions) {
    const key = mapKeyToken(decision.mapKey);
    if (!byKey.has(key)) byKey.set(key, decision);
  }
  const proposals = session.proposals.map(p => {
    const d = byKey.get(mapKeyToken(p.mapKey));
    const stale = session.commitLifecycle?.status === "stale" || (d && (d.expectedRunId !== p.runId
      || d.expectedEvidenceRevision !== p.evidenceRevision || d.expectedSemanticRevision !== session.plan?.semanticRevision));
    const state: MatchingProposalState = stale ? "stale" : !d ? p.suggestionState ?? p.state
      : ["confirm_proposed", "choose_alternative"].includes(d.kind) ? "confirmed_in_draft" : d.kind === "defer" ? "deferred" : "rejected";
    return state === p.state ? p : { ...p, state };
  });
  // Presentation-only changes retain the graph's immutable collection identity.
  // This is still only a ledger projection, not another independently mutable store.
  return proposals.every((p, i) => p === session.proposals[i]) ? session : { ...session, proposals };
}

/** Undo only the latest bulk's unchanged entries. Touched evidence stays touched. */
export function undoMatchingBulk(session: MatchingTabSession): MatchingTabSession {
  if (session.commitLifecycle) return session;
  const token = [...session.decisions].reverse().find(d => d.bulkToken)?.bulkToken;
  if (!token) return session;
  const decisions = session.decisions.filter(d => d.bulkToken !== token);
  return deriveMatchingReview({ ...session, decisions, hasUnsavedDecisions: decisions.length > 0, hostFinalDiff: undefined, hostBlockedReason: null });
}

/** Explicit reviewed bulk is not an automatic confidence assertion. */
export function previewReviewedConfirm(session: MatchingTabSession, ids: string[]): BulkConfirmPreview {
  const included: MatchingProposalView[] = [], excluded: BulkConfirmPreview["excluded"] = [];
  const selected = new Set(ids);
  const decided = new Set(session.decisions.map(d => mapKeyToken(d.mapKey)));
  const candidates = new Map(session.candidates.map(c => [c.candidateId, c]));
  const counts = new Map<string, number>();
  for (const p of session.proposals) {
    const key = mapKeyToken(p.mapKey);
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  const b = session.joinBinding, run = session.advancedRun ?? session.basicRun;
  for (const p of session.proposals) {
    if (!selected.has(p.proposalId)) continue;
    const c = p.proposedCandidateId ? candidates.get(p.proposedCandidateId) : undefined;
    const key = mapKeyToken(p.mapKey);
    let reason: string | null = null;
    if (session.commitLifecycle || p.state === "stale" || p.state === "saved") reason = "stale_or_locked";
    else if (decided.has(key)) reason = "already_decided";
    else if (!c) reason = "no_suggested_candidate";
    else if (counts.get(key) !== 1) reason = "duplicate_key";
    else if (run && (!b || p.runId !== run.id || c.runId !== run.id
      || p.semanticPlanRevision !== session.plan?.semanticRevision || p.evidenceRevision !== c.evidenceRevision
      || "error" in confirmTupleMapping([...b.leftOn], [...b.rightOn], p.mapKey, c.outputValues))) reason = "unsafe_or_stale_tuple";
    if (reason) excluded.push({ proposalId: p.proposalId, reason }); else included.push(p);
  }
  return { scope: "selection", keyCount: included.length, affectedSourceRows: included.reduce((n, p) => n + p.affectedSourceRows, 0),
    includedProposalIds: included.map(p => p.proposalId), excluded };
}

export function confirmReviewedSelection(session: MatchingTabSession, ids: string[]): MatchingTabSession {
  if (session.commitLifecycle) return session;
  const included = new Set(previewReviewedConfirm(session, ids).includedProposalIds);
  const changes = session.proposals.filter(p => included.has(p.proposalId)).map(p => ({
    proposalId: p.proposalId, kind: "confirm_proposed" as const, candidateId: p.proposedCandidateId,
  }));
  return deriveMatchingReview(applyDraftChanges(session, changes, "reviewed_bulk", `reviewed:${Date.now()}:${session.decisions.length}`));
}

/**
 * Host FinalDiff only (ADR-0056). Populated by authorize / Review Changes preview.
 * Local drafts stay responsive; display waits for Host rows rather than a TS domain mirror.
 */
export function buildFinalDiff(
  session: MatchingTabSession,
): MatchingFinalDiffRow[] {
  return session.hostFinalDiff ?? [];
}

export function summarizeFinalDiff(rows: MatchingFinalDiffRow[]): {
  adds: number;
  changes: number;
  unresolved: number;
  affectedSourceRows: number;
} {
  return {
    adds: rows.filter((r) => r.kind === "add").length,
    changes: rows.filter((r) => r.kind === "change").length,
    unresolved: rows.filter((r) => r.kind === "unresolved").length,
    affectedSourceRows: rows
      .filter((r) => r.kind === "add" || r.kind === "change" || r.kind === "noop")
      .reduce((n, r) => n + r.affectedSourceRows, 0),
  };
}
