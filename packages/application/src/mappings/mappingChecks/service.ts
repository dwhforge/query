/**
 * Mapping-check application helpers (ADR-0027 / ADR-0032 / ADR-0056).
 *
 * Domain authority (revisions, comparability, attribution, check creation, CheckRun building,
 * allow decisions, Confirm gates) lives in Rust — `mapping_check_gate` via `createMappingService`.
 * What remains here is presentation, draft inference and orchestration glue; every export carries
 * a register tag (docs/technical/zero-manual-domain-mapping-exceptions.md).
 */
import {
  cohortInspectionQuery,
  cohortPredicateForTarget,
  cohortPredicateFromAttrCells,
  cohortPredicateFromCells,
  deltaLabel,
  ensureLabCheck,
  normalizeAttrsProjection,
  type FrozenRemapPreview,
  type MappingCheck,
} from "../mappingCheck";
import { type JoinMapBinding, type RecordedCheckRun } from "@dwhforge/contracts";
import {
  QUALITY_SAMPLE_COLUMN,
  type QualityCell,
} from "../mappingQuality";
import type { KeyMapDef, Project, QueryDef } from "../../models/pipeline";
import { targetKey } from "../../models/pipeline";
import { fromColumnsEff } from "../keyMap";
import type { MappingCheckProjection } from "../../models/mappingCheck";

/** presentation: active-check choice for the overview tab (no domain rule). */
export function resolveActiveMappingCheck(
  checks: MappingCheck[] | undefined,
): MappingCheck | null {
  const list = checks ?? [];
  // Prefer the latest user check so Create/Change after a Help lab still lands
  // on the project KeyMap overview (ADR-0035). Lab only when it is the sole check.
  const user = [...list]
    .reverse()
    .find((c) => c.id !== "check_lab_quality");
  if (user) return user;
  return list.find((c) => c.id === "check_lab_quality") ?? null;
}

export type { NewCheckInput, NewCheckResult } from "@dwhforge/contracts";

/** draft: UI inference of suggested attrs from a Join (not a durable rule; Rust validates on create). */
export type InferredCheckAttrs = {
  leftAttrs: string[];
  rightAttrs: string[];
  sampleColumns: string[];
  /** low when we could only suggest ON×ON or missing name-like right. */
  confidence: "high" | "low";
  reason: string;
  /** True when both axes fell back to Join ON keys (tautology risk). */
  onOnFallback: boolean;
};

const NAME_LIKE =
  /(^|_)(name|label|title|company|product|desc|description)(_|$)|name$|label$|title$/i;
const BARE_KEY = /^(id|key|code|sku|uuid|pk|nr|no)$/i;

function foldCol(s: string): string {
  return s.trim().toLowerCase();
}

function pickNameLike(
  columns: string[],
  avoid: Set<string>,
): string | undefined {
  const scored = columns
    .filter((c) => c.trim() && !avoid.has(foldCol(c)))
    .map((c) => {
      const f = foldCol(c);
      let score = 0;
      if (NAME_LIKE.test(f)) score += 3;
      if (BARE_KEY.test(f)) score -= 2;
      return { c, score };
    })
    .filter((x) => x.score > 0)
    .sort((a, b) => b.score - a.score || a.c.localeCompare(b.c));
  return scored[0]?.c;
}

function pickFirstNonOn(
  columns: string[],
  avoid: Set<string>,
): string | undefined {
  return columns.find((c) => c.trim() && !avoid.has(foldCol(c)) && !BARE_KEY.test(foldCol(c)))
    ?? columns.find((c) => c.trim() && !avoid.has(foldCol(c)));
}

/**
 * Suggest overview axes from Join + KeyMap + side schemas (ADR-0035).
 * Composite From/ON → full left tuple (date included). Never prefer bare ON×ON.
 */
