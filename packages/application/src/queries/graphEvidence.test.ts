import assert from "node:assert/strict";
import type { GraphProjection } from "@dwhforge/contracts";
import type { Workspace } from "../models/pipeline";
import type { HostClient } from "../ports/hostClient";
import {
  GraphEvidenceError, assertGraphEvidence, basisFor, bindGraphEvidence, createGraphEvidenceStore, directUpstreamIds,
  isGraphEvidenceFor, stepEdges, upstreamOf, walkUpstreamFromProjection,
} from "./graphEvidence";

const workspace: Workspace = { focus_query_id: "a", key_maps: [], queries: [
  { id: "a", name: "a", steps: [] }, { id: "b", name: "b", steps: [] },
] };
// Rust-shaped evidence written out explicitly: consumers must trust edges, not step contents.
// `a` has steps: [] in the workspace yet Rust says it depends on b, c (via map), x and xref.
const projection = (): GraphProjection => ({
  queries: [{ id: "a", upstream: ["b", "lookup", "ghost", "xref:r:query:q"] }, { id: "b", upstream: ["a"] }, { id: "lookup", upstream: [] }],
  unresolved: ["ghost", "xref:r:query:q"], reverseClosures: {}, upstreamClosures: {},
  edges: [
    { fromQueryId: "a", toId: "b", stepIndex: 0, kind: "fromQuery" },
    { fromQueryId: "a", toId: "lookup", stepIndex: 1, kind: "queryMap" },
    { fromQueryId: "a", toId: "ghost", stepIndex: 2, kind: "sqlPlaceholder" },
    { fromQueryId: "a", toId: "xref:r:query:q", stepIndex: 3, kind: "join" },
    { fromQueryId: "a", toId: "b", stepIndex: 4, kind: "append" },
    { fromQueryId: "b", toId: "a", stepIndex: 0, kind: "fromQuery" },
  ],
  upstreamKeyMaps: { a: ["m1"] },
  basis: { a: { status: "ok", defs: { a: "[]" }, maps: {} }, bad: { status: "error", error: "External upstream" } },
});

// Readers read Rust facts only.
const p = projection();
assert.deepEqual(upstreamOf(p, "a"), ["b", "lookup", "ghost", "xref:r:query:q"]);
assert.deepEqual(stepEdges(p, "a").map(e => e.stepIndex), [0, 1, 2, 3, 4]);
assert.deepEqual(stepEdges(p, "lookup"), []);
assert.deepEqual(directUpstreamIds(p, "a"), ["b", "ghost", "xref:r:query:q"], "query-backed Mapping edges excluded; deduplicated");
assert.deepEqual(directUpstreamIds(p, "a", true), ["b", "lookup", "ghost", "xref:r:query:q"]);
assert.throws(() => upstreamOf(p, "nope"), GraphEvidenceError);
assert.throws(() => stepEdges(p, "nope"), GraphEvidenceError);
assert.deepEqual(basisFor(p, "a"), { status: "ok", defs: { a: "[]" }, maps: {} });
assert.equal(basisFor(p, "bad").status, "error");
assert.throws(() => basisFor(p, "unrequested"), /request it via basisRoots/);

// Walk: edge-only, preorder, cycle-safe; undeclared/xref ids are yielded as undeclared.
assert.deepEqual([...walkUpstreamFromProjection(p, ["a"])].map(x => [x.id, x.declared]),
  [["a", true], ["b", true], ["lookup", true], ["ghost", false], ["xref:r:query:q", false]]);
assert.deepEqual([...walkUpstreamFromProjection(p, ["a"], { includeQueryMaps: false })].map(x => x.id),
  ["a", "b", "ghost", "xref:r:query:q"]);
assert.deepEqual([...walkUpstreamFromProjection(p, ["a"], { excluded: ["b"] })].map(x => x.id),
  ["a", "lookup", "ghost", "xref:r:query:q"]);

