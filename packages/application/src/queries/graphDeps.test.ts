import assert from "node:assert/strict";
import { basisQueryFingerprints, downstreamQueryIds, walkUpstreamQueries } from "./graphDeps";
import { externalTarget, type Workspace, type QueryDef } from "../models/pipeline";

const q = (id: string, dependencies: string[]): QueryDef => ({ id, name: id,
  steps: dependencies.length ? [{ type: "Append", payload: { other_query_ids: dependencies } }] : [] });
const graph: Workspace = { focus_query_id: "root", key_maps: [], queries: [
  q("root", ["left", "right"]), q("left", ["leaf"]), q("right", ["leaf"]), q("leaf", ["root"]), q("unrelated", []),
] };
assert.deepEqual([...walkUpstreamQueries(graph, ["root"])].map(x => x.id), ["root", "left", "leaf", "right"]);
assert.deepEqual([...downstreamQueryIds(graph, "leaf")].sort(), ["leaf", "left", "right", "root"]);
assert.deepEqual([...downstreamQueryIds(graph, "unrelated")], ["unrelated"]);
const missing: Workspace = { ...graph, queries: [q("root", ["missing"])] };
assert.equal(basisQueryFingerprints(missing, "root").ok, false);
assert.equal([...walkUpstreamQueries(missing, ["root"])][1]?.query, undefined);
const external: Workspace = { ...graph, queries: [{ id: "root", name: "root", steps: [
  { type: "FromQuery", payload: { query_id: externalTarget("lib", "query", "leaf") } },
] }] };
assert.equal(basisQueryFingerprints(external, "root").ok, false);
const deep: Workspace = { focus_query_id: "0", key_maps: [], queries: Array.from({ length: 12000 }, (_, i) => q(String(i), i === 11999 ? [] : [String(i + 1)])) };
assert.equal([...walkUpstreamQueries(deep, ["0"])].length, 12000);
assert.equal(downstreamQueryIds(deep, "11999").size, 12000);
const unusual: Workspace = { ...graph, queries: [q("__proto__", [])] };
const basis = basisQueryFingerprints(unusual, "__proto__");
assert.ok(basis.ok && Object.hasOwn(basis.defs, "__proto__"));
console.log("graph closure: shared ancestors, cycles, missing/external and 12000-node chain passed");
