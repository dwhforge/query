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
export function stepUpstreamQueryIds(step: TransformationStep, keyMaps?: ReadonlyMap<string, KeyMapDef>): string[] {
  switch (step.type) {
    case "FromQuery": return [targetKey(step.payload.query_id)];
    case "Join": return [targetKey(step.payload.right_query_id)];
    case "Append": return step.payload.other_query_ids.map(targetKey);
    case "SqlModel":
    case "CustomSql": return extractQueryPlaceholders(step.payload.raw_sql);
    case "ApplyKeyMap": {
      const map = keyMaps?.get(targetKey(step.payload.map_id));
      return map?.storage?.kind === "query" ? [map.storage.query_id.trim()] : [];
    }
    default: return [];
  }
}

function mapIndex(maps?: KeyMapDef[] | null): Map<string, KeyMapDef> {
  return new Map((maps ?? []).map(map => [map.id, map]));
}

export function directUpstreamQueryIds(query: QueryDef, keyMaps?: KeyMapDef[] | null): string[] {
  const maps = mapIndex(keyMaps);
  return [...new Set(query.steps.flatMap(step => stepUpstreamQueryIds(step, maps)).filter(Boolean))];
}

/** Iterative authoring walk. Missing/external IDs are yielded, not silently resolved.
 * Callers choose their policy (preview skips, schema evidence refuses).
 */
export function* walkUpstreamQueries(
  workspace: Workspace, roots: readonly string[], includeQueryMaps = true,
  excluded: readonly string[] = [],
): Generator<{ id: string; query: QueryDef | undefined }> {
  const byId = new Map(workspace.queries.map(q => [q.id, q]));
  const maps = includeQueryMaps ? mapIndex(workspace.key_maps) : undefined;
  const seen = new Set(excluded);
  const stack = [...roots].reverse();
  while (stack.length) {
    const id = stack.pop()!;
    if (seen.has(id)) continue;
    seen.add(id);
    const query = id.startsWith("xref:") ? undefined : byId.get(id);
    yield { id, query };
    if (query) {
      const deps = query.steps.flatMap(step => stepUpstreamQueryIds(step, maps));
      for (let i = deps.length - 1; i >= 0; i--) stack.push(deps[i]!);
    }
  }
}

/** Reverse closure for a single protected input: visit every consumer at most once. */
export function downstreamQueryIds(workspace: Workspace, root: string): Set<string> {
  const maps = mapIndex(workspace.key_maps);
  const consumers = new Map<string, string[]>();
  for (const q of workspace.queries) {
    for (const dep of new Set(q.steps.flatMap(step => stepUpstreamQueryIds(step, maps)).filter(Boolean))) {
      const ids = consumers.get(dep) ?? [];
      ids.push(q.id);
      consumers.set(dep, ids);
    }
  }
  const seen = new Set([root]);
  const stack = [root];
  while (stack.length) {
    for (const id of consumers.get(stack.pop()!) ?? []) {
      if (!seen.has(id)) { seen.add(id); stack.push(id); }
    }
  }
  return seen;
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
  if (!workspace.queries.some(q => q.id === rootQueryId)) {
    return { ok: false, error: `Query “${rootQueryId}” is missing.` };
  }
  const keyMaps = mapIndex(workspace.key_maps);
  const defs: Record<string, string> = Object.create(null);
  const maps: Record<string, string> = Object.create(null);
  const seenMaps = new Set<string>();
  for (const { id, query: q } of walkUpstreamQueries(workspace, [rootQueryId])) {
    if (id.startsWith("xref:")) return { ok: false, error: `External upstream “${id}” is outside the supported create graph.` };
    if (!q) return { ok: false, error: `Upstream query “${id}” is missing — cannot confirm schema basis.` };
    defs[id] = JSON.stringify(q.steps);
    for (const s of q.steps) {
      if (s.type !== "ApplyKeyMap") continue;
      const mid = targetKey(s.payload.map_id);
      if (!mid || seenMaps.has(mid)) continue;
      const km = keyMaps.get(mid);
      if (!km) {
        return {
          ok: false,
          error: `Applied Mapping “${mid}” is missing — cannot confirm basis.`,
        };
      }
      seenMaps.add(mid);
      maps[mid] = keyMapDefinitionFingerprint(km);
    }
  }
  return { ok: true, defs, maps };
}
