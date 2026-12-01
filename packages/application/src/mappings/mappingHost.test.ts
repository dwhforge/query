/**
 * Application orchestration over the Rust `mapping_*` Host commands (ADR-0056).
 *
 * The fake host implements NO Mapping semantics: it records requests and answers with scripted,
 * contract-typed responses. Domain behaviour (overwrite refusal, duplicates, protected deps,
 * revisions, gates) is covered by Rust tests in dwh-pipeline / dwh-engine / dwh-host.
 */
import type {
  MappingApplyArgs, MappingApplyResponse, MappingCheckGateArgs, MappingCheckGateResponse,
  MappingCreateArgs, MappingCreateResponse, MappingTuplePlanArgs, MappingTuplePlanResponse,
} from "@dwhforge/contracts";
import type { HostClient } from "../ports/hostClient";
import type { Project, Workspace } from "../models/pipeline";
import {
  acceptMappingResult,
  commitMappingProjectEdit,
  createMappingService,
  STALE_MAPPING_RESULT,
} from "./mappingHost";

function assert(cond: boolean, msg: string) {
  if (!cond) throw new Error(msg);
}

type Script = {
  mapping_tuple_plan?: (a: MappingTuplePlanArgs) => MappingTuplePlanResponse;
  mapping_apply_plan?: (a: MappingApplyArgs) => MappingApplyResponse;
  mapping_create_plan?: (a: MappingCreateArgs) => MappingCreateResponse;
  mapping_check_gate?: (a: MappingCheckGateArgs) => MappingCheckGateResponse;
};
const calls: { command: string; args: unknown }[] = [];
function fakeHost(script: Script): HostClient {
  return {
    invoke: (async (command: string, args?: unknown) => {
      calls.push({ command, args });
      const f = (script as Record<string, ((a: unknown) => unknown) | undefined>)[command];
      if (!f) throw new Error(`unexpected command ${command}`);
      return f(args);
    }) as unknown as HostClient["invoke"],
  };
}

const ws = { queries: [], focus_query_id: "", key_maps: [{ id: "m", name: "m", entries: [{ from_parts: ["a"], output_values: ["b"] }] }] } as unknown as Workspace;
const project = { id: "p", workspace: ws } as unknown as Project;
const probe = { hostQueryId: "h", joinStepIndex: 1, rightQueryId: "r", leftOn: ["k"], rightOn: ["id"] };

