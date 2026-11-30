/** Read-only Rust Graph Authority port. No local graph traversal fallback. */
import type { Workspace } from "../models/pipeline";

export type GraphProjection = {
  queries: Array<{ id: string; upstream: string[] }>;
  unresolved: string[];
  reverseClosures: Record<string, string[]>;
};

export interface GraphAuthorityHost {
  invoke<T>(command: string, args?: object): Promise<T>;
}

/** Single Host call per workspace revision, not one request per query. */
export async function projectGraph(
  host: GraphAuthorityHost, workspace: Workspace, reverseRoots: string[] = [], includeQueryMaps = true,
): Promise<GraphProjection> {
  return host.invoke<GraphProjection>("graph_project", { workspace, includeQueryMaps, reverseRoots });
}
