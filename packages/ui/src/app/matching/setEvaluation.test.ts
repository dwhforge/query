import assert from "node:assert/strict";
import { evaluateSet, compareSetEvaluations, type SetEvaluationInput } from "./setEvaluation";

const input = (overrides: Partial<SetEvaluationInput> = {}): SetEvaluationInput => ({
  runId: "r1", producer: "basic", planRevision: 1, contextFingerprint: "same-context",
  sourceScope: "unmatched", sourceComplete: true, targetComplete: true,
  sourceTotal: 4, rightTotal: 3, rightKeys: ['["a"]', '["b"]', '["c"]'],
  rows: [
    { id: "1", left: ["A"], sourceRows: 3, right: ["a"], candidateId: "a", score: .95, alternatives: 1, outcome: "proposed", searchIncomplete: false },
    { id: "2", left: ["B"], sourceRows: 2, right: ["a"], candidateId: "a", score: .9, alternatives: 1, outcome: "proposed", searchIncomplete: false },
    { id: "3", left: ["C"], sourceRows: 1, right: ["b"], candidateId: "b", score: .8, alternatives: 2, outcome: "ambiguous", searchIncomplete: false },
    { id: "4", left: ["D"], sourceRows: 1, right: null, candidateId: null, score: null, alternatives: 0, outcome: "no_proposal", searchIncomplete: false },
  ], ...overrides,
});

{
  const e = evaluateSet(input());
  assert.deepEqual(
    {
      acquiredKeys: e.stats.acquiredKeys,
      acquiredSourceRows: e.stats.acquiredSourceRows,
      proposed: e.stats.proposed,
      ambiguous: e.stats.ambiguous,
      noProposal: e.stats.noProposal,
      incomplete: e.stats.incomplete,
      distinctProposedOutputs: e.stats.distinctProposedOutputs,
      manyToOneOutputGroups: e.stats.manyToOneOutputGroups,
      notAcquired: e.stats.notAcquired,
    },
    {
      acquiredKeys: 4, acquiredSourceRows: 7,
      proposed: 2, ambiguous: 1, noProposal: 1, incomplete: 0,
      distinctProposedOutputs: 1, manyToOneOutputGroups: 1, notAcquired: 0,
    },
  );
}

{
  const e = evaluateSet(input({ sourceComplete: null, sourceTotal: null }));
  assert.equal(e.stats.notAcquired, null);
}

{
  const a = input();
  const rows = a.rows.map((r, i) => i === 0 ? { ...r, searchIncomplete: true } : r);
  const stats = evaluateSet({ ...a, rows }).stats;
  assert.equal(stats.proposed, 1);
  assert.equal(stats.incomplete, 1);
}

{
  assert.throws(() => evaluateSet(input({sourceTotal: 50})), /Complete source coverage/);
  assert.throws(() => evaluateSet(input({rightTotal: 20})), /Complete RIGHT coverage/);
  assert.throws(() => evaluateSet(input({sourceComplete: null, sourceTotal: 1})), /Invalid source total/);
}

{
  const a = input();
  assert.throws(
    () => evaluateSet({ ...a, rows: [...a.rows, { ...a.rows[0]!, id: "duplicate" }] }),
    /one outcome/,
  );
}

{
  const a = evaluateSet(input());
  assert.equal(compareSetEvaluations(a, evaluateSet(input({ sourceScope: "all" }))).comparable, false);
  // rightTotal must match acquired identity set when targetComplete (evaluateSet contract).
  assert.equal(compareSetEvaluations(a, evaluateSet(input({ rightKeys: ['["other"]'], rightTotal: 1 }))).comparable, false);
  assert.equal(compareSetEvaluations(a, evaluateSet(input({ targetComplete: null }))).comparable, false);
}

{
  const a = evaluateSet(input());
  const b = evaluateSet(input({ runId: "r2", rows: input().rows.map(r => r.id === "4"
    ? { ...r, right: ["c"], candidateId: "c", score: .99, outcome: "proposed" as const } : r) }));
  const cmp = compareSetEvaluations(a, b);
  assert.equal(cmp.comparable, true);
  assert.equal(cmp.verifiedSameData, false);
  assert.equal(cmp.unchanged, 3);
  assert.equal(cmp.newProposals, 1);
}

console.log("ok setEvaluation.test.ts");
