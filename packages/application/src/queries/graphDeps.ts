/** Graph dependency helpers shared by Query Editing (ADR-0036). */
import { targetKey, type KeyMapDef, type QueryDef, type TransformationStep, type Workspace } from "../models/pipeline";

import { keyMapDefinitionFingerprint } from "../mappings/keyMap";

export function extractQueryPlaceholders(rawSql: string): string[] {
  const out: string[] = [];
  let rest = rawSql;
  const open = "{{query:";
  while (true) {
    const start = rest.indexOf(open);
    if (start < 0) break;
    rest = rest.slice(start + open.length);
    const end = rest.indexOf("}}");
    if (end < 0) break;
    const id = rest.slice(0, end).trim();
    if (id) out.push(id);
    rest = rest.slice(end + 2);
  }
  return out;
}

/** Authoring references, in step order. Applied query-backed maps are optional. */
export function stepUpstreamQueryIds(step: TransformationStep, keyMaps?: KeyMapDef[] | null): string[] {
  switch (step.type) {
    case "FromQuery": return [targetKey(step.payload.query_id)];
    case "Join": return [targetKey(step.payload.right_query_id)];
    case "Append": return step.payload.other_query_ids.map(targetKey);
    case "SqlModel":
    case "CustomSql": return extractQueryPlaceholders(step.payload.raw_sql);
    case "ApplyKeyMap": {
      const map = keyMaps?.find(m => m.id === targetKey(step.payload.map_id));
      return map?.storage?.kind === "query" ? [map.storage.query_id.trim()] : [];
    }
    default: return [];
  }
}

export function directUpstreamQueryIds(query: QueryDef, keyMaps?: KeyMapDef[] | null): string[] {
  return [...new Set(query.steps.flatMap(step => stepUpstreamQueryIds(step, keyMaps)).filter(Boolean))];
}

/**
 * Fingerprints for `rootQueryId` and its transitive known upstreams,
 * plus definitions of KeyMaps Applied along that walk (ADR-0038).
 * Missing upstream ids → refuse (conservative outside supported graph).
 */
export function basisQueryFingerprints(
  workspace: Workspace,
  rootQueryId: string,
):
  | { ok: true; defs: Record<string, string>; maps: Record<string, string> }
  | { ok: false; error: string } {
  const byId = new Map(workspace.queries.map((q) => [q.id, q]));
  if (!byId.has(rootQueryId)) {
    return { ok: false, error: `Query “${rootQueryId}” is missing.` };
  }
  const keyMaps = workspace.key_maps ?? [];
  const defs: Record<string, string> = {};
  const maps: Record<string, string> = {};
  const stack = [rootQueryId];
  const seen = new Set<string>();
  const seenMaps = new Set<string>();
  while (stack.length) {
    const id = stack.pop()!;
    if (seen.has(id)) continue;
    seen.add(id);
    const q = byId.get(id);
    if (!q) {
      return {
        ok: false,
        error: `Upstream query “${id}” is missing — cannot confirm schema basis.`,
      };
    }
    if (String(id).startsWith("xref:")) {
      return {
        ok: false,
        error: `External upstream “${id}” is outside the supported create graph.`,
      };
    }
    defs[id] = JSON.stringify(q.steps);
    for (const s of q.steps) {
      if (s.type !== "ApplyKeyMap") continue;
      const mid = targetKey(s.payload.map_id);
      if (!mid || seenMaps.has(mid)) continue;
      const km = keyMaps.find((m) => m.id === mid);
      if (!km) {
        return {
          ok: false,
          error: `Applied Mapping “${mid}” is missing — cannot confirm basis.`,
        };
      }
      seenMaps.add(mid);
      maps[mid] = keyMapDefinitionFingerprint(km);
    }
    for (const up of directUpstreamQueryIds(q, keyMaps)) {
      stack.push(up);
    }
  }
  return { ok: true, defs, maps };
}
