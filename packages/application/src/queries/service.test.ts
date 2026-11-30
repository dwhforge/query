/**
 * Query Editing is Host-owned (Rust `query_edit`). These tests pin the Application contract:
 * intent → generated `QueryEditOp` wire mapping, response decoding, transport error
 * normalization and the Application-side compare-and-swap. They use a recording fake Host
 * and contain no edit semantics (those are Rust tests).
 */
import assert from "node:assert/strict";
import type { QueryEditResponse, QueryEditResult } from "@dwhforge/contracts";
import { emptyProject, type Project } from "../models/pipeline";
import { HostRpcError } from "../rpc/hostRpc";
import { FakeQueryEditHost } from "./queryEditFakeHost";
import { acceptQueryEditResult, createQueryEditingService } from "./service";

function fixture(): Project {
  return {
    ...emptyProject("Service"), id: "p", project_uid: "uid", sources: [],
    workspace: { focus_query_id: "a", key_maps: [], queries: [
      { id: "a", name: "A", steps: [{ type: "SqlModel", payload: { raw_sql: "select 1 as id" } }] },
      { id: "b", name: "B", steps: [{ type: "SqlModel", payload: { raw_sql: "select 2 as id" } }] },
    ] },
  };
}
const edited = (p: Project): Project => ({ ...p, name: "edited" });
const okResponse = (project: Project, changed = true): QueryEditResponse =>
  ({ kind: "edit", ok: true, project, changed });

const original = fixture();

// Every op maps to one `query_edit` call carrying the exact bound snapshot.
{
  const host = new FakeQueryEditHost(args => okResponse(args.project, false));
  const service = createQueryEditingService(host, original);
  assert.deepEqual(Object.keys(service).sort(), [
    "appendStep", "applyJoin", "deriveQuery", "moveStep", "prepareRemoveQuery", "removeEdge",
    "removeQuery", "removeStep", "replaceStep", "revision",
  ], "only existing operations and revision, no UI/store ports");

  const step = { type: "Limit", payload: { n: 5 } } as const;
  await service.deriveQuery({ queryId: "a" });
  await service.removeEdge({ queryId: "a", kind: "join", other: "b", stepIndex: 1, selection: { queryId: "a", stepIndex: 1 } });
  await service.removeQuery({ queryId: "a", selection: { queryId: null, stepIndex: null }, expectedRemovalRevision: "r" });
  await service.applyJoin({ queryId: "a", right: "b", pairs: [{ left: "id", right: "id" }], joinType: "left", expectedRevision: "rev" });
  await service.replaceStep({ queryId: "a", index: 0, step });
  await service.moveStep({ queryId: "a", index: 1, direction: -1 });
  await service.appendStep({ queryId: "a", step });
  await service.removeStep({ queryId: "a", index: 0, selectedIndex: null });

  assert.deepEqual(host.calls.map(c => c.command), Array(8).fill("query_edit"));
  assert.ok(host.edits.every(e => e.project === original), "exact bound snapshot sent every time");
  assert.deepEqual(host.edits.map(e => e.op), [
    { op: "deriveQuery", queryId: "a" },
    { op: "removeEdge", queryId: "a", kind: "join", other: "b", stepIndex: 1, selection: { queryId: "a", stepIndex: 1 } },
    { op: "removeQuery", queryId: "a", selection: { queryId: null, stepIndex: null }, expectedRemovalRevision: "r" },
    { op: "applyJoin", queryId: "a", right: "b", pairs: [{ left: "id", right: "id" }], joinType: "left" },
    { op: "replaceStep", queryId: "a", index: 0, step },
    { op: "moveStep", queryId: "a", index: 1, direction: -1 },
    { op: "appendStep", queryId: "a", step },
    { op: "removeStep", queryId: "a", index: 0, selectedIndex: null },
  ]);
  assert.equal(host.edits[3]!.expectedRevision, "rev", "expectedRevision is a request field, not part of the op");
  assert.ok(!("expectedRevision" in host.edits[0]!), "no expectedRevision unless provided");
  assert.ok(!("expectedRevision" in host.edits[3]!.op), "op payload stays the generated shape");
}

