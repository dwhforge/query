/**
 * Cross-host equivalence (ADR-0055 / ADR-0056): Desktop and CLI bind the same Application
 * `createQueryEditingService(host, project)`; Query Editing semantics live in Rust, so
 * equivalence means identical `query_edit` requests for identical intents and identical
 * pass-through of Host outcomes (including typed error codes).
 */
import assert from "node:assert/strict";
import type { QueryEditResponse } from "@dwhforge/contracts";
import { createApplication } from "../createApplication";
import { emptyProject, type Project, type TransformationStep } from "../models/pipeline";
import { FakeQueryEditHost } from "./queryEditFakeHost";
import { createQueryEditingService } from "./index";

const root = (): TransformationStep => ({ type: "LoadCsv", payload: { path: "/data/a.csv" } });
const base: Project = {
  ...emptyProject("equiv"), id: "p", project_uid: "uid", sources: [],
  workspace: { focus_query_id: "left", key_maps: [], queries: [
    { id: "left", name: "Left", steps: [root()] },
    { id: "right", name: "Right", steps: [root()] },
  ] },
  canvas: { positions: { left: { x: 0, y: 0 }, right: { x: 1, y: 1 } } },
};

const scripted = (args: { project: Project; op: { op: string } }): QueryEditResponse =>
  args.op.op === "deriveQuery" && (args as { op: { queryId?: string } }).op.queryId === "nope"
    ? { kind: "edit", ok: false, project: args.project, error: { code: "query_not_found", message: "Source Query no longer exists." } }
    : { kind: "edit", ok: true, project: args.project, changed: false };

function intents(service: ReturnType<typeof createQueryEditingService>) {
  return [
    () => service.deriveQuery({ queryId: "left" }),
    () => service.applyJoin({ queryId: "left", right: "right", pairs: [{ left: "id", right: "id" }], joinType: "left" }),
    () => service.appendStep({ queryId: "left", step: { type: "Limit", payload: { n: 10 } } }),
    () => service.removeQuery({ queryId: "right" }),
    () => service.deriveQuery({ queryId: "nope" }),
  ];
}

const desktopHost = new FakeQueryEditHost(scripted as never);
const cliHost = new FakeQueryEditHost(scripted as never);
// Desktop binds via the Application facade; CLI via the standalone factory.
const desktop = intents(createApplication({ host: desktopHost }).queries.edit(base));
const cli = intents(createQueryEditingService(cliHost, base));
const desktopResults = [];
const cliResults = [];
for (let i = 0; i < desktop.length; i++) {
  desktopResults.push(await desktop[i]!());
  cliResults.push(await cli[i]!());
}

assert.deepEqual(desktopHost.edits, cliHost.edits, "identical query_edit requests from both hosts");
assert.equal(desktopHost.edits.length, 5);
assert.ok(desktopHost.edits.every(e => e.project === base), "snapshot-bound");
assert.deepEqual(desktopResults.map(r => r.ok), cliResults.map(r => r.ok));
const bad = desktopResults[4]!;
assert.ok(!bad.ok && bad.error.code === "query_not_found" && !cliResults[4]!.ok, "typed error code passes through");

console.log("ok crossHostEquivalence.test.ts");
