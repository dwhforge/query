/** Graph dependency helpers shared by Query Editing (ADR-0036). */
import { targetKey, type KeyMapDef, type QueryDef } from "../models/pipeline";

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

export function directUpstreamQueryIds(
  query: QueryDef,
  keyMaps?: KeyMapDef[] | null,
): string[] {
  const out: string[] = [];
  for (const s of query.steps) {
    if (s.type === "FromQuery") {
      out.push(targetKey(s.payload.query_id));
    } else if (s.type === "Join") {
      out.push(targetKey(s.payload.right_query_id));
    } else if (s.type === "Append") {
      for (const t of s.payload.other_query_ids) out.push(targetKey(t));
    } else if (s.type === "SqlModel" || s.type === "CustomSql") {
      out.push(...extractQueryPlaceholders(s.payload.raw_sql));
    } else if (s.type === "ApplyKeyMap" && keyMaps?.length) {
      const mid = targetKey(s.payload.map_id);
      const km = keyMaps.find((m) => m.id === mid);
      if (km?.storage?.kind === "query") {
        const qid = km.storage.query_id.trim();
        if (qid) out.push(qid);
      }
    }
  }
  return [...new Set(out.filter(Boolean))];
}
