/**
 * Rust-owned graph evidence for synchronous readers (ADR-0056, Phase 1c).
 *
 * `GraphProjection` is produced only by Host `graph_project`. This module never infers edges,
 * closures or schema basis from steps: it fetches (async), remembers which exact document
 * revision (queries + key_maps identity) the facts belong to, and lets sync readers consume
 * them. Missing / stale / uncovered evidence THROWS — there is no local graph-walk fallback.
 */
import type { GraphBasisResult, GraphEdge, GraphProjection } from "@dwhforge/contracts";
import type { Workspace } from "../models/pipeline";
import type { HostClient } from "../ports/hostClient";
import { projectGraph } from "./graphAuthority";

export class GraphEvidenceError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "GraphEvidenceError";
  }
}

/** Roots to request from Rust. Edges for the whole document are always included. */
export type GraphEvidenceRequest = {
  /** Applied-Mapping membership of the upstream closure (preview transport). */
  upstreamRoots?: readonly string[];
  /** Strict schema basis per root (Mapping Create / Apply revision). */
  basisRoots?: readonly string[];
  reverseRoots?: readonly string[];
};

type Revision = { queries: unknown; keyMaps: unknown };
const bindings = new WeakMap<GraphProjection, Revision>();
const revisionOf = (workspace: Workspace): Revision => ({ queries: workspace.queries, keyMaps: workspace.key_maps });

/** Record the exact immutable document revision `projection` describes. Host results only. */
export function bindGraphEvidence(projection: GraphProjection, workspace: Workspace): GraphProjection {
  bindings.set(projection, revisionOf(workspace));
  return projection;
}

/** True only when `projection` was produced for exactly this queries/key_maps revision. */
export function isGraphEvidenceFor(projection: GraphProjection | null | undefined, workspace: Workspace): boolean {
  const bound = projection && bindings.get(projection);
  return !!bound && bound.queries === workspace.queries && bound.keyMaps === workspace.key_maps;
}

export function assertGraphEvidence(projection: GraphProjection | null | undefined, workspace: Workspace): GraphProjection {
  if (!projection) throw new GraphEvidenceError("Graph evidence is missing for this project revision.");
  if (!isGraphEvidenceFor(projection, workspace)) {
    throw new GraphEvidenceError("Graph evidence is stale: the Project changed after Rust projected the graph.");
  }
  return projection;
}

const subset = (want: readonly string[] | undefined, have: readonly string[] | undefined) =>
  (want ?? []).every(r => (have ?? []).includes(r));
/** Roots are only recorded after Rust answered for them, so request coverage == evidence coverage. */
function covers(have: GraphEvidenceRequest, want: GraphEvidenceRequest): boolean {
  return subset(want.upstreamRoots, have.upstreamRoots) && subset(want.basisRoots, have.basisRoots) &&
    subset(want.reverseRoots, have.reverseRoots);
}

/** Without basis roots Rust needs no Mapping rows to produce edges/closures: do not ship them. */
function transportWorkspace(workspace: Workspace, withMapContent: boolean): Workspace {
  const maps = workspace.key_maps ?? [];
  if (withMapContent || maps.every(m => m.entries.length === 0)) return workspace;
  return { ...workspace, key_maps: maps.map(m => (m.entries.length === 0 ? m : { ...m, entries: [] })) };
}

const union = (a: readonly string[] | undefined, b: readonly string[] | undefined) =>
  [...new Set([...(a ?? []), ...(b ?? [])])];

/** Holds the last projection (and the roots it covers) for one workspace revision. */
export function createGraphEvidenceStore() {
  let current: { workspace: Revision; projection: GraphProjection; req: GraphEvidenceRequest } | null = null;
  let pending: { workspace: Revision; req: GraphEvidenceRequest; promise: Promise<GraphProjection> } | null = null;
  const sameRevision = (r: Revision, w: Workspace) => r.queries === w.queries && r.keyMaps === w.key_maps;

  const store = {
    /** Fresh evidence covering `req`, or null (never a partial/stale answer). */
    peek(workspace: Workspace, req: GraphEvidenceRequest = {}): GraphProjection | null {
      return current && sameRevision(current.workspace, workspace) && covers(current.req, req)
        ? current.projection : null;
    },
    /** Sync reader: throws GraphEvidenceError when evidence is missing/stale/uncovered. */
    require(workspace: Workspace, req: GraphEvidenceRequest = {}): GraphProjection {
      const hit = store.peek(workspace, req);
      if (!hit) throw new GraphEvidenceError("Graph evidence is missing or stale; await ensureGraphEvidence first.");
      return hit;
    },
    async ensure(host: Pick<HostClient, "invoke">, workspace: Workspace, req: GraphEvidenceRequest = {}): Promise<GraphProjection> {
      const hit = store.peek(workspace, req);
      if (hit) return hit;
      if (pending && sameRevision(pending.workspace, workspace) && covers(pending.req, req)) return pending.promise;
      const prior = current && sameRevision(current.workspace, workspace) ? current.req : undefined;
      const wanted: GraphEvidenceRequest = {
        upstreamRoots: union(prior?.upstreamRoots, req.upstreamRoots),
        basisRoots: union(prior?.basisRoots, req.basisRoots),
        reverseRoots: union(prior?.reverseRoots, req.reverseRoots),
      };
      const revision = revisionOf(workspace);
      const promise = projectGraph(host as HostClient, transportWorkspace(workspace, (wanted.basisRoots?.length ?? 0) > 0),
        [...(wanted.reverseRoots ?? [])], true, [...(wanted.upstreamRoots ?? [])], [...(wanted.basisRoots ?? [])])
        .then(projection => {
          bindGraphEvidence(projection, workspace);
          if (!current || !sameRevision(current.workspace, workspace) || !covers(current.req, wanted)) {
            current = { workspace: revision, projection, req: wanted };
          }
          return projection;
        })
        .finally(() => { if (pending?.promise === promise) pending = null; });
      pending = { workspace: revision, req: wanted, promise };
      return promise;
    },
    clear() { current = null; pending = null; },
  };
  return store;
}

