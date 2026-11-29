/** Graph dependency helpers shared by Query Editing (ADR-0036). */
import { targetKey, type KeyMapDef, type QueryDef, type TransformationStep } from "../models/pipeline";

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