// Binding: evidence is valid only for the exact queries/key_maps revision.
assert.equal(isGraphEvidenceFor(p, workspace), false, "unbound evidence is never trusted");
assert.throws(() => assertGraphEvidence(p, workspace), /stale/);
assert.throws(() => assertGraphEvidence(null, workspace), /missing/);
bindGraphEvidence(p, workspace);
assert.equal(isGraphEvidenceFor(p, workspace), true);
assert.equal(isGraphEvidenceFor(p, { ...workspace, focus_query_id: "b" }), true, "focus is not graph state");
assert.equal(isGraphEvidenceFor(p, { ...workspace, queries: [...workspace.queries] }), false);
assert.equal(isGraphEvidenceFor(p, { ...workspace, key_maps: [] }), false);

// Store: one batched Host call, cached per revision, merged roots, explicit failures.
const calls: Array<Record<string, unknown>> = [];
let failNext = false;
const host: Pick<HostClient, "invoke"> = {
  invoke: (async (command: string, args?: object) => {
    assert.equal(command, "graph_project");
    calls.push(args as Record<string, unknown>);
    if (failNext) { failNext = false; throw new Error("host down"); }
    const a = args as { upstreamRoots: string[]; basisRoots: string[] };
    return { ...projection(), upstreamKeyMaps: Object.fromEntries(a.upstreamRoots.map(r => [r, []])),
      basis: Object.fromEntries(a.basisRoots.map(r => [r, { status: "ok", defs: {}, maps: {} }])) };
  }) as unknown as HostClient["invoke"],
};
const store = createGraphEvidenceStore();
assert.equal(store.peek(workspace), null);
assert.throws(() => store.require(workspace), GraphEvidenceError);
const [first, concurrent] = await Promise.all([
  store.ensure(host, workspace, { upstreamRoots: ["a"] }), store.ensure(host, workspace, { upstreamRoots: ["a"] })]);
assert.equal(first, concurrent);
assert.equal(calls.length, 1, "concurrent identical requests share one Host call");
assert.equal(store.ensure(host, workspace, { upstreamRoots: ["a"] }) instanceof Promise, true);
await store.ensure(host, workspace, { upstreamRoots: ["a"] });
assert.equal(calls.length, 1, "covered request is served from the revision cache");
assert.equal(store.require(workspace, { upstreamRoots: ["a"] }), first);
assert.equal(store.peek(workspace, { upstreamRoots: ["other"] }), null, "uncovered roots are not guessed");
await store.ensure(host, workspace, { basisRoots: ["a"] });
assert.equal(calls.length, 2);
assert.deepEqual(calls[1]!.upstreamRoots, ["a"], "earlier roots are kept when widening");
assert.deepEqual(calls[1]!.basisRoots, ["a"]);
assert.ok(store.peek(workspace, { upstreamRoots: ["a"], basisRoots: ["a"] }));
const edited = { ...workspace, queries: [...workspace.queries] };
assert.equal(store.peek(edited), null, "new revision → stale");
failNext = true;
await assert.rejects(store.ensure(host, edited), /host down/);
assert.equal(store.peek(edited), null, "failure leaves no partial evidence");
const next = await store.ensure(host, edited);
assert.ok(isGraphEvidenceFor(next, edited) && !isGraphEvidenceFor(next, workspace));

// Mapping rows are shipped only when basis evidence needs them.
const seeded: Workspace = { ...workspace, key_maps: [{ id: "m", name: "m", entries: [{ from_parts: ["a"], output_values: ["b"] }] } as never] };
calls.length = 0;
await createGraphEvidenceStore().ensure(host, seeded, { upstreamRoots: ["a"] });
assert.deepEqual((calls[0]!.workspace as Workspace).key_maps![0]!.entries, [], "edges/closures need no Mapping rows");
await createGraphEvidenceStore().ensure(host, seeded, { basisRoots: ["a"] });
assert.equal((calls[1]!.workspace as Workspace).key_maps![0]!.entries.length, 1, "seed content is basis evidence");
assert.equal(seeded.key_maps![0]!.entries.length, 1, "caller workspace untouched");

console.log("graphEvidence tests passed");
