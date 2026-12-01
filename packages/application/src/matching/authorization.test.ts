import assert from "node:assert/strict";
import type { MatchingAuthorizeJoinSaveResult, MatchingJoinVerified } from "@dwhforge/contracts";
import { matchingAuthorizationRequest, matchingMapRows, authorizationMatchesReview, verificationMatchesAuthorization } from "./authorization";
import type { MatchingTabSession } from "./types";

// Correlation is independent of ordering, producer, and UI navigation state.
const session = { id: "s", basicRun: { id: "r", evidenceRevision: 7, scoreCutoff: .9 },
  plan: { semanticRevision: 3 }, proposals: [], explicitReplaceKeys: ['["A"]'],
  decisions: [ { kind: "confirm_proposed", proposalId: "p1", candidateId: "c1", mapKey: ["A"], origin: "high_confidence_bulk" },
    { kind: "choose_alternative", proposalId: "p2", candidateId: "c2", mapKey: ["B"] } ] } as unknown as MatchingTabSession;
const rows = matchingMapRows({ complete: true, coverage: "complete", rows: [{ fromParts: ["A"], outputValues: ["old"] }] });
const request = matchingAuthorizationRequest(session, { projectUid: "p", projectFile: "/tmp/project" }, rows);
assert.equal(request.producer, "basic");
assert.equal(request.args.mapLive, rows);
assert.equal(request.args.mapBaseline, rows);
assert.deepEqual(request.args.explicitReplaceKeys, [["A"]]);
assert.deepEqual(request.args.decisions.map(d => d.confirmMode), ["automatic", "manual"]);
assert.equal(request.args.projectFile, "/tmp/project");
assert.throws(() => matchingMapRows({ complete: false, coverage: "unavailable", rows: [] }), /unavailable/);
assert.throws(() => matchingAuthorizationRequest({ ...session, explicitReplaceKeys: ['[null]'] }, {}, rows), /Invalid replacement key/);
const materialized = [{ sourceParts: ["A"], candidateId: "c1", outputValues: ["new"] }, { sourceParts: ["B"], candidateId: "c2", outputValues: ["other"] }];
const authorized: MatchingAuthorizeJoinSaveResult = { ok: true, sessionId: "s", runId: "r", evidenceRevision: 7,
  materialized, mergeItems: [], finalDiff: [], finalDiffSummary: { adds: 0, changes: 0, unresolved: 0, affectedSourceRows: 0 } };
assert.ok(authorizationMatchesReview(session, authorized));
assert.ok(authorizationMatchesReview(session, { ...authorized, materialized: [...materialized].reverse() }));
assert.ok(!authorizationMatchesReview(session, { ...authorized, materialized: [materialized[0], materialized[0]] }));
assert.ok(!authorizationMatchesReview(session, { ...authorized, evidenceRevision: 8 }));
assert.ok(!authorizationMatchesReview({ ...session, decisions: [...session.decisions, session.decisions[0]] }, authorized));
const verified: MatchingJoinVerified = { sessionId: "s", runId: "r", evidenceRevision: 7, materialized: [...materialized].reverse() };
assert.ok(verificationMatchesAuthorization(authorized, verified));
assert.ok(!verificationMatchesAuthorization(authorized, { ...verified, runId: "other" }));
assert.ok(!verificationMatchesAuthorization(authorized, { ...verified, materialized: [materialized[0], materialized[0]] }));
assert.ok(!verificationMatchesAuthorization(authorized, { ...verified, materialized: [{ ...materialized[0], outputValues: ["wrong"] }, materialized[1]] }));
console.log("matching authorization request and correlation tests passed");