export type GraphEvidenceStore = ReturnType<typeof createGraphEvidenceStore>;

const defaultStore = createGraphEvidenceStore();
export const ensureGraphEvidence = (host: Pick<HostClient, "invoke">, workspace: Workspace, req?: GraphEvidenceRequest) =>
  defaultStore.ensure(host, workspace, req);
export const peekGraphEvidence = (workspace: Workspace, req?: GraphEvidenceRequest) => defaultStore.peek(workspace, req);
export const requireGraphEvidence = (workspace: Workspace, req?: GraphEvidenceRequest) => defaultStore.require(workspace, req);

// ---- Pure readers over Rust facts (no step parsing) -------------------------------------

const edgeIndexes = new WeakMap<GraphProjection, Map<string, GraphEdge[]>>();
function edgeIndex(projection: GraphProjection): Map<string, GraphEdge[]> {
  let index = edgeIndexes.get(projection);
  if (!index) {
    index = new Map();
    for (const edge of projection.edges) {
      const list = index.get(edge.fromQueryId);
      if (list) list.push(edge); else index.set(edge.fromQueryId, [edge]);
    }
    edgeIndexes.set(projection, index);
  }
  return index;
}

const nodeSets = new WeakMap<GraphProjection, Map<string, readonly string[]>>();
function nodes(projection: GraphProjection): Map<string, readonly string[]> {
  let map = nodeSets.get(projection);
  if (!map) {
    map = new Map(projection.queries.map(node => [node.id, node.upstream]));
    nodeSets.set(projection, map);
  }
  return map;
}

/** Ordered, deduplicated direct dependencies of a declared query (Rust `GraphNode.upstream`). */
export function upstreamOf(projection: GraphProjection, queryId: string): readonly string[] {
  const upstream = nodes(projection).get(queryId);
  if (!upstream) throw new GraphEvidenceError(`Graph evidence has no node for query “${queryId}”.`);
  return upstream;
}

/** Edges of one declared query in document (step, then reference) order. */
export function stepEdges(projection: GraphProjection, queryId: string): readonly GraphEdge[] {
  if (!nodes(projection).has(queryId)) throw new GraphEvidenceError(`Graph evidence has no node for query “${queryId}”.`);
  return edgeIndex(projection).get(queryId) ?? [];
}

/** Schema basis for `root` exactly as Rust computed it — ok or an explicit refusal. */
export function basisFor(projection: GraphProjection, root: string): GraphBasisResult {
  const basis = projection.basis[root];
  if (!basis) throw new GraphEvidenceError(`Graph evidence has no schema basis for “${root}”; request it via basisRoots.`);
  return basis;
}

/** Ordered, deduplicated dependency ids of one query, optionally ignoring query-backed Mapping edges. */
export function directUpstreamIds(projection: GraphProjection, queryId: string, includeQueryMaps = false): string[] {
  const ids = new Set<string>();
  for (const edge of stepEdges(projection, queryId)) {
    if (includeQueryMaps || edge.kind !== "queryMap") ids.add(edge.toId);
  }
  return [...ids];
}

/**
 * Iterative preorder walk over Rust edges (never steps). Same visiting order as the retired
 * authoring walk. `declared` is false for xref / missing / unknown ids; they are yielded, not
 * resolved — callers choose the policy.
 */
export function* walkUpstreamFromProjection(
  projection: GraphProjection, roots: readonly string[], opts: { includeQueryMaps?: boolean; excluded?: readonly string[] } = {},
): Generator<{ id: string; declared: boolean }> {
  const includeQueryMaps = opts.includeQueryMaps ?? true;
  const seen = new Set(opts.excluded ?? []);
  const declaredIds = nodes(projection);
  const index = edgeIndex(projection);
  const stack = [...roots].reverse();
  while (stack.length) {
    const id = stack.pop()!;
    if (seen.has(id)) continue;
    seen.add(id);
    const declared = !id.startsWith("xref:") && declaredIds.has(id);
    yield { id, declared };
    if (!declared) continue;
    const deps = (index.get(id) ?? []).filter(edge => includeQueryMaps || edge.kind !== "queryMap");
    for (let i = deps.length - 1; i >= 0; i--) stack.push(deps[i]!.toId);
  }
}