export function inferCheckAttrsFromJoin(args: {
  map: KeyMapDef;
  leftOn: string[];
  rightOn: string[];
  leftColumns: string[];
  rightColumns: string[];
}): InferredCheckAttrs {
  const leftOnSet = new Set(args.leftOn.map(foldCol));
  const rightOnSet = new Set(args.rightOn.map(foldCol));
  const fromCols = fromColumnsEff(args.map);

  const resolveOnLeft = (cols: string[]): string[] =>
    cols
      .map((c) => {
        const hit = args.leftColumns.find((x) => foldCol(x) === foldCol(c));
        return hit ?? "";
      })
      .filter(Boolean);

  const composite =
    fromCols.length > 1 || args.leftOn.length > 1 || args.rightOn.length > 1;

  let leftAttrs: string[];
  if (composite) {
    const fromOnLeft = resolveOnLeft(fromCols.length > 1 ? fromCols : args.leftOn);
    leftAttrs =
      fromOnLeft.length > 0
        ? fromOnLeft
        : resolveOnLeft(args.leftOn).length
          ? resolveOnLeft(args.leftOn)
          : args.leftOn.filter(Boolean);
  } else {
    const suggested =
      pickNameLike(args.leftColumns, leftOnSet) ??
      pickFirstNonOn(args.leftColumns, leftOnSet);
    leftAttrs = suggested
      ? [suggested]
      : args.leftOn[0]
        ? [args.leftOn[0]]
        : args.leftColumns[0]
          ? [args.leftColumns[0]]
          : ["key"];
  }

  const rightSuggested =
    pickNameLike(args.rightColumns, rightOnSet) ??
    pickFirstNonOn(args.rightColumns, rightOnSet);
  let rightAttrs: string[];
  let onOnFallback = false;
  if (rightSuggested) {
    rightAttrs = [rightSuggested];
  } else if (args.rightOn[0] && foldCol(args.rightOn[0]) !== foldCol(leftAttrs[0] ?? "")) {
    rightAttrs = [args.rightOn[0]];
    onOnFallback = leftAttrs.every((c) => leftOnSet.has(foldCol(c)));
  } else if (args.rightColumns[0]) {
    rightAttrs = [args.rightColumns[0]];
  } else {
    rightAttrs = args.rightOn[0] ? [args.rightOn[0]] : ["id"];
    onOnFallback = true;
  }

  // Guard: if left is pure ON and right is pure ON → flag low confidence.
  if (
    leftAttrs.every((c) => leftOnSet.has(foldCol(c))) &&
    rightAttrs.every((c) => rightOnSet.has(foldCol(c)))
  ) {
    onOnFallback = true;
  }

  const sampleColumns = leftAttrs.slice();
  const confidence: "high" | "low" = onOnFallback ? "low" : "high";
  const reason = onOnFallback
    ? "Could not find a non-key label on the right — review before confirming (ON×ON is a tautology)."
    : composite
      ? `Row axis = Join/From tuple (${leftAttrs.join(" · ")}); columns = ${rightAttrs.join(" · ")}.`
      : `Suggested ${leftAttrs[0]} × ${rightAttrs[0]} from side schemas.`;

  return {
    leftAttrs,
    rightAttrs,
    sampleColumns,
    confidence,
    reason,
    onOnFallback,
  };
}

/** presentation: resolved Join coordinates for the overview/Inspect surface. */
export type AttrsJoinBinding = {
  host: QueryDef;
  joinStepIndex: number;
  leftOn: string[];
  rightOn: string[];
  rightQueryId: string;
};

/**
 * presentation: resolve Join binding for an attrs MappingCheck (ADR-0035 overview / Inspect).
 * `bindings` is the Host `joinBindings` index — the Join↔Mapping wiring is Rust-owned.
 */
