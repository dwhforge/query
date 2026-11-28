/**
 * Application instance isolation (ADR-0055).
 * Two bound QueryEditingService instances with different project snapshots
 * must not leak mutations across contexts.
 */
import { emptyProject, type Project } from "../models/pipeline";
import { createQueryEditingService } from "./service";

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
const serviceA = createQueryEditingService(snapA);
const serviceB = createQueryEditingService(snapB);

const derivedA = serviceA.deriveQuery({ queryId: "q_a" });
assert(derivedA.ok, "service A derive");
const derivedB = serviceB.deriveQuery({ queryId: "q_b" });
assert(derivedB.ok, "service B derive");

assert(derivedA.project.id === "alpha", "A keeps alpha project id");
assert(derivedB.project.id === "beta", "B keeps beta project id");
assert(
  derivedA.project.workspace.queries.every((q) => !q.name.includes("beta")),
  "A must not see B's queries",
);
assert(
  derivedB.project.workspace.queries.every((q) => !q.name.includes("alpha")),
  "B must not see A's queries",
);
assert(snapA.workspace.queries.length === 1, "original A snapshot immutable");
assert(snapB.workspace.queries.length === 1, "original B snapshot immutable");

// Bound services still see their construction-time snapshot for stale checks.
const stale = serviceA.appendStep({
  queryId: "q_a",
  step: { type: "Limit", payload: { n: 1 } },
  expectedRevision: "not-the-revision",
});
assert(!stale.ok && stale.error.code === "stale_query", "stale revision refused on A");
assert(serviceB.revision("q_b") !== serviceA.revision("q_a"), "revisions differ per instance");

console.log("ok isolation.test.ts");
