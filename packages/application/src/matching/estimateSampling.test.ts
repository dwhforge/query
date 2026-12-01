import assert from "node:assert/strict";
import { DEFAULT_ESTIMATE_SAMPLE_PERCENT, estimateAcquiredEvaluation, validateEstimateSamplePercent } from "./estimateSampling";
import { evaluateSet } from "./setEvaluation";

const evaluation = evaluateSet({
  runId: "r", producer: "basic", planRevision: 1, contextFingerprint: "context",
  sourceScope: "unmatched", sourceComplete: true, targetComplete: true,
  sourceTotal: 100, rightTotal: 5, rightKeys: ["a", "b", "c", "d", "e"],
  rows: Array.from({ length: 100 }, (_, i) => ({
    id: `p${i}`, left: [`source-${i}`], sourceRows: 1,
    right: i % 4 === 0 ? null : [`right-${i % 5}`], candidateId: i % 4 === 0 ? null : `c${i}`,
    score: i % 4 === 0 ? null : 0.9, alternatives: 0,
    outcome: (i % 4 === 0 ? "no_proposal" : "proposed") as "no_proposal" | "proposed",
    searchIncomplete: false,
  })),
});

{
  const before = JSON.stringify(evaluation);
  const out = estimateAcquiredEvaluation(evaluation);
  assert.equal(out.requestedPercent, DEFAULT_ESTIMATE_SAMPLE_PERCENT);
  assert.equal(out.sampledKeys, 5);
  assert.equal(out.acquiredKeys, 100);
  assert.equal(out.basis, "acquired_evaluation_only");
  assert.equal(Object.values(out.projectedAcquired).reduce((a,b)=>a+b,0), 100);
  assert.equal(JSON.stringify(evaluation), before);
}

{
  assert.deepEqual(
    estimateAcquiredEvaluation(evaluation, 17).sampled,
    estimateAcquiredEvaluation({ ...evaluation, rows: [...evaluation.rows].reverse() }, 17).sampled,
  );
}

{
  for (const p of [0, -1, 100.1, NaN, Infinity]) {
    assert.throws(() => validateEstimateSamplePercent(p));
  }
  assert.equal(estimateAcquiredEvaluation(evaluation, 100).sampledKeys, 100);
  assert.equal(estimateAcquiredEvaluation(evaluation, 1).sampledKeys, 1);
}

{
  const rows = [{ ...evaluation.rows[0]!, outcome: "proposed" as const, right: ["right"], candidateId: "c0", searchIncomplete: true }];
  const set = evaluateSet({runId: "r", producer: "basic", planRevision: 1, contextFingerprint: "c", sourceScope: "all",
    sourceComplete: true, targetComplete: true, sourceTotal: 1, rightTotal: 1, rightKeys: ["right"], rows});
  const out = estimateAcquiredEvaluation(set);
  assert.equal(out.sampled.incomplete, 1);
  assert.equal(out.sampled.proposed, 0);
}

console.log("ok estimateSampling.test.ts");