export function resolveAttrsJoinBinding(
  queries: QueryDef[],
  bindings: readonly JoinMapBinding[],
  check: MappingCheck,
): AttrsJoinBinding | null {
  if (check.projection.kind !== "attrs") return null;
  const hostId = check.projection.host_query_id;
  const hosts = findJoinHostsForMap(queries, bindings, check.map_id).filter(
    (h) => h.host.id === hostId,
  );
  if (!hosts.length) return null;
  const hit = hosts.length === 1 ? hosts[0]! : hosts[hosts.length - 1]!;
  const step = hit.host.steps[hit.joinStepIndex];
  if (!step || step.type !== "Join") return null;
  return {
    host: hit.host,
    joinStepIndex: hit.joinStepIndex,
    leftOn: hit.leftOn,
    rightOn: hit.rightOn,
    rightQueryId: targetKey(step.payload.right_query_id),
  };
}

/**
 * VIOLATION (tracked): applies `normalizeAttrsProjection`, a TS copy of Rust `normalize_attrs`.
 * Slated to become a Host op once projection editing moves behind `mapping_check_gate`.
 */
export function updateMappingCheckProjection(
  checks: MappingCheck[],
  checkId: string,
  projection: MappingCheckProjection,
): { ok: true; mapping_checks: MappingCheck[]; note: string } | { ok: false; error: string } {
  const idx = checks.findIndex((c) => c.id === checkId);
  if (idx < 0) return { ok: false, error: `Check “${checkId}” not found.` };
  const normalized =
    projection.kind === "attrs" ? normalizeAttrsProjection(projection) : projection;
  const next = checks.map((c, i) =>
    i === idx
      ? {
          ...c,
          projection: normalized,
          group_attributes:
            normalized.kind === "attrs"
              ? [...normalized.left_attrs, ...normalized.right_attrs]
              : c.group_attributes,
        }
      : c,
  );
  const label =
    normalized.kind === "attrs"
      ? `${normalized.left_attrs.join(" · ")} × ${normalized.right_attrs.join(" · ")}`
      : "lab";
  return {
    ok: true,
    mapping_checks: next,
    note: `Updated check attributes · ${label}`,
  };
}

/**
 * presentation: Join hosts wired to `mapId`, from the Host `joinBindings` index (left probe).
 * The wiring decision itself is Rust (`find_apply_key_map_id_for_join`).
 */
export function findJoinHostsForMap(
  queries: QueryDef[],
  bindings: readonly JoinMapBinding[],
  mapId: string,
): Array<{
  host: QueryDef;
  joinStepIndex: number;
  leftOn: string[];
  rightOn: string[];
}> {
  const byId = new Map(queries.map((q) => [q.id, q] as const));
  return bindings.flatMap((b) => {
    const host = byId.get(b.hostQueryId);
    return b.mapId === mapId && host
      ? [{ host, joinStepIndex: b.joinStepIndex, leftOn: b.leftOn, rightOn: b.rightOn }]
      : [];
  });
}

/** orchestration: append a Host-created check to the project list. */
export function appendMappingCheck(project: Project, check: MappingCheck): Project {
  return {
    ...project,
    mapping_checks: [...(project.mapping_checks ?? []), check],
  };
}

/**
 * presentation: one-line status for a Host-recorded run. Attribution and comparability are
 * Rust-computed (`RecordedCheckRun`); only the wording/formatting is here.
 */
export function describeRecordedRun(recorded: RecordedCheckRun): string {
  const { run, previous: prev, attribution: attr } = recorded;
  const cellNote =
    prev &&
    !prev.cells_incomplete &&
    !run.cells_incomplete &&
    attr !== "definition_changed" &&
    attr !== "limited"
      ? summarizeCellDeltas(prev.cells, run.cells)
      : null;
  const truncNote =
    run.cells_incomplete && run.group_count != null
      ? ` · top ${run.cells.length}/${run.group_count} groups`
      : "";
  return prev && attr
    ? `${deltaLabel(attr)}${
        run.comparability.kind === "limited" ? ` (${run.comparability.reason})` : ""
      } · positions ${prev.total_positions} → ${run.total_positions}${
        cellNote ? ` · ${cellNote}` : ""
      }${truncNote}`
    : `CheckRun recorded · ${run.total_positions.toLocaleString()} positions${truncNote}`;
}

