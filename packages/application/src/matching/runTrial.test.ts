import assert from "node:assert/strict";
import { createMatchingDemoSession, matchingWriteRefusal } from "./executionPolicy";
import { installMatchingRetrieval, loadFixtureTrial, runMatchingTrial } from "./runTrial";
import { emptyMatchingSession } from "./types";

const session = emptyMatchingSession({
  id: "live", title: "Live", entry: "mapping", targetMapId: "user_map", scope: "selected",
  instructionText: "", chatCollapsed: false,
  plan: { sourceRef: "user_source", targetRef: "user_target", mapKeyFields: ["key"],
    targetIdentityFields: ["id"], outputs: ["id"], comparisons: [], normalization: ["trim"],
    ambiguity: "leave_for_manual", scope: "selected", semanticRevision: 7, uiRevision: 0 },
});

assert.equal(session.executionMode, "live");
assert.throws(() => loadFixtureTrial(session), /explicitly selected Demo/);
await assert.rejects(runMatchingTrial(session), /Live matching trial is unavailable/);
await assert.rejects(runMatchingTrial({ ...session, plan: null }), /Live matching trial is unavailable/);

const demo = createMatchingDemoSession();
assert.equal(demo.executionMode, "demo");
assert.equal(demo.targetMapId, undefined);
assert.equal(demo.lensCtx, undefined);
const first = await runMatchingTrial(demo);
const second = await runMatchingTrial(demo);
assert.ok(first.proposals.length > 0);
assert.deepEqual(first, second, "offline demo is reproducible");
assert.ok(matchingWriteRefusal(first));
assert.ok(matchingWriteRefusal({ ...first, targetMapId: "user_map",
  proposals: first.proposals.map((p) => ({ ...p, provenance: "llm" })) }), "ranking cannot authorize demo writes");
assert.ok(matchingWriteRefusal({ ...first, executionMode: "live" }), "fixture provenance independently refuses writes");

// ADR-0056 / matching-final-audit F-01: TS must not fabricate a proposal or flip state from an
// allowlist. Rust decides (empty hard region → ambiguous with NO proposed candidate).
{
  const retrieval = {
    candidates: [
      { candidateId: "c1", sessionId: "live", targetId: "t1", outputValues: ["a"], evidenceRevision: 1 },
      { candidateId: "c2", sessionId: "live", targetId: "t2", outputValues: ["b"], evidenceRevision: 1 },
    ],
    proposals: [
      { proposalId: "p-amb", sessionId: "live", mapKey: ["k1"], affectedSourceRows: 1, proposedCandidateId: null,
        alternativeCandidateIds: ["c1", "c2"], state: "ambiguous", provenance: "fuzzy",
        semanticPlanRevision: 7, evidenceRevision: 1, searchIncomplete: false },
      { proposalId: "p-none", sessionId: "live", mapKey: ["k2"], affectedSourceRows: 1, proposedCandidateId: null,
        alternativeCandidateIds: [], state: "no_candidates", provenance: "fuzzy",
        semanticPlanRevision: 7, evidenceRevision: 1, searchIncomplete: false },
    ],
  } as unknown as Parameters<typeof installMatchingRetrieval>[1];
  const installed = installMatchingRetrieval(session, retrieval, {
    allowlistByProposal: { "p-amb": ["c1", "c2"], "p-none": ["c1"] },
  });
  const amb = installed.proposals.find((p) => p.proposalId === "p-amb")!;
  const none = installed.proposals.find((p) => p.proposalId === "p-none")!;
  assert.equal(amb.proposedCandidateId, null, "TS never promotes an allowlist entry to a proposal");
  assert.equal(amb.state, "ambiguous");
  assert.equal(none.state, "no_candidates", "TS never flips no_candidates → proposed");
  assert.equal(none.proposedCandidateId, null);
}

console.log("matching explicit demo trial tests ok");
