import assert from "node:assert/strict";
import { createMatchingDemoSession, matchingWriteRefusal } from "./executionPolicy";
import { loadFixtureTrial, runMatchingTrial } from "./runTrial";
import { emptyMatchingSession } from "./types";

const session = emptyMatchingSession({
  id: "live", title: "Live", entry: "mapping", targetMapId: "user_map", scope: "selected",
  instructionText: "", hasUnsavedDecisions: true, chatCollapsed: false,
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
assert.deepEqual(demo.mapBaseline, []);
const first = await runMatchingTrial(demo);
const second = await runMatchingTrial(demo);
assert.ok(first.proposals.length > 0);
assert.deepEqual(first, second, "offline demo is reproducible");
assert.ok(matchingWriteRefusal(first));
assert.ok(matchingWriteRefusal({ ...first, targetMapId: "user_map",
  proposals: first.proposals.map((p) => ({ ...p, provenance: "llm" })) }), "ranking cannot authorize demo writes");
assert.ok(matchingWriteRefusal({ ...first, executionMode: "live" }), "fixture provenance independently refuses writes");

console.log("matching explicit demo trial tests ok");
