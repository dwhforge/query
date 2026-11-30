/**
 * Read-only Rust Graph Authority port (ADR-0056). No local graph traversal fallback.
 * `GraphProjection` is the generated Rust type — no handwritten copy.
 */
import type { GraphProjection } from "@dwhforge/contracts";
import type { Workspace } from "../models/pipeline";
import type { HostClient } from "../ports/hostClient";

export type { GraphProjection, GraphNode, GraphEdge, GraphEdgeKind, GraphBasisResult, GraphProjectArgs } from "@dwhforge/contracts";

/** Single Host call per workspace revision, not one request per query. */
export async function projectGraph(
  host: HostClient, workspace: Workspace, reverseRoots: string[] = [], includeQueryMaps = true,
  upstreamRoots: string[] = [], basisRoots: string[] = [],
): Promise<GraphProjection> {
  return host.invoke("graph_project", { workspace, includeQueryMaps, reverseRoots, upstreamRoots, basisRoots });
}

/** No client-side graph walk: return only Rust's snapshot-bound evidence. */
export function upstreamClosure(projection: GraphProjection, root: string): readonly string[] {
  const closure = projection.upstreamClosures[root];
  if (!closure) throw new Error(`Graph Authority has no upstream evidence for ${root}`);
  return closure;
}

export function reverseClosure(projection: GraphProjection, root: string): readonly string[] {
  const closure = projection.reverseClosures[root];
  if (!closure) throw new Error(`Graph Authority has no reverse evidence for ${root}`);
  return closure;
}