/** presentation: matrix cell shape handed to `recordRun` (CheckAggregateCell). */
export type OverviewCell = Pick<
  QualityCell,
  "sourceFamily" | "targetFamily" | "signal" | "positions" | "revenue" | "samples"
>;

/** presentation: maps overview cells to the Rust `CheckAggregateCell` wire shape. */
export function aggregateCellsFromOverview(cells: OverviewCell[]) {
  return cells.map((c) => ({
    row: c.sourceFamily,
    column: c.targetFamily,
    signal: c.signal,
    positions: c.positions,
    revenue: c.revenue,
    samples: c.samples,
  }));
}

export type InspectPayload =
  | {
      kind: "matrix";
      cohortCells: QualityCell[];
      samples: string[];
    }
  | { kind: "target"; targetKey: string; samples: string[] };

/** presentation: inspect cohort plan; the frozen remap is obtained from Host `freeze(checkWithPredicate)`. */
export type InspectPlan = {
  mapping_checks: MappingCheck[];
  checkWithPredicate: MappingCheck;
  sampleQuery: QueryDef;
  sampleColumn: string;
  orderedKeys: string[];
  progressPhase: string;
};

/** presentation: builds the cohort sample query + predicate (SQL text, no domain validity). */
export function planCheckInspect(args: {
  project: Project;
  check: MappingCheck;
  payload: InspectPayload;
}): InspectPlan {
  const { project, check, payload } = args;
  const attrsProj =
    check.projection.kind === "attrs"
      ? normalizeAttrsProjection(check.projection)
      : null;
  const sampleColumn =
    attrsProj && attrsProj.kind === "attrs"
      ? attrsProj.sample_columns[0] || attrsProj.sample_column
      : QUALITY_SAMPLE_COLUMN;
  const orderedKeys = [...new Set(payload.samples)]
    .sort((a, b) => a.localeCompare(b))
    .slice(0, 24);
  const predicate =
    payload.kind === "target"
      ? cohortPredicateForTarget(payload.targetKey)
      : attrsProj && attrsProj.kind === "attrs"
        ? cohortPredicateFromAttrCells(
            attrsProj.left_attrs,
            attrsProj.right_attrs,
            payload.cohortCells,
          )
        : cohortPredicateFromCells(payload.cohortCells);

  const baseChecks =
    check.id === "check_lab_quality"
      ? ensureLabCheck(project.mapping_checks ?? [])
      : (project.mapping_checks ?? []);
  const mapping_checks = baseChecks.map((c) =>
    c.id === check.id ? { ...c, cohort_predicate: predicate } : c,
  );
  const checkWithPred = { ...check, cohort_predicate: predicate };
  const sampleQuery = cohortInspectionQuery(project.workspace, checkWithPred);
  return {
    mapping_checks,
    checkWithPredicate: checkWithPred,
    sampleQuery,
    sampleColumn,
    orderedKeys,
    progressPhase: `Opening check cohort${
      orderedKeys.length ? ` (${orderedKeys.length} sample keys)` : ""
    }…`,
  };
}

/** orchestration: stable identity of a frozen remap preview (for post-await stale checks). */
export function frozenRemapFingerprint(frozen: FrozenRemapPreview): string {
  return JSON.stringify({
    check_id: frozen.check_id,
    map_id: frozen.map_id,
    expected_map_revision: frozen.expected_map_revision,
    expected_input_revisions: frozen.expected_input_revisions,
    changes: frozen.changes,
  });
}

/**
 * orchestration: after async warehouse reads, refuse Confirm if the live UI context moved.
 * Returns an error message, or null when still valid.
 */