async function main() {
  // Tuple resolve / plan: domain refusal is a value, not a transport error.
  {
    const svc = createMappingService(fakeHost({
      mapping_tuple_plan: (a) => a.op.op === "resolve"
        ? { kind: "resolution", resolution: { name: "n", fromColumns: ["from"], outputColumns: ["to"] } }
        : { kind: "refused", message: "Mapping row for a already exists with a different target." },
    }));
    const res = await svc.tuple.resolve(ws, probe, true);
    assert(!("error" in res) && res.name === "n", "resolution surfaced");
    const plan = await svc.tuple.plan(ws, {} as never, [], { batch: true });
    assert("error" in plan && /already exists/.test(plan.error), "overwrite refusal surfaces as error value");
    const sent = calls.at(-1)!.args as MappingTuplePlanArgs;
    assert(sent.op.op === "plan" && sent.op.batch === true, "batch flag forwarded");
    assert(!("authorized" in sent.op), "no authorization is invented");
  }

  // Apply: applyMap collapses upsert → resolve → fold; resolve and refusal map to values.
  {
    const svc = createMappingService(fakeHost({
      mapping_apply_plan: (a) => {
        switch (a.op.op) {
          case "applyMap": return { kind: "refused", message: "Join changed", project: a.project };
          case "joinBindings": return { kind: "joinBindings", bindings: [{ ...probe, mapId: "m" }] };
          case "joinBinding": return { kind: "joinBinding", mapId: "m" };
          case "joinStep": return { kind: "joinStep", index: 3 };
          default: throw new Error(`unexpected ${a.op.op}`);
        }
      },
    }));
    const out = await svc.apply.applyMap(project, ws.key_maps![0]!, {} as never, "left");
    assert(out.status === "refused" && out.error === "Join changed" && out.project === project, "refusal keeps mapping rows");
    assert((await svc.apply.joinBindings(project))[0]!.mapId === "m", "bindings index");
    assert(await svc.apply.joinBinding(project, probe) === "m", "binding probe");
    assert(await svc.apply.joinStep(project, {} as never) === 3, "join step");
    // Read-only ops ship Mappings without row bodies.
    const sent = calls.filter(c => (c.args as MappingApplyArgs).op?.op === "joinBindings").at(-1)!.args as MappingApplyArgs;
    assert(sent.project.workspace.key_maps![0]!.entries.length === 0, "read-only graph lookups do not ship row bodies");
    assert(ws.key_maps![0]!.entries.length === 1, "caller project is untouched");
  }

  // Create: evidence/plan/liveGate refusals are values; clock/id are caller-supplied.
  {
    const svc = createMappingService(fakeHost({
      mapping_create_plan: (a) => a.op.op === "liveGate"
        ? { kind: "refused", message: "Schema changed since review" }
        : a.op.op === "commit" ? { kind: "committed", project: a.project, result: { status: "applied", opId: a.op.opId, mapId: "m", map: ws.key_maps![0]!, message: "ok" } }
        : (() => { throw new Error("unexpected"); })(),
    }));
    const gate = await svc.create.liveGate(project, {} as never, []);
    assert(gate !== true && gate.error.includes("Schema changed"), "live gate refusal");
    const committed = await svc.create.commit(project, "op-1", {} as never);
    assert(committed.result.status === "applied" && committed.result.opId === "op-1", "opId round-trips");
  }

  // Check gate: id/clock supplied by Application; Rust refusal is a value.
  {
    const svc = createMappingService(fakeHost({
      mapping_check_gate: (a) => a.op.op === "allow"
        ? { kind: "refused", message: "Explanation required" }
        : a.op.op === "mapRevision" ? { kind: "revision", revision: "v3:map:m:n=1:h=abc" }
        : (() => { throw new Error("unexpected"); })(),
    }));
    assert(await svc.check.mapRevision(project, "m") === "v3:map:m:n=1:h=abc", "Rust-minted revision passes through opaque");
    const allowed = await svc.check.allow(project, {} as never, "g", " ", "2026-01-01T00:00:00Z");
    assert("error" in allowed && allowed.error.includes("Explanation"), "allow refusal");
    const sent = calls.at(-1)!.args as MappingCheckGateArgs;
    assert(sent.op.op === "allow" && sent.op.now === "2026-01-01T00:00:00Z", "Application supplies the clock");
  }

  // Compare-and-swap acceptance: a slow reply never overwrites newer state.
  {
    const base = project;
    const next = { ...project, id: "next" } as Project;
    const same = acceptMappingResult(base, base, next);
    assert(!same.stale && same.project === next, "accepted when the project is still the base");
    const newer = { ...project, id: "newer" } as Project;
    const moved = acceptMappingResult(newer, base, next);
    assert(moved.stale && moved.project === newer, "stale result discarded");
    assert(STALE_MAPPING_RESULT.length > 0, "stale message exists");
  }

  // Pure / idempotent compute may retry after a stale CAS.
  {
    let bases = [project, { ...project, id: "b2" } as Project];
    let idx = 0;
    let computes = 0;
    const accepted = await commitMappingProjectEdit(
      () => bases[Math.min(idx, bases.length - 1)]!,
      async (base) => {
        computes += 1;
        return { ...base, id: `next-${computes}` } as Project;
      },
      async (base, _next) => {
        // First accept fails (concurrent replace); second succeeds.
        if (idx === 0) {
          idx = 1;
          return false;
        }
        return true;
      },
      "retry",
    );
    assert(computes === 2, `pure op retried after stale: computes=${computes}`);
    assert(accepted.id === "next-2", "published second compute");
  }

  // Non-idempotent compute (ID mint / applyMap) must run once.
  {
    let computes = 0;
    let thrown = false;
    try {
      await commitMappingProjectEdit(
        () => project,
        async (base) => {
          computes += 1;
          return { ...base, id: "minted-once" } as Project;
        },
        async () => false, // always stale
        "once",
      );
    } catch (e) {
      thrown = e instanceof Error && e.message === STALE_MAPPING_RESULT;
    }
    assert(computes === 1, `once policy must not retry: computes=${computes}`);
    assert(thrown, "stale once → STALE_MAPPING_RESULT");
  }

  // Concurrent apply: second once-commit loses CAS without re-invoking Host.
  {
    const atStart = project;
    let hostCalls = 0;
    const replaced = { ...project, id: "replaced-during-flight" } as Project;
    let current = atStart;
    try {
      await commitMappingProjectEdit(
        () => current,
        async (base) => {
          hostCalls += 1;
          current = replaced; // project replaced mid-flight
          return { ...base, id: "apply-result" } as Project;
        },
        async (base, next) => acceptMappingResult(current, base, next).stale === false,
        "once",
      );
      assert(false, "must refuse stale apply");
    } catch (e) {
      assert(e instanceof Error && e.message === STALE_MAPPING_RESULT, "stale apply");
    }
    assert(hostCalls === 1, "apply Host op once");
  }

  console.log("mappingHost.test.ts: ok");
}

main().catch((e) => { console.error(e); process.exit(1); });
