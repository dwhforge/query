import assert from "node:assert/strict";
import { projectGraph } from "./graphAuthority";
import type { Workspace } from "../models/pipeline";

const workspace: Workspace = {
  focus_query_id: "a", key_maps: [], queries: [{ id: "a", name: "a", steps: [] }],
};
const calls: Array<{ command: string; args?: object }> = [];
const projection = { queries: [{ id: "a", upstream: [] }], unresolved: [], reverseClosures: { a: ["a"] } };
const host = {
  async invoke<T>(command: string, args?: object): Promise<T> {
    calls.push({ command, args });
    return projection as T;
  },
};
const actual = await projectGraph(host, workspace, ["a"], false);
assert.deepEqual(actual, projection);
assert.deepEqual(calls, [{ command: "graph_project", args: {
  workspace, includeQueryMaps: false, reverseRoots: ["a"],
} }]);
console.log("Graph Authority uses one batched Host request");
