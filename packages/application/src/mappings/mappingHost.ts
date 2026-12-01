/**
 * Mapping domain over the Host (ADR-0056 Phase D).
 *
 * Tuple planning, Apply resolve/commit, Mapping-create planning and MappingCheck authority gates are
 * owned by Rust (`dwh_engine::mapping_tuple_plan`, `dwh_pipeline::{mapping_apply, mapping_create,
 * mapping_check}`, `dwh_engine::mapping_check_remap`) and reached through four db-free Host commands:
 * `mapping_tuple_plan`, `mapping_apply_plan`, `mapping_create_plan`, `mapping_check_gate`.
 *
 * This module is ORCHESTRATION only: it maps editor intent to generated ops, unwraps typed responses,
 * and never decides legality. A domain refusal comes back as `{ error }`/`refused` (a normal outcome,
 * not a transport failure). Results that carry a project are computed from the snapshot passed in;
 * the caller accepts them by compare-and-swap ({@link acceptMappingResult}) exactly like Query edits.
 * There is no TypeScript fallback for any operation here.
 */
import type {
  ApplyCommitResult,
  ApplyPlan,
  ApplySide,
  ApplyUserChoice,
  CheckRunDraft,
  ConfirmRemapCommit,
  ConfirmRemapCommitResult,
  ConfirmRemapPlan,
  FrozenRemapPreview,
  JoinBindingProbe,
  JoinMapBinding,
  KeyMapDef,
  KeyMapEntry,
  KeyMapJoinCtx,
  MappingApplyOp,
  MappingApplyResponse,
  MappingCheck,
  MappingCheckGateResponse,
  MappingCheckOp,
  MappingCreateApplyResult,
  MappingCreateDraft,
  MappingCreateOp,
  MappingCreatePlan,
  MappingCreateResponse,
  MappingTuplePlanOp,
  MappingTuplePlanResponse,
  MatchingMergeItem,
  NewCheckInput,
  NewCheckResult,
  OpenTabDraft,
  Project,
  RecordedCheckRun,
  SchemaEvidence,
  TupleMappingPlan,
  TupleMappingResolution,
  TupleMappingSelection,
  Workspace,
} from "@dwhforge/contracts";
import type { HostClient } from "../ports/hostClient";
import { createInvoker } from "../rpc/createInvoker";

export type {
  ApplyCommitResult,
  ApplyPlan,
  ApplyUserChoice,
  ConfirmRemapCommitResult,
  ConfirmRemapPlan,
  FrozenRemapPreview,
  JoinBindingProbe,
  JoinMapBinding,
  KeyMapJoinCtx,
  MappingCreateApplyResult,
  MappingCreateDraft,
  MappingCreatePlan,
  NewCheckResult,
  RecordedCheckRun,
  SchemaEvidence,
  TupleMappingPlan,
  TupleMappingResolution,
  TupleMappingSelection,
};

export type Refused = { error: string };

export type AppliedMap =
  | { status: "applied"; project: Project; plan: ApplyPlan; result: ApplyCommitResult }
  | { status: "refused"; error: string; /** Mapping upsert already folded (scalar path keeps rows). */ project?: Project };

export type MappingService = Readonly<{
  tuple: {
    resolve(workspace: Workspace, probe: JoinBindingProbe, strict: boolean): Promise<TupleMappingResolution | Refused>;
    /** `batch=false` is the single-row Suggest Right path (never authorizes replacement). */
    plan(
      workspace: Workspace,
      ctx: KeyMapJoinCtx,
      selections: TupleMappingSelection[],
      opts?: { batch?: boolean; authorized?: readonly MatchingMergeItem[] },
    ): Promise<TupleMappingPlan | Refused>;
  };
  apply: {
    resolve(project: Project, map: KeyMapDef, ctx: KeyMapJoinCtx, side: ApplySide, choice?: ApplyUserChoice): Promise<ApplyPlan | Refused>;
    commit(project: Project, plan: ApplyPlan): Promise<{ project: Project; result: ApplyCommitResult }>;
    /** Atomic Mapping + Apply (upsert, resolve, fold). */
    applyMap(project: Project, map: KeyMapDef, ctx: KeyMapJoinCtx, side: ApplySide, choice?: ApplyUserChoice): Promise<AppliedMap>;
    upsert(project: Project, map: KeyMapDef): Promise<Project>;
    remove(project: Project, mapId: string): Promise<{ project: Project; removed: number }>;
    joinBinding(project: Project, probe: JoinBindingProbe): Promise<string | undefined>;
    /** Every Join with a wired Mapping (filter by map id for sync readers). */
    joinBindings(project: Project): Promise<JoinMapBinding[]>;
    joinStep(project: Project, ctx: KeyMapJoinCtx): Promise<number | undefined>;
  };
  create: {
    evidence(project: Project, queryId: string, outputColumns: string[], upstreamColumns: string[] | null): Promise<SchemaEvidence | Refused>;
    plan(project: Project, draft: MappingCreateDraft, schemas: SchemaEvidence[]): Promise<MappingCreatePlan | Refused>;
    liveGate(project: Project, plan: MappingCreatePlan, live: SchemaEvidence[]): Promise<true | Refused>;
    commit(project: Project, opId: string, plan: MappingCreatePlan): Promise<{ project: Project; result: MappingCreateApplyResult }>;
  };
  check: {
    mapRevision(project: Project, mapId: string): Promise<string>;
    freeze(project: Project, check: MappingCheck, now: string): Promise<FrozenRemapPreview | Refused>;
    createCheck(project: Project, input: NewCheckInput): Promise<NewCheckResult>;
    recordRun(project: Project, check: MappingCheck, draft: CheckRunDraft): Promise<RecordedCheckRun>;
    allow(project: Project, check: MappingCheck, groupKey: string, explanation: string, now: string): Promise<MappingCheck | Refused>;
    confirm(
      project: Project,
      frozen: FrozenRemapPreview,
      checks: MappingCheck[],
      extras?: { priorEntries?: KeyMapEntry[]; openTab?: OpenTabDraft },
    ): Promise<ConfirmRemapPlan | Refused>;
    commitConfirm(project: Project, intent: ConfirmRemapCommit): Promise<{ project: Project; result: ConfirmRemapCommitResult }>;
  };
}>;

