/**
 * Application instance isolation (ADR-0055).
 * Two Application instances with distinct Host clients and project snapshots must not leak
 * requests or snapshots across contexts (Query Editing semantics are Host-owned, ADR-0056).
 */
import { emptyProject, type Project } from "../models/pipeline";
import { createApplication } from "../createApplication";
import { FakeQueryEditHost } from "./queryEditFakeHost";

function assert(value: unknown, message: string): asserts value {
  if (!value) throw new Error(message);
}

function project(name: string, queryId: string): Project {
  return {
    ...emptyProject(name),
    id: name,
    project_uid: `uid-${name}`,
    sources: [],
    workspace: {
      focus_query_id: queryId,
      key_maps: [],
      queries: [
        {
          id: queryId,
          name: queryId,
          steps: [{ type: "SqlModel", payload: { raw_sql: `select '${name}' as v` } }],
        },
      ],
    },
  };
}

const snapA = project("alpha", "q_a");
const snapB = project("beta", "q_b");
const hostA = new FakeQueryEditHost(args => ({ kind: "edit", ok: true, project: args.project, changed: false }));
const hostB = new FakeQueryEditHost(args => ({ kind: "edit", ok: true, project: args.project, changed: false }));
const serviceA = createApplication({ host: hostA }).queries.edit(snapA);
const serviceB = createApplication({ host: hostB }).queries.edit(snapB);

const derivedA = await serviceA.deriveQuery({ queryId: "q_a" });
const derivedB = await serviceB.deriveQuery({ queryId: "q_b" });
assert(derivedA.ok && derivedB.ok, "both edits answered by their own Host");

assert(hostA.edits.length === 1 && hostB.edits.length === 1, "one request per Host");
assert(hostA.edits[0]!.project === snapA, "A sends only its own snapshot");
assert(hostB.edits[0]!.project === snapB, "B sends only its own snapshot");
assert(hostA.edits[0]!.project.id === "alpha" && hostB.edits[0]!.project.id === "beta", "no cross-contamination");
assert(derivedA.project.id === "alpha" && derivedB.project.id === "beta", "results stay with their project");
assert(snapA.workspace.queries.length === 1 && snapB.workspace.queries.length === 1, "snapshots untouched");

// Later calls on a bound service keep its construction-time snapshot.
await serviceA.appendStep({ queryId: "q_a", step: { type: "Limit", payload: { n: 1 } }, expectedRevision: "r" });
assert(hostA.edits[1]!.project === snapA && hostB.edits.length === 1, "A stays bound to A; B saw nothing");

console.log("ok isolation.test.ts");
