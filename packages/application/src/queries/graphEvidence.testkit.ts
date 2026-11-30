/**
 * TEST-ONLY stand-in for Host `graph_project` (ADR-0056).
 *
 * Unit tests cannot call Rust, so this produces Rust-SHAPED evidence for tiny fixture
 * workspaces so consumer behaviour (they read evidence, never steps) can be exercised.
 * It is NOT a fallback: never import it from production code or `index.ts`. The real
 * semantics (edge kinds, basis refusal, key-map fingerprints) are specified and tested in
 * Rust `dwh-pipeline/src/graph_authoring.rs`. Schema basis is deliberately not simulated here.
 */
import type { GraphEdge, GraphProjection } from "@dwhforge/contracts";
import { targetKey, type KeyMapDef, type TransformationStep, type Workspace } from "../models/pipeline";
import { bindGraphEvidence, type GraphEvidenceRequest } from "./graphEvidence";

function placeholders(sql: string): string[] {
  return [...sql.matchAll(/\{\{query:([^}]*)\}\}/g)].map(m => m[1]!.trim()).filter(Boolean);
}

function stepEdges(step: TransformationStep, maps: Map<string, KeyMapDef>): Array<[GraphEdge["kind"], string]> {
  switch (step.type) {
    case "FromQuery": return [["fromQuery", targetKey(step.payload.query_id)]];
    case "Join": return [["join", targetKey(step.payload.right_query_id)]];
    case "Append": return step.payload.other_query_ids.map(t => ["append", targetKey(t)] as [GraphEdge["kind"], string]);
    case "SqlModel": case "CustomSql": return placeholders(step.payload.raw_sql).map(id => ["sqlPlaceholder", id] as [GraphEdge["kind"], string]);
    case "ApplyKeyMap": {
      const map = maps.get(targetKey(step.payload.map_id));
      return map?.storage?.kind === "query" && map.storage.query_id.trim() ? [["queryMap", map.storage.query_id.trim()]] : [];
    }
    default: return [];
  }
}

export function evidenceFor(workspace: Workspace, req: GraphEvidenceRequest = {}): GraphProjection {
  const maps = new Map((workspace.key_maps ?? []).map(m => [m.id, m]));
  const byId = new Map(workspace.queries.map(q => [q.id, q]));
  const edges: GraphEdge[] = [];
  for (const q of workspace.queries) {
    q.steps.forEach((step, stepIndex) => {
      for (const [kind, toId] of stepEdges(step, maps)) edges.push({ fromQueryId: q.id, toId, stepIndex, kind });
    });
  }
  const out = (id: string) => edges.filter(e => e.fromQueryId === id).map(e => e.toId);
  const closure = (root: string) => {
    const seen = new Set<string>(); const stack = [root];
    while (stack.length) { const id = stack.pop()!; if (seen.has(id)) continue; seen.add(id); stack.push(...out(id)); }
    return seen;
  };
  const upstreamKeyMaps: GraphProjection["upstreamKeyMaps"] = {};
  for (const root of req.upstreamRoots ?? []) {
    upstreamKeyMaps[root] = [...new Set([...closure(root)].flatMap(id => (byId.get(id)?.steps ?? [])
      .flatMap(s => s.type === "ApplyKeyMap" ? [targetKey(s.payload.map_id)] : [])))].sort();
  }
  return bindGraphEvidence({
    queries: workspace.queries.map(q => ({ id: q.id, upstream: [...new Set(out(q.id).filter(Boolean))] })),
    unresolved: [], reverseClosures: {}, upstreamClosures: {}, edges, upstreamKeyMaps, basis: {},
  }, workspace);
}