/** Read-only ops never need row bodies: do not ship every Mapping's entries for a graph lookup. */
function lightProject(project: Project): Project {
  const maps = project.workspace.key_maps ?? [];
  if (maps.every(m => m.entries.length === 0)) return project;
  return { ...project, workspace: { ...project.workspace, key_maps: maps.map(m => (m.entries.length ? { ...m, entries: [] } : m)) } };
}

export function createMappingService(host: HostClient): MappingService {
  const invoke = createInvoker(host);
  const unexpected = (command: string, op: string, kind: string): never => {
    throw new Error(`${command}: unexpected ${kind} response for ${op}`);
  };

  const tuple = (workspace: Workspace, op: MappingTuplePlanOp): Promise<MappingTuplePlanResponse> =>
    invoke("mapping_tuple_plan", { workspace, op });
  const apply = (project: Project, op: MappingApplyOp): Promise<MappingApplyResponse> => invoke("mapping_apply_plan", { project, op });
  const create = (project: Project, op: MappingCreateOp): Promise<MappingCreateResponse> =>
    invoke("mapping_create_plan", { project, op });
  const gate = (project: Project, op: MappingCheckOp): Promise<MappingCheckGateResponse> => invoke("mapping_check_gate", { project, op });

  return Object.freeze({
    tuple: {
      async resolve(workspace, probe, strict) {
        const r = await tuple(workspace, { op: "resolve", probe, strict });
        if (r.kind === "resolution") return r.resolution;
        return r.kind === "refused" ? { error: r.message } : unexpected("mapping_tuple_plan", "resolve", r.kind);
      },
      async plan(workspace, ctx, selections, opts) {
        const r = await tuple(workspace, {
          op: "plan", ctx, selections, batch: opts?.batch ?? false,
          ...(opts?.authorized ? { authorized: [...opts.authorized] } : {}),
        });
        if (r.kind === "plan") return r.plan;
        return r.kind === "refused" ? { error: r.message } : unexpected("mapping_tuple_plan", "plan", r.kind);
      },
    },
    apply: {
      async resolve(project, map, ctx, side, choice) {
        const r = await apply(project, { op: "resolve", map, ctx, side, ...(choice ? { choice } : {}) });
        if (r.kind === "plan") return r.plan;
        return r.kind === "refused" ? { error: r.message } : unexpected("mapping_apply_plan", "resolve", r.kind);
      },
      async commit(project, plan) {
        const r = await apply(project, { op: "commit", plan });
        return r.kind === "committed" ? { project: r.project, result: r.result } : unexpected("mapping_apply_plan", "commit", r.kind);
      },
      async applyMap(project, map, ctx, side, choice) {
        const r = await apply(project, { op: "applyMap", map, ctx, side, ...(choice ? { choice } : {}) });
        if (r.kind === "applied") return { status: "applied", project: r.project, plan: r.plan, result: r.result };
        return r.kind === "refused" ? { status: "refused", error: r.message, project: r.project } : unexpected("mapping_apply_plan", "applyMap", r.kind);
      },
      async upsert(project, map) {
        const r = await apply(project, { op: "upsert", map });
        return r.kind === "project" ? r.project : unexpected("mapping_apply_plan", "upsert", r.kind);
      },
      async remove(project, mapId) {
        const r = await apply(project, { op: "delete", mapId });
        return r.kind === "deleted" ? { project: r.project, removed: r.removed } : unexpected("mapping_apply_plan", "delete", r.kind);
      },
      async joinBinding(project, probe) {
        const r = await apply(lightProject(project), { op: "joinBinding", probe });
        return r.kind === "joinBinding" ? r.mapId : unexpected("mapping_apply_plan", "joinBinding", r.kind);
      },
      async joinBindings(project) {
        const r = await apply(lightProject(project), { op: "joinBindings" });
        return r.kind === "joinBindings" ? r.bindings : unexpected("mapping_apply_plan", "joinBindings", r.kind);
      },
      async joinStep(project, ctx) {
        const r = await apply(lightProject(project), { op: "joinStep", ctx });
        return r.kind === "joinStep" ? r.index : unexpected("mapping_apply_plan", "joinStep", r.kind);
      },
    },
    create: {
      async evidence(project, queryId, outputColumns, upstreamColumns) {
        const r = await create(project, { op: "evidence", queryId, outputColumns, ...(upstreamColumns ? { upstreamColumns } : {}) });
        if (r.kind === "evidence") return r.evidence;
        return r.kind === "refused" ? { error: r.message } : unexpected("mapping_create_plan", "evidence", r.kind);
      },
      async plan(project, draft, schemas) {
        const r = await create(project, { op: "plan", draft, schemas });
        if (r.kind === "plan") return r.plan;
        return r.kind === "refused" ? { error: r.message } : unexpected("mapping_create_plan", "plan", r.kind);
      },
      async liveGate(project, plan, live) {
        const r = await create(project, { op: "liveGate", plan, live });
        if (r.kind === "confirmed") return true;
        return r.kind === "refused" ? { error: r.message } : unexpected("mapping_create_plan", "liveGate", r.kind);
      },
      async commit(project, opId, plan) {
        const r = await create(project, { op: "commit", opId, plan });
        return r.kind === "committed" ? { project: r.project, result: r.result } : unexpected("mapping_create_plan", "commit", r.kind);
      },
    },
    check: {
      async mapRevision(project, mapId) {
        const r = await gate(lightProject(project), { op: "mapRevision", mapId });
        return r.kind === "revision" ? r.revision : unexpected("mapping_check_gate", "mapRevision", r.kind);
      },
      async freeze(project, check, now) {
        const r = await gate(project, { op: "freeze", check, now });
        if (r.kind === "frozen") return r.frozen;
        return r.kind === "refused" ? { error: r.message } : unexpected("mapping_check_gate", "freeze", r.kind);
      },
      async createCheck(project, input) {
        const r = await gate(lightProject(project), { op: "createCheck", input });
        return r.kind === "newCheck" ? r.result : unexpected("mapping_check_gate", "createCheck", r.kind);
      },
      async recordRun(project, check, draft) {
        const r = await gate(project, { op: "recordRun", check, draft });
        return r.kind === "recorded" ? r.recorded : unexpected("mapping_check_gate", "recordRun", r.kind);
      },
      async allow(project, check, groupKey, explanation, now) {
        const r = await gate(lightProject(project), { op: "allow", check, groupKey, explanation, now });
        if (r.kind === "allowed") return r.check;
        return r.kind === "refused" ? { error: r.message } : unexpected("mapping_check_gate", "allow", r.kind);
      },
      async confirm(project, frozen, checks, extras) {
        const r = await gate(project, {
          op: "confirm", frozen, checks,
          ...(extras?.priorEntries ? { priorEntries: extras.priorEntries } : {}),
          ...(extras?.openTab ? { openTab: extras.openTab } : {}),
        });
        if (r.kind === "confirmable") return r.plan;
        return r.kind === "refused" ? { error: r.message } : unexpected("mapping_check_gate", "confirm", r.kind);
      },
      async commitConfirm(project, intent) {
        const r = await gate(project, { op: "commitConfirm", intent });
        return r.kind === "committed" ? { project: r.project, result: r.result } : unexpected("mapping_check_gate", "commitConfirm", r.kind);
      },
    },
  });
}

