/**
 * Preview IPC hygiene ([ADR-0033](../../docs/adr/0033-mapping-data-plane.md),
 * [ADR-0041](../../docs/adr/0041-heavy-preview-sample.md)):
 * - Strip unused seed KeyMap rows on transport (lab has 95k — not every CSV click).
 * - Heavy = large needed seed map only (no lab query-id allowlist).
 * - Auto-preview always samples; full is on demand.
 */
import { directUpstreamQueryIds } from "../queries/graphDeps";
import type {
  KeyMapDef,
  QueryDef,
  Workspace,
} from "../models/pipeline";
import { targetKey } from "../models/pipeline";

/** Structural preview sample LIMIT — matches host / compiler default. */
export const PREVIEW_SAMPLE_LIMIT = 50;

/**
 * Maps Applied anywhere in the focus closure.
 * Query-backed maps pull their `storage.query_id` (and that query's maps).
 * SQL `{{query:id}}` uses the same placeholder grammar as the rest of the app
 * (hyphens allowed). Seed rows are stripped only for maps outside this set.
 */
export function keyMapIdsNeededForFocus(
  workspace: Workspace,
  focusId: string | null | undefined,
): Set<string> {
  const needed = new Set<string>();
  if (!focusId) return needed;
  const byId = new Map(workspace.queries.map((q) => [q.id, q]));
  const maps = workspace.key_maps ?? [];
  const visiting = new Set<string>();

  const walk = (id: string) => {
    if (visiting.has(id) || id.startsWith("xref:")) return;
    const q = byId.get(id);
    if (!q) return;
    visiting.add(id);
    for (const step of q.steps) {
      if (step.type !== "ApplyKeyMap") continue;
      const mid = targetKey(step.payload.map_id);
      if (mid) needed.add(mid);
    }
    for (const dep of directUpstreamQueryIds(q, maps)) {
      walk(dep);
    }
  };

  walk(focusId);
  return needed;
}

function stripUnusedMapEntries(
  maps: KeyMapDef[],
  needed: Set<string>,
): KeyMapDef[] {
  return maps.map((m) => {
    if (needed.has(m.id) || m.entries.length === 0) return m;
    // Keep metadata; preview of LoadCsv / unrelated queries must not ship rows.
    return { ...m, entries: [] };
  });
}

/**
 * Clone workspace for host preview/describe: drop seed rows not required by focus.
 * ApplyKeyMap that needs a map still receives full entries for that map id.
 */
export function workspaceForPreviewTransport(workspace: Workspace): Workspace {
  const maps = workspace.key_maps ?? [];
  if (maps.every((m) => m.entries.length === 0)) return workspace;
  const needed = keyMapIdsNeededForFocus(workspace, workspace.focus_query_id);
  const nextMaps = stripUnusedMapEntries(maps, needed);
  if (nextMaps.every((m, i) => m === maps[i])) return workspace;
  return { ...workspace, key_maps: nextMaps };
}

export const HEAVY_ENTRY_FLOOR = 5_000;

/** True when this focus pulls a large seed map (≥ {@link HEAVY_ENTRY_FLOOR} entries). */
export function isHeavyPreviewFocus(
  workspace: Workspace,
  focusId: string | null | undefined,
): boolean {
  if (!focusId) return false;
  const needed = keyMapIdsNeededForFocus(workspace, focusId);
  if (needed.size === 0) return false;
  const maps = workspace.key_maps ?? [];
  for (const id of needed) {
    const m = maps.find((x) => x.id === id);
    if (m && m.entries.length >= HEAVY_ENTRY_FLOOR) return true;
  }
  return false;
}

export type HeavyPreviewMode = "sample" | "full";

/** Dev/test helper — count entries that would be sent. */
export function previewTransportEntryCount(workspace: Workspace): number {
  const slim = workspaceForPreviewTransport(workspace);
  return (slim.key_maps ?? []).reduce((n, m) => n + m.entries.length, 0);
}

/** @internal walk helper for tests */
export function queryDependsOnMap(
  queries: QueryDef[],
  focusId: string,
  mapId: string,
): boolean {
  return keyMapIdsNeededForFocus(
    { queries, focus_query_id: focusId, key_maps: [] },
    focusId,
  ).has(mapId);
}
