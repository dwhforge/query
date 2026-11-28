/**
 * Cross-host semantic equivalence for shared Application operations (ADR-0055).
 * Desktop and CLI both bind createQueryEditingService(project) — same inputs must
 * yield the same project mutations and error codes.
 */
import { emptyProject, type Project, type TransformationStep } from "../models/pipeline";
import {
  appendStep,
  applyJoin,
  createQueryEditingService,
  deriveQuery,
  removeQuery,
  type QueryEditResult,
} from "./index";

function assert(value: unknown, message: string): asserts value {
  if (!value) throw new Error(message);
}
function equal(actual: unknown, expected: unknown, message: string) {
  assert(
    JSON.stringify(actual) === JSON.stringify(expected),
    `${message}: ${JSON.stringify(actual)} != ${JSON.stringify(expected)}`,
  );
}

const root = (): TransformationStep => ({ type: "LoadCsv", payload: { path: "/data/a.csv" } });
function fixture(): Project {
  return {
    ...emptyProject("equiv"),
    id: "p",
    project_uid: "uid",
    sources: [],
    workspace: {
      focus_query_id: "left",
      key_maps: [],
      queries: [
        { id: "left", name: "Left", steps: [root()] },
        { id: "right", name: "Right", steps: [root()] },
      ],
    },
    canvas: { positions: { left: { x: 0, y: 0 }, right: { x: 1, y: 1 } } },
  };
}

function ok(result: QueryEditResult): Project {
  assert(result.ok, `unexpected error ${!result.ok && result.error.message}`);
  return result.project;
}

/** Simulate two hosts independently importing the same Application API. */
function hostOps(project: Project) {
  const service = createQueryEditingService(project);
  return {
    derive: () => service.deriveQuery({ queryId: "left" }),
    join: () =>
      service.applyJoin({
        queryId: "left",
        right: "right",
        pairs: [{ left: "id", right: "id" }],
        joinType: "left",
      }),
    step: () =>
      service.appendStep({ queryId: "left", step: { type: "Limit", payload: { n: 10 } } }),
    remove: () => service.removeQuery({ queryId: "right" }),
    freeStep: () =>
      appendStep(project, { queryId: "left", step: { type: "Limit", payload: { n: 10 } } }),
  };
}

const base = fixture();
const desktop = hostOps(base);
const cli = hostOps(base);

{
  const a = ok(desktop.derive());
  const b = ok(cli.derive());
  equal(
    a.workspace.queries.map((q) => q.name).sort(),
    b.workspace.queries.map((q) => q.name).sort(),
    "derive query names",
  );
}

{
  const a = ok(desktop.join());
  const b = ok(cli.join());
  const stepA = a.workspace.queries.find((q) => q.id === "left")!.steps.at(-1);
  const stepB = b.workspace.queries.find((q) => q.id === "left")!.steps.at(-1);
  equal(stepA, stepB, "join step shape");
}

{
  const a = ok(desktop.step());
  const b = ok(desktop.freeStep());
  equal(
    a.workspace.queries.find((q) => q.id === "left")!.steps,
    b.workspace.queries.find((q) => q.id === "left")!.steps,
    "service appendStep vs free function",
  );
}

{
  const a = desktop.remove();
  const b = cli.remove();
  assert(a.ok && b.ok, "remove right");
  equal(
    a.project.workspace.queries.map((q) => q.id),
    b.project.workspace.queries.map((q) => q.id),
    "remove query ids",
  );
}

{
  const missing = deriveQuery(base, { queryId: "nope" });
  assert(!missing.ok, "missing query refused");
  const viaService = createQueryEditingService(base).deriveQuery({ queryId: "nope" });
  assert(!viaService.ok, "service missing query refused");
  equal(missing.error.code, viaService.error.code, "error code equivalence");
}

{
  // Standalone applyJoin matches service applyJoin.
  const free = applyJoin(base, {
    queryId: "left",
    right: "right",
    pairs: [{ left: "id", right: "id" }],
  });
  const bound = createQueryEditingService(base).applyJoin({
    queryId: "left",
    right: "right",
    pairs: [{ left: "id", right: "id" }],
  });
  assert(free.ok && bound.ok, "join ok");
  equal(
    free.project.workspace.queries.find((q) => q.id === "left")!.steps.at(-1),
    bound.project.workspace.queries.find((q) => q.id === "left")!.steps.at(-1),
    "free vs bound join",
  );
}

void removeQuery;
console.log("ok crossHostEquivalence.test.ts");