/**
 * Application-side compare-and-swap (ADR-0056: Rust owns Mapping semantics, Application owns
 * sequencing). A Host result computed from `base` may replace `current` only while `current` is
 * still exactly `base`; otherwise it is discarded so a slow reply never overwrites newer state.
 */
export function acceptMappingResult(current: Project, base: Project, next: Project): { project: Project; stale: boolean } {
  return current === base ? { project: next, stale: false } : { project: current, stale: true };
}

/** User-facing refusal for a discarded (stale) Host result. */
export const STALE_MAPPING_RESULT = "Project changed while the Mapping operation was in flight. Review the current state and retry.";

/**
 * Policy for publishing a Host-computed Project edit via CAS.
 *
 * - `retry` — pure / idempotent compute (re-run against a fresher base is safe).
 * - `once` — compute may mint IDs or perform non-idempotent Host work; never auto-retry.
 */
export type MappingCommitPolicy = "retry" | "once";

export type MappingCommitAccept = (base: Project, next: Project) => Promise<boolean>;

/**
 * Sequence a Mapping Project mutation: compute against the latest base, then CAS-publish.
 * Retries only when `policy === "retry"` (max 3). Non-idempotent ops must use `"once"`.
 */
export async function commitMappingProjectEdit(
  getBase: () => Project,
  compute: (base: Project) => Promise<Project>,
  accept: MappingCommitAccept,
  policy: MappingCommitPolicy = "retry",
): Promise<Project> {
  const attempts = policy === "retry" ? 3 : 1;
  for (let attempt = 0; attempt < attempts; attempt++) {
    const base = getBase();
    const next = await compute(base);
    if (await accept(base, next)) return next;
  }
  throw new Error(STALE_MAPPING_RESULT);
}
