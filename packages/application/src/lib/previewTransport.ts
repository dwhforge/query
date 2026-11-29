/**
 * Preview IPC hygiene ([ADR-0033](../../docs/adr/0033-mapping-data-plane.md),
 * [ADR-0041](../../docs/adr/0041-heavy-preview-sample.md)):
 * - Strip unused seed KeyMap rows on transport (lab has 95k — not every CSV click).
 * - Heavy = large needed seed map only (no lab query-id allowlist).
 * - Auto-preview always samples; full is on demand.
 */
import { walkUpstreamQueries } from "../queries/graphDeps";
import type {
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
  for (const { query } of walkUpstreamQueries(workspace, [focusId])) {
    for (const step of query?.steps ?? []) {
      if (step.type === "ApplyKeyMap") {
        const id = targetKey(step.payload.map_id);
        if (id) needed.add(id);
      }
    }
  }
  return needed;
}

export const HEAVY_ENTRY_FLOOR = 5_000;

/** One graph walk for both IPC trimming and the heavy-preview decision. */
export function preparePreviewTransport(workspace: Workspace): {
  workspace: Workspace; heavy: boolean;
} {
  const maps = workspace.key_maps ?? [];
  if (maps.every(m => m.entries.length === 0)) return { workspace, heavy: false };
  const needed = keyMapIdsNeededForFocus(workspace, workspace.focus_query_id);
  let heavy = false;
  const nextMaps = maps.map(m => {
    if (needed.has(m.id)) {
      heavy ||= m.entries.length >= HEAVY_ENTRY_FLOOR;
      return m;
    }
    return m.entries.length === 0 ? m : { ...m, entries: [] };
  });
  return { workspace: nextMaps.every((m, i) => m === maps[i]) ? workspace : { ...workspace, key_maps: nextMaps }, heavy };
}

export function workspaceForPreviewTransport(workspace: Workspace): Workspace {
  return preparePreviewTransport(workspace).workspace;
}

export function isHeavyPreviewFocus(workspace: Workspace, focusId: string | null | undefined): boolean {
  const maps = workspace.key_maps ?? [];
  if (!focusId || !maps.some(m => m.entries.length >= HEAVY_ENTRY_FLOOR)) return false;
  const needed = keyMapIdsNeededForFocus(workspace, focusId);
  return maps.some(m => needed.has(m.id) && m.entries.length >= HEAVY_ENTRY_FLOOR);
}

export type HeavyPreviewMode = "sample" | "full";

/** Dev/test helper — count entries that would be sent. */
export function previewTransportEntryCount(workspace: Workspace): number {
  const slim = workspaceForPreviewTransport(workspace);
  return (slim.key_maps ?? []).reduce((n, m) => n + m.entries.length, 0);
}
