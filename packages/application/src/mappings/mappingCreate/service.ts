/**
 * Query-based KeyMap creation — presentation helpers only (ADR-0034 / ADR-0056).
 *
 * Planning, validation, schema evidence, live-schema gate and commit are Rust
 * (`mapping_create_plan`, via `createMappingService(host).create`). What remains is UI selection
 * and drift-trigger glue; every export is tagged for the exception register
 * (docs/technical/zero-manual-domain-mapping-exceptions.md).
 */
import type { QueryDef, Workspace } from "../../models/pipeline";
import type { QueryFieldsPatch, SchemaEvidence } from "./types";
import { fingerprintSteps } from "./types";

/** presentation: local workspace queries only (no xref:…) for the wizard pickers. */
export function listLocalQueries(workspace: Workspace): QueryDef[] {
  return workspace.queries.filter((q) => !String(q.id).startsWith("xref:"));
}

/** presentation: picker filter; Rust re-validates locality at plan time. */
export function isLocalQueryId(id: string): boolean {
  return Boolean(id.trim()) && !id.startsWith("xref:");
}

function uniqueOrdered(cols: string[]): string[] {
  const out: string[] = [];
  const seen = new Set<string>();
  for (const c of cols) {
    const t = c.trim();
    if (!t) continue;
    const k = t.toLowerCase();
    if (seen.has(k)) continue;
    seen.add(k);
    out.push(t);
  }
  return out;
}

/** draft: keep wizard restores only for queries still in the source/target pair. */
export function restoresForPair(
  restores: Record<string, string[] | undefined>,
  sourceQueryId: string,
  targetQueryId: string,
): Record<string, string[]> {
  const keep = new Set([sourceQueryId, targetQueryId].filter(Boolean));
  const out: Record<string, string[]> = {};
  for (const [id, cols] of Object.entries(restores)) {
    if (!keep.has(id) || !cols?.length) continue;
    out[id] = [...cols];
  }
  return out;
}

/** presentation: observed output ∪ planned restores — column-picker helper only. */
export function selectableOutputColumns(
  evidence: SchemaEvidence,
  restoreColumns: string[] | undefined,
): string[] {
  return uniqueOrdered([...evidence.outputColumns, ...(restoreColumns ?? [])]);
}

/** presentation: planned output after a Rust-returned Fields patch for this query (if any). */
export function plannedOutputColumns(
  evidence: SchemaEvidence,
  patches: QueryFieldsPatch[],
): string[] {
  const patch = patches.find((p) => p.queryId === evidence.queryId);
  return patch ? [...patch.after] : [...evidence.outputColumns];
}

/** presentation: columns excluded by the last Fields but present upstream (restore picker). */
export function excludedByLastFields(
  query: QueryDef,
  upstreamColumns: string[],
): string[] {
  const last = query.steps[query.steps.length - 1];
  if (!last || last.type !== "SelectColumns") return [];
  const have = new Set(last.payload.columns.map((c) => c.trim().toLowerCase()));
  return upstreamColumns
    .map((c) => c.trim())
    .filter((c) => c && !have.has(c.toLowerCase()));
}

/**
 * presentation: wizard workspace-drift trigger (dismiss stale review). Not an authority — the
 * binding staleness gate is Rust `expectedQueryDefs` at commit.
 */
export function workspaceQueryDefsFingerprint(workspace: Workspace): string {
  return JSON.stringify(
    [...workspace.queries]
      .map((q) => [q.id, fingerprintSteps(q.steps)] as const)
      .sort((a, b) => a[0].localeCompare(b[0])),
  );
}