// Responses are decoded as generated contracts; kinds are checked, never guessed.
{
  const next = edited(original);
  const host = new FakeQueryEditHost(args => {
    switch (args.op.op) {
      case "revision": return { kind: "revision", revision: args.op.queryId === "a" ? "rev-a" : null };
      case "prepareRemove": return { kind: "prepareRemove", ok: true, queryName: "A", consequences: [], revision: "rm-1" };
      case "deriveQuery": return { kind: "edit", ok: true, project: next, changed: true, navigation: { queryId: "q", stepIndex: 0 } };
      case "applyJoin": return { kind: "edit", ok: false, project: args.project,
        error: { code: "self_join", message: "Cannot join a query to itself" } };
      default: return { kind: "revision", revision: null }; // wrong kind for an edit
    }
  });
  const service = createQueryEditingService(host, original);
  assert.equal(await service.revision("a"), "rev-a");
  assert.equal(await service.revision("missing"), null);
  const prepared = await service.prepareRemoveQuery({ queryId: "a" });
  assert.ok(prepared.ok && prepared.revision === "rm-1");
  const derived = await service.deriveQuery({ queryId: "a" });
  assert.ok(derived.ok && derived.project === next && derived.navigation?.queryId === "q");
  const refused = await service.applyJoin({ queryId: "a", right: "a", pairs: [] });
  assert.ok(!refused.ok && refused.error.code === "self_join" && refused.project === original);
  await assert.rejects(service.appendStep({ queryId: "a", step: { type: "Limit", payload: { n: 1 } } }), /expected an edit response/);
  const revisionAsEdit = createQueryEditingService(new FakeQueryEditHost(() => okResponse(original)), original);
  await assert.rejects(revisionAsEdit.revision("a"), /expected a revision response/);
}

// Transport failures normalize to HostRpcError with the typed kind; nothing is swallowed.
{
  const host = new FakeQueryEditHost(() => {
    throw { message: "bad op", errorDetail: { kind: "validation", message: "bad op" } };
  });
  const service = createQueryEditingService(host, original);
  const error = await service.deriveQuery({ queryId: "a" }).catch((e: unknown) => e);
  assert.ok(error instanceof HostRpcError && error.kind === "validation");
}

// Application CAS (ADR-0056): a Host result may only replace the snapshot it was computed from.
{
  const base = original;
  const computed: QueryEditResult = { ok: true, project: edited(base), changed: true };
  const accepted = acceptQueryEditResult(base, base, computed);
  assert.ok(!accepted.stale && accepted.project === computed.project && accepted.result === computed);

  const newer = { ...base, name: "newer user edit" };
  const stale = acceptQueryEditResult(newer, base, computed);
  assert.ok(stale.stale && stale.project === newer, "stale Host result never overwrites newer state");
  assert.ok(!stale.result.ok && stale.result.error.code === "stale_query" && stale.result.project === newer);

  const noop = acceptQueryEditResult(base, base, { ok: true, project: edited(base), changed: false });
  assert.ok(noop.project === base && noop.result.project === base, "no-op keeps the caller's own reference");

  const refusal: QueryEditResult = { ok: false, project: edited(base),
    error: { code: "query_in_use", message: "in use" } };
  const refused = acceptQueryEditResult(base, base, refusal);
  assert.ok(refused.project === base && !refused.result.ok && refused.result.project === base);
  assert.equal(refused.result.ok === false && refused.result.error.code, "query_in_use");
}

// Standalone callers rebind explicitly to result.project; the service never advances itself.
{
  const states: Project[] = [];
  const host = new FakeQueryEditHost(args => { states.push(args.project); return okResponse(edited(args.project)); });
  const first = await createQueryEditingService(host, original).appendStep({ queryId: "a", step: { type: "Limit", payload: { n: 1 } } });
  assert.ok(first.ok);
  const bound = createQueryEditingService(host, original);
  await bound.deriveQuery({ queryId: "a" });
  await bound.deriveQuery({ queryId: "a" });
  assert.ok(states.every(s => s === original), "bound service keeps its construction-time snapshot");
}

console.log("QueryEditingService (Host-owned query_edit) wire/CAS/error tests passed");