export function confirmContextStillValid(args: {
  frozenAtStart: FrozenRemapPreview;
  liveFrozen: FrozenRemapPreview | null;
  projectIdAtStart: string;
  liveProjectId: string;
  bindingAtStart: string;
  liveMap: KeyMapDef | undefined;
  bindingOf: (map: KeyMapDef) => string;
  /** Host `mapRevision` of the live map (Rust-minted, compared only to the frozen Rust token). */
  liveMapRevision: string;
}): string | null {
  if (args.liveProjectId !== args.projectIdAtStart) {
    return "Project changed while reading baselines — Confirm cancelled.";
  }
  if (!args.liveFrozen) {
    return "Remap preview was cleared — Confirm cancelled.";
  }
  if (
    frozenRemapFingerprint(args.liveFrozen) !==
    frozenRemapFingerprint(args.frozenAtStart)
  ) {
    return "Remap preview changed while reading baselines — Confirm cancelled.";
  }
  if (!args.liveMap) {
    return "Mapping missing after baseline read — Confirm cancelled.";
  }
  if (args.bindingOf(args.liveMap) !== args.bindingAtStart) {
    return "Mapping binding changed while reading baselines — Confirm cancelled.";
  }
  if (args.liveMapRevision !== args.frozenAtStart.expected_map_revision) {
    return "Mapping changed while reading baselines — refresh the remap preview.";
  }
  return null;
}

/**
 * presentation: compare aggregate cells by stable group id (row\\0column\\0signal).
 * Call only for complete, definition-compatible runs — missing keys are real zeros.
 */
export function summarizeCellDeltas(
  prevCells: Array<{
    row: string;
    column: string;
    signal: string;
    positions: number;
  }>,
  nextCells: Array<{
    row: string;
    column: string;
    signal: string;
    positions: number;
  }>,
  focusGroupKey?: string,
): string | null {
  const keyOf = (c: {
    row: string;
    column: string;
    signal: string;
  }) => `${c.row}\0${c.column}\0${c.signal}`;
  const prev = new Map(prevCells.map((c) => [keyOf(c), c.positions]));
  const next = new Map(nextCells.map((c) => [keyOf(c), c.positions]));
  // Full matrices: absence ≡ 0 (appear / disappear are real Δ).
  const keys = new Set([...prev.keys(), ...next.keys()]);
  const changes: Array<{ key: string; from: number; to: number; d: number }> =
    [];
  for (const k of keys) {
    const a = prev.get(k) ?? 0;
    const b = next.get(k) ?? 0;
    if (a === b) continue;
    changes.push({ key: k, from: a, to: b, d: b - a });
  }
  if (!changes.length) return null;
  changes.sort((x, y) => Math.abs(y.d) - Math.abs(x.d));
  const label = (k: string) => {
    const [row, col, signal] = k.split("\0");
    return `${row}→${col} (${signal})`;
  };
  if (focusGroupKey) {
    const hit = changes.find((c) => label(c.key).startsWith(focusGroupKey));
    if (hit) {
      return `${label(hit.key)} ${hit.from} → ${hit.to}`;
    }
  }
  const top = changes.slice(0, 3).map((c) => {
    const sign = c.d > 0 ? "+" : "";
    return `${label(c.key)} ${c.from}→${c.to} (${sign}${c.d})`;
  });
  const more = changes.length > 3 ? ` (+${changes.length - 3} groups)` : "";
  return `groups ${top.join("; ")}${more}`;
}

/** orchestration: stage From→To pairs onto a frozen remap preview (Join Lens); Rust re-validates at `confirm`. */
export function stageFrozenRemapChanges(
  prev: FrozenRemapPreview,
  fromValues: string[],
  toValues: string[],
): FrozenRemapPreview {
  const staged = new Map(prev.changes.map(c => [c.from, c]));
  for (let i = 0; i < fromValues.length; i++) {
    const from = fromValues[i]?.trim();
    const to = toValues[i]?.trim();
    if (!from || to == null || to === "") continue;
    staged.set(from, { from, to });
  }
  return { ...prev, changes: [...staged.values()] };
}
