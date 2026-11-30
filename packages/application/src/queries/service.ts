/**
 * Snapshot-bound Query mutations (ADR-0032, ADR-0056 Phase C).
 *
 * Query Editing semantics — validation, graph rules, removal consequences, revision
 * tokens, navigation intents — are owned by Rust (`dwh_pipeline::query_edit`) and reached
 * through the single Host command `query_edit`. This module only:
 *   - binds an explicit Host + project snapshot,
 *   - maps each editor intent to a generated `QueryEditOp`, and
 *   - orchestrates accepting a result against newer app state (CAS, see
 *     {@link acceptQueryEditResult}).
 * There is no TypeScript fallback implementation of any edit.
 */
import type {
  PrepareRemoveQueryResult,
  QueryEditOp,
  QueryEditResponse,
  QueryEditResult,
} from "@dwhforge/contracts";
import type { Project } from "../models/pipeline";
import type { HostClient } from "../ports/hostClient";
import { createInvoker } from "../rpc/createInvoker";

export type {
  PrepareRemoveQueryOk,
  PrepareRemoveQueryResult,
  QueryEditError,
  QueryEditErrorCode,
  QueryEditFailure,
  QueryEditOp,
  QueryEditResult,
  QueryEditSuccess,
  QueryRemovalConsequence,
  QuerySelection,
} from "@dwhforge/contracts";

type ExpectedRevision = { expectedRevision?: string };
type OpName = QueryEditOp["op"];
/** Editor input for one op: the generated op minus its discriminant. */
type OpInput<N extends OpName> = Omit<Extract<QueryEditOp, { op: N }>, "op">;
type MutatingInput<N extends OpName> = OpInput<N> & ExpectedRevision;

export type QueryEditingService = {
  /** Rust-owned target definition token (`null` when the Query is missing/ambiguous). */
  revision(queryId: string): Promise<string | null>;
  prepareRemoveQuery(input: OpInput<"prepareRemove">): Promise<PrepareRemoveQueryResult>;
  deriveQuery(input: MutatingInput<"deriveQuery">): Promise<QueryEditResult>;
  removeEdge(input: MutatingInput<"removeEdge">): Promise<QueryEditResult>;
  removeQuery(input: MutatingInput<"removeQuery">): Promise<QueryEditResult>;
  applyJoin(input: MutatingInput<"applyJoin">): Promise<QueryEditResult>;
  replaceStep(input: MutatingInput<"replaceStep">): Promise<QueryEditResult>;
  moveStep(input: MutatingInput<"moveStep">): Promise<QueryEditResult>;
  appendStep(input: MutatingInput<"appendStep">): Promise<QueryEditResult>;
  removeStep(input: MutatingInput<"removeStep">): Promise<QueryEditResult>;
};

/**
 * Bind Query Editing to an explicit Host and project snapshot. No commit port and no
 * mutable current-project state: standalone callers bind their next edit to
 * `result.project`; the UI binds to its latest reducer snapshot and accepts the
 * outcome with {@link acceptQueryEditResult}.
 */
export function createQueryEditingService(host: HostClient, project: Project): Readonly<QueryEditingService> {
  const invoke = createInvoker(host);

  async function call(op: QueryEditOp, expectedRevision?: string): Promise<QueryEditResponse> {
    return invoke("query_edit", {
      project,
      op,
      ...(expectedRevision !== undefined ? { expectedRevision } : {}),
    });
  }

  async function edit(op: QueryEditOp, expectedRevision?: string): Promise<QueryEditResult> {
    const response = await call(op, expectedRevision);
    if (response.kind !== "edit") {
      throw new Error(`query_edit: expected an edit response for ${op.op}, got ${response.kind}`);
    }
    return response;
  }

  function mutating<N extends Exclude<OpName, "prepareRemove" | "revision">>(name: N) {
    return (input: MutatingInput<N>): Promise<QueryEditResult> => {
      const { expectedRevision, ...rest } = input as MutatingInput<N> & Record<string, unknown>;
      return edit({ op: name, ...rest } as QueryEditOp, expectedRevision);
    };
  }

  return Object.freeze({
    async revision(queryId) {
      const response = await call({ op: "revision", queryId });
      if (response.kind !== "revision") {
        throw new Error(`query_edit: expected a revision response, got ${response.kind}`);
      }
      return response.revision;
    },
    async prepareRemoveQuery(input) {
      const response = await call({ op: "prepareRemove", ...input });
      if (response.kind !== "prepareRemove") {
        throw new Error(`query_edit: expected a prepareRemove response, got ${response.kind}`);
      }
      return response;
    },
    deriveQuery: mutating("deriveQuery"),
    removeEdge: mutating("removeEdge"),
    removeQuery: mutating("removeQuery"),
    applyJoin: mutating("applyJoin"),
    replaceStep: mutating("replaceStep"),
    moveStep: mutating("moveStep"),
    appendStep: mutating("appendStep"),
    removeStep: mutating("removeStep"),
  });
}

export type QueryEditAcceptance = {
  /** Project the caller should hold after this outcome. */
  project: Project;
  /** Result to surface (a stale-base refusal replaces a Host success). */
  result: QueryEditResult;
  /** True when the Host result was discarded because app state moved on. */
  stale: boolean;
};

/**
 * Application-side compare-and-swap (ADR-0056: Rust owns edit semantics, Application owns
 * sequencing). A Host result computed from `base` may only replace `current` while `current`
 * is still exactly `base`; otherwise it is discarded so a slow Host reply can never overwrite
 * newer app state. Refusals and no-ops keep the caller's own reference (no spurious churn from
 * the deserialized copy the wire returns).
 */
export function acceptQueryEditResult(
  current: Project, base: Project, result: QueryEditResult,
): QueryEditAcceptance {
  if (current !== base) {
    return {
      project: current,
      stale: true,
      result: {
        ok: false,
        project: current,
        error: {
          code: "stale_query",
          message: "Project changed while the edit was in flight. Review the current state and retry.",
        },
      },
    };
  }
  if (!result.ok || !result.changed) {
    return { project: current, stale: false, result: { ...result, project: current } };
  }
  return { project: result.project, stale: false, result };
}
