/**
 * Preview IPC hygiene ([ADR-0033](../../docs/adr/0033-mapping-data-plane.md),
 * [ADR-0041](../../docs/adr/0041-heavy-preview-sample.md)):
 * - Strip unused seed KeyMap rows on transport (lab has 95k — not every CSV click).
 * - Heavy = large needed seed map only (no lab query-id allowlist).
 * - Auto-preview always samples; full is on demand.
 */
import type { GraphProjection } from "@dwhforge/contracts";
import { assertGraphEvidence, GraphEvidenceError, isGraphEvidenceFor } from "../queries/graphEvidence";
import type { Workspace } from "../models/pipeline";

/** Structural preview sample LIMIT — matches host / compiler default. */
export const PREVIEW_SAMPLE_LIMIT = 50;

/**
 * Maps Applied anywhere in the focus closure — Rust-owned membership (`upstreamKeyMaps`,
 * ADR-0056). Query-backed maps pull their `storage.query_id` (and that query's maps); SQL
 * `{{query:id}}` uses the shared placeholder grammar. Seed rows are stripped only for maps
 * outside this set. Requires evidence for `workspace` covering `upstreamRoots: [focusId]`;
 * absent/stale evidence throws instead of guessing which rows to omit.
 */
export function keyMapIdsNeededForFocus(
  workspace: Workspace,
  focusId: string | null | undefined,
  graph: GraphProjection | null | undefined,
): Set<string> {
  if (!focusId) return new Set();
  assertGraphEvidence(graph, workspace);
  const ids = graph!.upstreamKeyMaps[focusId];
  if (!ids) throw new GraphEvidenceError(`Graph evidence has no upstream Mapping evidence for focus “${focusId}”.`);
  return new Set(ids);
}

/** Evidence is consulted only when some Mapping carries rows (otherwise nothing to trim). */
export function previewTransportNeedsEvidence(workspace: Workspace): boolean {
  return (workspace.key_maps ?? []).some(m => m.entries.length > 0);
}

export const HEAVY_ENTRY_FLOOR = 5_000;

/**
 * Rust evidence for both IPC trimming and the heavy-preview decision. Evidence is only
 * consulted (and therefore required) when some Mapping actually carries rows.
 */
export function preparePreviewTransport(workspace: Workspace, graph: GraphProjection | null | undefined): {
  workspace: Workspace; heavy: boolean;
} {
  const maps = workspace.key_maps ?? [];
  if (maps.every(m => m.entries.length === 0)) return { workspace, heavy: false };
  const needed = keyMapIdsNeededForFocus(workspace, workspace.focus_query_id, graph);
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

export function workspaceForPreviewTransport(workspace: Workspace, graph: GraphProjection | null | undefined): Workspace {
  return preparePreviewTransport(workspace, graph).workspace;
}

export function isHeavyPreviewFocus(
  workspace: Workspace, focusId: string | null | undefined, graph: GraphProjection | null | undefined,
): boolean {
  const maps = workspace.key_maps ?? [];
  if (!focusId || !maps.some(m => m.entries.length >= HEAVY_ENTRY_FLOOR)) return false;
  // Render-safe: evidence may lag a focus switch (upstreamRoots not yet unioned).
  // Never throw from a boolean hint — uncovered focus is simply not heavy yet.
  if (!graph || !isGraphEvidenceFor(graph, workspace)) return false;
  const ids = graph.upstreamKeyMaps[focusId];
  if (!ids) return false;
  const needed = new Set(ids);
  return maps.some(m => needed.has(m.id) && m.entries.length >= HEAVY_ENTRY_FLOOR);
}

export type HeavyPreviewMode = "sample" | "full";

/** Dev/test helper — count entries that would be sent. */
export function previewTransportEntryCount(workspace: Workspace, graph: GraphProjection | null | undefined): number {
  const slim = workspaceForPreviewTransport(workspace, graph);
  return (slim.key_maps ?? []).reduce((n, m) => n + m.entries.length, 0);
}
