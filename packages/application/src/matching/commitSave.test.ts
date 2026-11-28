import assert from "node:assert/strict";
import { FIXTURE_CANDIDATES, FIXTURE_PLAN, fixtureProposals } from "./fixtures";
import {
  applyDecision,
  buildFinalDiff,
  materializedFromSession,
  summarizeFinalDiff,
} from "./reviewLogic";
import { emptyMatchingSession, mapKeyToken, type MatchingTabSession } from "./types";
import { commitMatchingSession } from "./commitSave";
import type { MatchingDraftAcceptArgs } from "./hostTypes";

{
  let s = emptyMatchingSession({
    id: "s1",
    title: "Matching: Client → A",
    entry: "mapping",
    scope: "cohort",
    instructionText: "",
    plan: FIXTURE_PLAN,
    hasUnsavedDecisions: false,
    chatCollapsed: true,
  });
  s = {
    ...s,
    candidates: FIXTURE_CANDIDATES,
    proposals: fixtureProposals(1).map((p) =>
      p.proposalId === "prop:a1-eurpope" ? { ...p, provenance: "llm" as const } : p,
    ),
  };
  s = applyDecision(s, "prop:a1-eurpope", "choose_alternative", "cand:2");
  const mat = materializedFromSession(s);
  assert.equal(mat.length, 1);
  assert.deepEqual(mat[0]!.outputValues, ["2"]);
  assert.equal(mat[0]!.affectedSourceRows, 24);

  const diff = buildFinalDiff({ ...s, mapLive: [], mapBaseline: [] });
  const row = diff.find(
    (r) => mapKeyToken(r.mapKey) === mapKeyToken(["a1", "Eurpope"]),
  );
  assert.equal(row?.kind, "add");
  assert.deepEqual(row?.newOutputs, ["2"]);
  const sum = summarizeFinalDiff(diff);
  assert.ok(sum.adds >= 1);
  assert.ok(sum.unresolved >= 1);

  const materialized = mat[0]!;
  const planned = await commitMatchingSession(s, { writeAllowed: true }, {
    acceptDraft: async () => ({ accepted: true, materialized }),
    planCommit: async () => ({ ok: true, items: [{
      mapKey: materialized.mapKey, outcome: "add",
      affectedSourceRows: 24, proposedOutputs: ["2"],
    }] }),
  });
  assert.equal(planned.ok, true);
  assert.strictEqual(planned.session, s, "planning must not settle the draft");
  assert.equal(s.hasUnsavedDecisions, true);
  assert.equal(s.proposals.find((p) => p.proposalId === materialized.proposalId)?.state, "confirmed_in_draft");

  const rejected = await commitMatchingSession(s, { writeAllowed: true }, {
    acceptDraft: async () => ({ accepted: false, materialized: null }),
    planCommit: async () => { throw new Error("must not use local fallback"); },
  });
  assert.equal(rejected.ok, false);
}

{
  // Unrelated nullable observational candidate must not block a valid selected decision.
  let s: MatchingTabSession = emptyMatchingSession({
    id: "s-null",
    title: "Matching: null evidence peer",
    entry: "mapping",
    scope: "full",
    instructionText: "",
    plan: {
      ...FIXTURE_PLAN,
      semanticRevision: 1,
    },
    hasUnsavedDecisions: true,
    chatCollapsed: true,
  });
  s = {
    ...s,
    candidates: [
      {
        candidateId: "cand:ok",
        targetId: "T1",
        outputValues: ["T1"],
        fields: { id: "T1" },
        evidenceRevision: 1,
      },
      {
        candidateId: "cand:null-obs",
        targetId: "T2",
        outputValues: [null],
        fields: { id: "T2" },
        evidenceRevision: 1,
      },
    ],
    proposals: [
      {
        proposalId: "prop:ok",
        mapKey: ["k1"],
        sourceValues: { k: "k1" },
        affectedSourceRows: 1,
        proposedCandidateId: "cand:ok",
        alternativeCandidateIds: [],
        state: "proposed",
        provenance: "fuzzy",
        semanticPlanRevision: 1,
        evidenceRevision: 1,
        searchIncomplete: false,
        evidence: [],
      },
      {
        proposalId: "prop:null-peer",
        mapKey: ["k2", null],
        sourceValues: { k: "k2" },
        affectedSourceRows: 1,
        proposedCandidateId: "cand:null-obs",
        alternativeCandidateIds: [],
        state: "below_threshold",
        provenance: "fuzzy",
        semanticPlanRevision: 1,
        evidenceRevision: 1,
        searchIncomplete: false,
        evidence: [],
      },
    ],
    decisions: [
      {
        mapKey: ["k1"],
        kind: "confirm_proposed",
        candidateId: "cand:ok",
        proposalId: "prop:ok",
        expectedSemanticRevision: 1,
      },
    ],
  };

  let seen: MatchingDraftAcceptArgs | null = null;
  const planned = await commitMatchingSession(s, { writeAllowed: true }, {
    acceptDraft: async (args) => {
      seen = args;
      return {
        accepted: true,
        materialized: {
          mapKey: ["k1"],
          candidateId: "cand:ok",
          targetId: "T1",
          outputValues: ["T1"],
          proposalId: "prop:ok",
          affectedSourceRows: 1,
        },
      };
    },
    planCommit: async () => ({
      ok: true,
      items: [{
        mapKey: ["k1"],
        outcome: "add",
        affectedSourceRows: 1,
        proposedOutputs: ["T1"],
      }],
    }),
  });
  assert.equal(planned.ok, true, "nullable peer must not block selected decision");
  assert.ok(seen);
  assert.equal(seen!.proposals.length, 1);
  assert.equal(seen!.proposals[0]!.proposalId, "prop:ok");
  assert.ok(seen!.candidates.every((c) => c.candidateId !== "cand:null-obs"));
  assert.equal(seen!.candidates.length, 1);
  assert.equal(seen!.candidates[0]!.candidateId, "cand:ok");
}

{
  const demo = emptyMatchingSession({
    id: "demo",
    title: "Matching: Demo",
    entry: "query",
    scope: "full",
    instructionText: "",
    plan: FIXTURE_PLAN,
    hasUnsavedDecisions: true,
    chatCollapsed: true,
  });
  const s = {
    ...demo,
    executionMode: "demo" as const,
    candidates: FIXTURE_CANDIDATES,
    proposals: fixtureProposals(1),
    decisions: [{
      mapKey: ["a1", "Eurpope"] as (string | null)[],
      kind: "confirm_proposed" as const,
      candidateId: "cand:1",
      proposalId: "prop:a1-eurpope",
      expectedSemanticRevision: 1,
    }],
  };
  const refused = await commitMatchingSession(s, { writeAllowed: true }, {
    acceptDraft: async () => { throw new Error("Host must not be called for demo session"); },
    planCommit: async () => { throw new Error("Host must not be called for demo session"); },
  });
  assert.equal(refused.ok, false);
  assert.equal(refused.reason, "demo_evidence_refused");
}

console.log("matching commitSave materialize ok");
