/** Read-only Rust Graph Authority port. No local graph traversal fallback. */
import type { Workspace } from "../models/pipeline";

export type GraphProjection = {
  queries: Array<{ id: string; upstream: string[] }>;
  unresolved: string[];
  reverseClosures: Record<string, string[]>;
  upstreamClosures: Record<string, string[]>;
};

export interface GraphAuthorityHost {
  invoke<T>(command: string, args?: object): Promise<T>;
}

/** Single Host call per workspace revision, not one request per query. */
export async function projectGraph(
  host: GraphAuthorityHost, workspace: Workspace, reverseRoots: string[] = [], includeQueryMaps = true,
  upstreamRoots: string[] = [],
): Promise<GraphProjection> {
  return host.invoke<GraphProjection>("graph_project", { workspace, includeQueryMaps, reverseRoots, upstreamRoots });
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
