import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { JoinMapBinding } from "@dwhforge/contracts";
import type {
  ColumnMetadata,
  ConnectionDef,
  SourceDef,
  Workspace,
} from "../types/pipeline";
import {
  blameUnmatchedKey,
  cancelRunningQuery,
  describeWorkspace,
  explainJoinKey,
  formatJoinPrepareHint,
  formatJoinPrepareStatusHint,
  joinKeyNearMiss,
  joinKeyPage,
  type JoinKeyPage,
  joinPrepareStatus,
  prepareJoinInputs,
  previewPreparedJoinSide,
  previewWorkspace,
  type BlameUnmatchedKeyResult,
  type ExplainJoinKeyResult,
  type JoinDiagSample,
  type JoinDiagnostics,
  type JoinKeyNearMiss,
  type JoinKeySide,
  type NearMissHypothesis,
  type ProjectRefContext,
} from "../lib/bridge";
import {
  classifyJoinColumnOrigins,
  type JoinColumnOrigin,
} from "../lib/joinColumnOrigin";
import {
  shouldAutoLoadJoinParents,
  shouldAutoRunJoinDiagnostics,
} from "../lib/joinAutoDiag";
import {
  keyLabelsFromSample,
  mapEntryFromLabel,
  wiredMapKeyLabels,
} from "../lib/joinMapEffect";
import { resolveLeftSourceQueryId } from "../app/matching/planDefaults";
import { workspaceFocusingObject } from "../lib/projectRefs";
import { FindRightDialog } from "./FindRightDialog";
import { groupJoinKeyRows } from "../lib/joinLensKeyGroups";
import { JoinLensCandidates } from "./JoinLensCandidates";
import { confirmTupleMapping, type LensTupleMapping } from "../lib/joinLensConfirm";
import { tupleCell, type TupleParts } from "../lib/joinLensTuple";
import { pairPreview, sourcePreview } from "../lib/joinLensSelectionPreview";
import { PreviewTable } from "./PreviewTable";
import { ErrorBanner } from "./ErrorBanner";
import type { JoinPrepareStatus } from "../lib/bridge";
import { isHostCancelled } from "../lib/hostRpc";

const EMPTY_SIDE_INDICES: number[] = [];
const EMPTY_ROWS: unknown[][] = [];
const EMPTY_COLUMNS: ColumnMetadata[] = [];
/** Stable prop defaults — `sources = []` is a new identity every render → update-depth. */
const EMPTY_SOURCES: SourceDef[] = [];
const EMPTY_CONNECTIONS: ConnectionDef[] = [];

/** Fill result right-origin columns from a Probe right row (hypothetical map pair). */
function overlayRightOntoResultRows(
  baseRows: unknown[][],
  resultColumns: ColumnMetadata[],
  origins: JoinColumnOrigin[],
  rightRow: unknown[],
  rightColumns: ColumnMetadata[],
): unknown[][] {
  const rightByFold = new Map(
    rightColumns.map((c, i) => [fold(c.name), i] as const),
  );
  return baseRows.map((row) => {
    const next = row.slice();
    for (let ci = 0; ci < origins.length; ci++) {
      if (origins[ci] !== "right") continue;
      const name = resultColumns[ci]?.name;
      if (!name) continue;
      const f = fold(name);
      const bare = f.includes("__") ? f.slice(f.lastIndexOf("__") + 2) : f;
      const ri = rightByFold.get(f) ?? rightByFold.get(bare);
      if (ri === undefined) continue;
      next[ci] = rightRow[ri] ?? null;
    }
    return next;
  });
}

function fold(s: string): string {
  return s.replace(/[A-Z]/g, (c) => c.toLowerCase());
}

function cellStr(v: unknown): string {
  if (v === null || v === undefined) return "∅";
  return String(v);
}

function valuesEqual(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (a == null || b == null) return a == null && b == null;
  if (typeof a === "number" || typeof b === "number") {
    const na = Number(a);
    const nb = Number(b);
    if (!Number.isNaN(na) && !Number.isNaN(nb)) return na === nb;
  }
  return String(a) === String(b);
}

function keyValuesFromRow(
  row: unknown[],
  columns: ColumnMetadata[],
  keyNames: string[],
): unknown[] {
  const byFold = new Map(columns.map((c, i) => [fold(c.name), i] as const));
  return keyNames.map((k) => {
    const i = byFold.get(fold(k));
    return i === undefined ? null : (row[i] ?? null);
  });
}

/** Distinct join-key tuples from center result (for keyed parent fetch). */
function uniqueResultKeyTuples(
  resultRows: unknown[][],
  resultColumns: ColumnMetadata[],
  resultKeyNames: string[],
  max = 500,
): unknown[][] {
  if (resultKeyNames.length === 0 || resultRows.length === 0) return [];
  const seen = new Set<string>();
  const out: unknown[][] = [];
  for (const row of resultRows) {
    const tup = keyValuesFromRow(row, resultColumns, resultKeyNames);
    if (tup.every((v) => v == null)) continue;
    const stamp = JSON.stringify(tup);
    if (seen.has(stamp)) continue;
    seen.add(stamp);
    out.push(tup);
    if (out.length >= max) break;
  }
  return out;
}

function keysEqual(a: unknown[], b: unknown[]): boolean {
  if (a.length !== b.length) return false;
  return a.every((v, i) => valuesEqual(v, b[i]));
}

/** Match result rows whose left_on columns equal `sideKeys`. */
function findResultMatches(
  resultRows: unknown[][],
  resultColumns: ColumnMetadata[],
  resultKeyNames: string[],
  sideKeys: unknown[],
): number[] {
  if (sideKeys.length === 0 || sideKeys.every((v) => v == null)) return [];
  const byFold = new Map(
    resultColumns.map((c, i) => [fold(c.name), i] as const),
  );
  const idxs = resultKeyNames.map((k) => byFold.get(fold(k)));
  if (idxs.some((i) => i === undefined)) return [];
  const out: number[] = [];
  for (let r = 0; r < resultRows.length; r++) {
    const row = resultRows[r]!;
    let ok = true;
    for (let k = 0; k < sideKeys.length; k++) {
      if (!valuesEqual(row[idxs[k]!], sideKeys[k])) {
        ok = false;
        break;
      }
    }
    if (ok) out.push(r);
  }
  return out;
}

function asColumns(sample: JoinDiagSample | null | undefined): ColumnMetadata[] {
  if (!sample) return EMPTY_COLUMNS;
  return sample.columns.map((c) => ({ name: c.name, type: c.type }));
}


function blameLabel(b: BlameUnmatchedKeyResult): string {
  switch (b.verdict) {
    case "absent_at_source":
      return "Blame · key absent at source";
    case "filtered_upstream": {
      const step =
        b.dropped_at_step_kind != null
          ? `${b.dropped_at_step_kind}${
              b.dropped_at_step != null ? ` #${b.dropped_at_step}` : ""
            }`
          : "an upstream step";
      return `Blame · filtered upstream at ${step} (was at source, gone at Join input)`;
    }
    case "no_partner":
      return "Blame · no partner on the other side at Join input";
    case "present_on_both":
      return "Blame · key present on both sides (check join type / keys)";
    default:
      return `Blame · ${b.verdict}`;
  }
}

type SideMode = "linked" | "probe";

type SidePanelProps = {
  title: "Left" | "Right";
  mode: SideMode;
  columns: ColumnMetadata[];
  rows: unknown[][];
  visibleIndices: number[];
  keyNames: string[];
  loading: boolean;
  search: string;
  onSearch: (q: string) => void;
  selectedIndex: number | null;
  /** Linked parents highlight. Empty in Probe. */
  linkedIndices: number[];
  onSelect: (index: number) => void;
  listModeLabel: string;
  statusHint: string | null;
  emptyHint: string;
  /** Scroll first parent into view when center parents change. */
  scrollToken: string;
  /** Active center key context, independent of mapping partner selection. */
  contextIndices?: number[];
  /** Rust count for every displayed key tuple, aligned with `rows`. */
  rowCounts?: number[];
  /** Proposed RIGHT for this complete LEFT tuple, independent of focus. */
  draftLabelForRow?: (index: number) => string | null;
  pageNav?: { offset: number; limit: number; total: number; onPrevious: () => void; onNext: () => void };
  /** Probe + selected row: primary Map CTA. */
  selectedKeyLabel?: string | null;
  onAddToMap?: () => void;
  mapButtonLabel?: string;
  /** Probe right: suggest a target for the displayed left source key. */
  onFindRight?: () => void;
  suggestFromLabel?: string | null;
  probeAccessory?: ReactNode;
  probeContent?: ReactNode;
  showProbeContent?: boolean;
};

function SidePanel({
  title,
  mode,
  columns,
  rows,
  visibleIndices,
  keyNames,
  loading,
  search,
  onSearch,
  selectedIndex,
  linkedIndices,
  onSelect,
  listModeLabel,
  statusHint,
  emptyHint,
  scrollToken,
  contextIndices = EMPTY_SIDE_INDICES,
  rowCounts,
  draftLabelForRow,
  pageNav,
  selectedKeyLabel,
  onAddToMap,
  mapButtonLabel = "Save mapping…",
  onFindRight,
  suggestFromLabel,
  probeAccessory,
  probeContent,
  showProbeContent = false,
}: SidePanelProps) {
  const bodyRef = useRef<HTMLDivElement>(null);
  const rowRefs = useRef<Map<number, HTMLButtonElement>>(new Map());
  const keyFold = new Set(keyNames.map(fold));
  const linked = useMemo(() => new Set(linkedIndices), [linkedIndices]);
  const activeSide = selectedIndex != null;
  const context = useMemo(() => new Set(contextIndices), [contextIndices]);

  // LEFT / RIGHT are navigation over distinct JOIN keys, not a second copy of
  // the row-level preview in the center. Keep representative source row indices
  // so selection, evidence, Mapping and full tuple order stay unchanged.
  const displayCols = useMemo(() => keyNames.flatMap((name) => {
    const idx = columns.findIndex(c => fold(c.name) === fold(name));
    return idx < 0 ? [] : [{ col: columns[idx]!, idx }];
  }), [columns, keyNames]);
  const groups = useMemo(() => groupJoinKeyRows(
    visibleIndices,
    index => keyValuesFromRow(rows[index] ?? [], columns, keyNames),
  ), [visibleIndices, rows, columns, keyNames]);

  useEffect(() => {
    const body = bodyRef.current;
    if (!body || visibleIndices.length === 0) return;
    const first = body.querySelector("button");
    first?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [scrollToken, visibleIndices]);

  useEffect(() => {
    const group = groups.find(g => g.indices.some(i => contextIndices.includes(i)));
    if (!group) return;
    rowRefs.current.get(group.index)?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [contextIndices, groups, scrollToken]);

  return (
    <div
      data-testid={`join-lens-${title.toLowerCase()}-pane`}
      className={`flex h-full min-h-0 w-[13.5rem] shrink-0 flex-col overflow-hidden rounded-lg bg-[#071018] shadow-lg shadow-black/40 ${
        activeSide && mode === "probe"
          ? "border-2 border-amber-500/70"
          : "border border-teal-900/40"
      }`}
    >
      <div className="shrink-0 space-y-1.5 border-b border-slate-800 px-2 py-1.5">
        <div
          className={`text-[11px] font-semibold uppercase tracking-wide ${
            title === "Left" ? "text-sky-300/90" : "text-amber-300/90"
          }`}
        >
          {title} · {mode === "linked" ? "all keys" : title === "Left" ? "unmatched keys" : "candidate keys"}
        </div>
        {probeAccessory}
        {mode !== "linked" && !showProbeContent && (
          <input
            type="search"
            value={search}
            onChange={(e) => onSearch(e.target.value)}
            placeholder="Filter…"
            className="w-full rounded border border-slate-700 bg-slate-950 px-1.5 py-1 text-[11px] text-slate-200 outline-none placeholder:text-slate-600 focus:ring-1 focus:ring-teal-700"
          />
        )}
        <div hidden={showProbeContent} className="min-w-0 text-[11px] leading-snug text-slate-500">
          {loading ? "loading…" : listModeLabel}
          {!loading && !showProbeContent && (
            <span className="mt-0.5 block text-teal-300/70">{groups.length} keys on this page</span>
          )}
          {statusHint && (
            <span className="mt-0.5 block text-[11px] text-slate-400">
              {statusHint}
            </span>
          )}
        </div>
      </div>
      {pageNav && <div className="flex shrink-0 items-center justify-between gap-1 border-b border-slate-800 px-2 py-1 text-[10px] text-slate-400">
        <button type="button" disabled={pageNav.offset === 0} onClick={pageNav.onPrevious} className="rounded border border-slate-700 px-2 py-1 disabled:opacity-30">Prev</button>
        <span>{pageNav.total ? `${pageNav.offset + 1}–${Math.min(pageNav.total, pageNav.offset + pageNav.limit)} / ${pageNav.total}` : "0 keys"}</span>
        <button type="button" disabled={pageNav.offset + pageNav.limit >= pageNav.total} onClick={pageNav.onNext} className="rounded border border-slate-700 px-2 py-1 disabled:opacity-30">Next</button>
      </div>}
      {mode === "probe" && onFindRight && !showProbeContent && (
        <div className="shrink-0 space-y-1.5 border-b border-teal-900/50 bg-teal-950/25 px-2 py-2">
          <div className="text-[10px] uppercase tracking-wide text-slate-400">For left key</div>
          <div className="truncate font-mono text-[11px] text-teal-50" title={suggestFromLabel ?? undefined}>
            {suggestFromLabel}
          </div>
          <button
            type="button"
            title="Suggest a matching right value for this left key"
            onClick={onFindRight}
            className="w-full rounded border border-teal-700/70 bg-teal-500/15 px-2 py-1.5 text-[11px] font-semibold text-teal-50 hover:bg-teal-500/25"
          >
            Suggest…
          </button>
        </div>
      )}
      {probeContent}
      <div ref={bodyRef} hidden={showProbeContent} className="min-h-0 flex-1 overflow-auto p-1.5">
        {visibleIndices.length === 0 ? (
          <p className="px-1 py-2 text-[11px] leading-relaxed text-slate-600">
            {loading ? "Loading…" : emptyHint}
          </p>
        ) : (
          groups.map(({ index, indices }) => {
            const row = rows[index]!;
            const selected = selectedIndex != null && indices.includes(selectedIndex);
            const isLinked = indices.some(i => linked.has(i));
            const isContext = indices.some(i => context.has(i));
            return (
              <button
                key={index}
                type="button"
                ref={(el) => {
                  if (el) rowRefs.current.set(index, el);
                  else rowRefs.current.delete(index);
                }}
                onClick={() => onSelect(index)}
                aria-pressed={selected}
                data-result-context={isContext ? "true" : undefined}
                className={`mb-1.5 w-full rounded border p-1.5 text-left last:mb-0 ${
                  selected
                    ? mode === "probe"
                      ? "border-amber-500/80 bg-amber-500/15 ring-1 ring-amber-500/40"
                      : "border-teal-500/70 bg-teal-500/15"
                    : isContext
                      ? "border-sky-400/80 bg-sky-500/15 ring-1 ring-sky-400/50"
                      : isLinked
                        ? "border-teal-800/50 bg-teal-500/5"
                        : "border-slate-800/80 bg-slate-950/80 hover:border-slate-700"
                }`}
              >
                {displayCols.map(({ col: c, idx: ci }) => {
                  const isKey = keyFold.has(fold(c.name));
                  const val = cellStr(row[ci]);
                  return (
                    <div
                      key={c.name}
                      className={`flex gap-1 truncate rounded px-0.5 text-[11px] leading-snug ${
                        isKey ? "bg-teal-500/15 text-teal-50" : ""
                      }`}
                    >
                      <span
                        className={`shrink-0 ${isKey ? "text-teal-300" : "text-slate-600"}`}
                      >
                        {c.name}
                      </span>
                      <span
                        className={`min-w-0 truncate font-mono ${isKey ? "text-teal-50" : "text-slate-300"}`}
                        title={val && val !== "∅" ? val : undefined}
                      >
                        {val}
                      </span>
                    </div>
                  );
                })}
                <div className="mt-1 text-[10px] text-slate-500">
                  {rowCounts?.[index] ?? indices.length} source rows (full input)
                  {isContext && !selected ? " · focused in result" : ""}
                </div>
                {draftLabelForRow?.(index) && (
                  <div data-testid="join-lens-left-draft" className="mt-1 truncate text-[10px] text-amber-300"
                    title={draftLabelForRow(index) ?? undefined}>{draftLabelForRow(index)}</div>
                )}
              </button>
            );
          })
        )}
      </div>
      {mode === "probe" && !showProbeContent &&
        onAddToMap &&
        selectedIndex != null && (
        <div className="shrink-0 space-y-1.5 border-t border-amber-900/50 bg-amber-950/35 px-2 py-2">
          <div className="text-[11px] uppercase tracking-wide text-amber-200/80">
            This key
          </div>
          <div
            className="truncate font-mono text-xs text-amber-50"
            title={selectedKeyLabel ?? undefined}
          >
            {selectedKeyLabel || "∅"}
          </div>
          <div className="flex flex-col gap-1">
            {onAddToMap && (
              <button
                type="button"
                title={mapButtonLabel}
                onClick={onAddToMap}
                className="w-full rounded border border-amber-600/70 bg-amber-500/20 px-2 py-1.5 text-[11px] font-semibold text-amber-50 hover:bg-amber-500/30"
              >
                {mapButtonLabel}
              </button>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

const FIRST_USE_HINT_KEY = "dwh.joinLens.firstUseHint.v1";

export type JoinLensProps = {
  /** Read-only mode observation and optional adjacent control accessory. */
  onModeChange?: (mode: "linked" | "probe") => void;
  noMatchAccessory?: ReactNode;
  enabled: boolean;
  workspace: Workspace;
  /** Host Join↔Mapping binding index (Rust `joinBindings`, ADR-0056). */
  joinMapBindings: readonly JoinMapBinding[];
  hostQueryId: string;
  joinStepIndex: number;
  rightQueryId: string;
  leftOn: string[];
  rightOn: string[];
  connections: ConnectionDef[];
  sources?: SourceDef[];
  /** ADR-0025 reference lowering for join RPCs. */
  projectRef?: ProjectRefContext;
  columns: ColumnMetadata[];
  rows: unknown[][];
  /** Opposite-probe candidates (unmatched samples). */
  joinDiag: JoinDiagnostics | null;
  joinDiagLoading?: boolean;
  /** Bump to force Probe mode (e.g. from Data-banner "Open in Probe"). */
  forceProbeNonce?: number;
  /**
   * Bump after opening a sample Join (e.g. mapping-quality Inspect) to start
   * Load sides once preview is on screen — left TEMP for expensive inputs.
   */
  autoPrepareNonce?: number;
  /**
   * Pin This-row to a result column value (e.g. commercial_sku from overview
   * samples). Join ON keys are the wrong focus after ApplyKeyMap.
   */
  focusResultHint?: { column: string; value: string } | null;
  /** Apply near-miss → insert NormalizeKey before Join. */
  onApplyNearMiss?: (hyp: NearMissHypothesis) => void;
  /**
   * Open KeyMap with From values (and optional To when both sides selected).
   * `side` = which join input gets ApplyKeyMap (usually left for dirty→id).
   */
  onMapKey?: (
    side: JoinKeySide,
    fromValues: string[],
    opts?: {
      toValues?: string[];
      fromParts?: string[][];
      applyColumns?: string[];
      outputColumn?: string;
      /** Full contextual tuple selection; never routed through scalar To fill. */
      tupleMapping?: LensTupleMapping;
      /** ADR-0037: named output cells from one target row (not positional toValues). */
      cellPatches?: import("../lib/keyMap").LensOutputCell[][];
      /**
       * ADR-0042 Auto Apply accepted: merge KeyMap + ApplyKeyMap in place
       * (no Mapping tab hop).
       */
      applyAcceptedInPlace?: boolean;
      fromLabels?: (string | null)[];
      toLabels?: (string | null)[];
    },
  ) => void;
  projectIdentity: string;
  /** The App controller owns progress polling. Release only the captured run. */
  onPrepareStart?: () => () => void;
  prepareContextRevision?: number;
  prepareProgress?: Pick<import("@dwhforge/application/diagnostics/joinHost").OpProgressState, "phase" | "percent"> | null;
  /** Run Join diagnostics (Probe lists unmatched samples). */
  onRunDiagnostics?: () => void;
  /** Clear App Join-diagnostics loading + interrupt Host (Cancel while Finding gaps). */
  onCancelDiagnostics?: () => void;
  /**
   * ADR-0044: open Matching for contextual multi-field review.
   * Does not auto-start a run. Scope must be labelled (selected / cohort / full).
   */
  onOpenMatching?: (opts: {
    scope: "selected" | "cohort" | "full";
    hostQueryId: string;
    joinStepIndex: number;
    leftOn: string[];
    rightOn: string[];
    rightQueryId: string;
    leftSourceQueryId?: string;
    sourceColumns?: string[];
    targetColumns?: string[];
  }) => void;
};

function JoinLensImpl({
  enabled,
  workspace,
  joinMapBindings,
  hostQueryId,
  joinStepIndex,
  rightQueryId,
  leftOn,
  rightOn,
  connections = EMPTY_CONNECTIONS,
  sources = EMPTY_SOURCES,
  projectRef,
  columns,
  rows,
  joinDiag,
  joinDiagLoading = false,
  forceProbeNonce = 0,
  onOpenMatching,
  autoPrepareNonce = 0,
  focusResultHint = null,
  onApplyNearMiss,
  onMapKey,
  projectIdentity,
  onPrepareStart,
  prepareContextRevision,
  prepareProgress,
  onRunDiagnostics,
  onCancelDiagnostics,
  onModeChange,
  noMatchAccessory,
}: JoinLensProps) {
  /** All rows mode: parent schemas + sample rows for the active result. */
  const [parentLeftCols, setParentLeftCols] = useState<ColumnMetadata[]>([]);
  const [parentRightCols, setParentRightCols] = useState<ColumnMetadata[]>([]);
  const [, setParentLeftRows] = useState<unknown[][]>([]);
  const [, setParentRightRows] = useState<unknown[][]>([]);
  const [, setLeftSideLoading] = useState(false);
  const [, setRightSideLoading] = useState(false);
  const [samplesLoaded, setSamplesLoaded] = useState(false);
  const [samplesLoading, setSamplesLoading] = useState(false);
  const [samplesError, setSamplesError] = useState<string | null>(null);
  const [prepareLoading, setPrepareLoading] = useState(false);
  const [prepared, setPrepared] = useState(false);
  const [prepareStatus, setPrepareStatus] = useState<JoinPrepareStatus | null>(
    null,
  );
  const [prepareHint, setPrepareHint] = useState<string | null>(null);
  const prepareRunRef = useRef<{ release?: () => void } | null>(null);
  const preparePct = prepareProgress?.percent ?? null;
  const preparePhase = prepareProgress?.phase ?? null;
  /** Avoid re-firing auto-diag after cancel for the same Join. */
  const autoDiagAttemptedRef = useRef<string>("");
  /** Avoid re-firing auto Show rows for the same Join. */
  const autoSamplesAttemptedRef = useRef<string>("");
  /**
   * Invalidate in-flight This-row sample loads. Without this, a graph remount /
   * Join wipe between left and right await left left empty + right filled and
   * samplesLoaded=true (auto Show rows never retries).
   */
  const samplesLoadGenRef = useRef(0);
  /** Gen of the load currently in flight (0 = none). Used to free the auto-attempt gate on abort. */
  const activeSamplesGenRef = useRef(0);

  // Unmatched keys are the primary workflow. All keys remain one click away.
  const [sideMode, setSideMode] = useState<SideMode>("probe");
  useEffect(() => {
    if (enabled) onModeChange?.(sideMode);
  }, [enabled, sideMode, onModeChange]);
  const [searchLeft, setSearchLeft] = useState("");
  const [searchRight, setSearchRight] = useState("");
  const [leftOffset, setLeftOffset] = useState(0);
  const [rightOffset, setRightOffset] = useState(0);
  const [keyPages, setKeyPages] = useState<{
    stamp: string; left: JoinKeyPage; right: JoinKeyPage;
  } | null>(null);
  const [keyPageError, setKeyPageError] = useState<string | null>(null);
  const [keyPageLoading, setKeyPageLoading] = useState(false);
  const [rightKeyExplain, setRightKeyExplain] = useState<ExplainJoinKeyResult | null>(null);
  const [rightView, setRightView] = useState<"no-match" | "candidates">("candidates");
  // One proposed RIGHT for each complete, ordered LEFT tuple. This is UI-only
  // draft state, never a saved/approved Mapping. Fence by project + JOIN scope.
  const [candidateDrafts, setCandidateDrafts] = useState<{
    scope: string; byLeft: Record<string, LensTupleMapping>;
  } | null>(null);
  const [leftSel, setLeftSel] = useState<number | null>(null);
  const [rightSel, setRightSel] = useState<number | null>(null);
  const [activeIndex, setActiveIndex] = useState(0);
  const [matchesOnly, setMatchesOnly] = useState(false);
  const [keyExplain, setKeyExplain] = useState<ExplainJoinKeyResult | null>(
    null,
  );
  const [keyBlame, setKeyBlame] = useState<BlameUnmatchedKeyResult | null>(
    null,
  );
  const [keyExplainLoading, setKeyExplainLoading] = useState(false);
  const [keyExplainError, setKeyExplainError] = useState<string | null>(null);
  const [nearMiss, setNearMiss] = useState<JoinKeyNearMiss | null>(null);
  const [nearMissLoading, setNearMissLoading] = useState(false);
  const [nearMissOpen, setNearMissOpen] = useState(false);
  const [mapToast, setMapToast] = useState<string | null>(null);
  /** Join key parts for Find Right (display label is join(" · "), not the From value). */
  const [findRightParts, setFindRightParts] = useState<TupleParts | null>(null);
  const [findRightOwner, setFindRightOwner] = useState<string | null>(null);
  const [showFirstUseHint, setShowFirstUseHint] = useState(() => {
    try {
      return localStorage.getItem(FIRST_USE_HINT_KEY) !== "1";
    } catch {
      return true;
    }
  });

  // An exact content stamp fences stale pages across project/Join edits.
  const keyPageRequestStamp = JSON.stringify({ enabled, projectIdentity,
    prepareContextRevision, workspace, connections, sources, projectRef, hostQueryId,
    joinStepIndex, sideMode, searchLeft, searchRight, leftOffset, rightOffset });
  const leftKeyPage = keyPages?.stamp === keyPageRequestStamp ? keyPages.left : null;
  const rightKeyPage = keyPages?.stamp === keyPageRequestStamp ? keyPages.right : null;
  useEffect(() => {
    if (!enabled || !hostQueryId || joinStepIndex < 1) return;
    let cancelled = false;
    setLeftSel(null);
    setRightSel(null);
    setKeyPageLoading(true);
    setKeyPageError(null);
    const request = (side: "left" | "right", search: string, offset: number, unmatchedOnly: boolean) =>
      joinKeyPage({ workspace, hostQueryId, joinStepIndex, connections, sources,
        projectRef, side, search, offset, limit: 50, unmatchedOnly });
    // HeavyScheduler has only one pending Analysis slot. Promise.all(left, right)
    // causes one key catalogue request to supersede the other before execution.
    // Serialize the two queries; retry only scheduler supersession from *other*
    // Analysis consumers (diagnostics/inspect). Never retry actual SQL failures.
    const sleep = (ms: number) => new Promise<void>(resolve => {
      window.setTimeout(resolve, ms);
    });
    const read = async (
      side: "left" | "right", search: string, offset: number, unmatchedOnly: boolean,
    ): Promise<JoinKeyPage | null> => {
      for (let attempt = 0; attempt < 6; attempt++) {
        if (cancelled) return null;
        try {
          return await request(side, search, offset, unmatchedOnly);
        } catch (e) {
          if (cancelled) return null;
          if (!String(e).includes("Preview superseded.") || attempt === 5) throw e;
          await sleep(80 * (attempt + 1));
        }
      }
      return null;
    };
    // RIGHT is the full candidate universe even while inspecting unmatched LEFT.
    // Matching's bounded Suggested view is a separate, explicitly incomplete view.
    void (async () => {
      try {
        const left = await read("left", searchLeft, leftOffset, sideMode === "probe");
        if (cancelled || !left) return;
        const right = await read("right", searchRight, rightOffset, false);
        if (cancelled || !right) return;
        setKeyPages({ stamp: keyPageRequestStamp, left, right });
        setKeyPageError(null);
      } catch (e) {
        if (!cancelled) setKeyPageError(String(e));
      } finally {
        if (!cancelled) setKeyPageLoading(false);
      }
    })();
    return () => { cancelled = true; };
    // Content-stable stamp is the sole authority for this async request.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [keyPageRequestStamp]);

  const leftInputWs = useMemo((): Workspace | null => {
    if (!hostQueryId || joinStepIndex < 1) return null;
    return {
      ...workspace,
      focus_query_id: hostQueryId,
      queries: workspace.queries.map((q) =>
        q.id === hostQueryId
          ? { ...q, steps: q.steps.slice(0, joinStepIndex) }
          : q,
      ),
    };
  }, [workspace, hostQueryId, joinStepIndex]);

  const rightInputWs = useMemo((): Workspace | null => {
    if (!rightQueryId) return null;
    // Display key may be `xref:…` — wrap External in a local FromQuery focus.
    return workspaceFocusingObject(workspace, rightQueryId);
  }, [workspace, rightQueryId]);

  // Schema refresh only when the Join identity changes — not on every workspace
  // object churn (that wiped samples and blocked auto Show rows via attempted ref).
  const joinParentsKey = `${hostQueryId}#${joinStepIndex}#${rightQueryId}#${leftOn.join("\0")}#${rightOn.join("\0")}`;

  // Drop ownership on a changed execution scope or unmount. A late result
  // from the previous Lens must not reload samples or end a newer run.
  function releasePrepare() {
    const run = prepareRunRef.current;
    prepareRunRef.current = null;
    run?.release?.();
  }
  useLayoutEffect(() => {
    setPrepareLoading(false);
    return releasePrepare;
  }, [enabled, projectIdentity, joinParentsKey, workspace, projectRef, connections, sources, prepareContextRevision]);

  const connectionsRef = useRef(connections);
  const sourcesRef = useRef(sources);
  const projectRefRef = useRef(projectRef);
  const workspaceRef = useRef(workspace);
  connectionsRef.current = connections;
  sourcesRef.current = sources;
  projectRefRef.current = projectRef;
  workspaceRef.current = workspace;

  useEffect(() => {
    if (!enabled || !leftInputWs || !rightInputWs) return;
    let cancelled = false;
    // Drop any in-flight sample load that may have set only one side.
    samplesLoadGenRef.current += 1;
    setLeftSideLoading((v) => (v ? v : true));
    setRightSideLoading((v) => (v ? v : true));
    setSamplesLoading((v) => (v ? false : v));
    setSamplesLoaded((v) => (v ? false : v));
    setSamplesError((cur) => (cur == null ? cur : null));
    // Guard empties — unguarded `setX([])` never bails (new [] ≠ prev []).
    setParentLeftRows((cur) => (cur.length === 0 ? cur : EMPTY_ROWS));
    setParentRightRows((cur) => (cur.length === 0 ? cur : EMPTY_ROWS));
    // Allow small-join auto-load to run again after this wipe.
    autoSamplesAttemptedRef.current = "";
    void (async () => {
      try {
        const left = await describeWorkspace(
          leftInputWs,
          connectionsRef.current,
          sourcesRef.current,
          projectRefRef.current,
        );
        if (cancelled) return;
        setParentLeftCols(left.columns);
      } catch {
        if (!cancelled) setParentLeftCols((c) => (c.length === 0 ? c : EMPTY_COLUMNS));
      } finally {
        if (!cancelled) setLeftSideLoading(false);
      }
      try {
        const right = await describeWorkspace(
          rightInputWs,
          connectionsRef.current,
          sourcesRef.current,
          projectRefRef.current,
        );
        if (cancelled) return;
        setParentRightCols(right.columns);
      } catch {
        if (!cancelled) setParentRightCols((c) => (c.length === 0 ? c : EMPTY_COLUMNS));
      } finally {
        if (!cancelled) setRightSideLoading(false);
      }
    })();
    return () => {
      cancelled = true;
      samplesLoadGenRef.current += 1;
    };
    // joinParentsKey only — connections/sources via refs (unstable [] defaults used to loop).
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [enabled, joinParentsKey, leftInputWs, rightInputWs]);

  function refreshPrepareStatus() {
    if (!hostQueryId || joinStepIndex < 1) return;
    void joinPrepareStatus(
      workspaceRef.current,
      hostQueryId,
      joinStepIndex,
      sourcesRef.current,
      connectionsRef.current,
      projectRefRef.current,
    )
      .then((s) => {
        setPrepareStatus(s);
        setPrepared(s.prepared);
        if (s.prepared) {
          setPrepareHint(formatJoinPrepareStatusHint(s));
          // One auto attempt per Join revision — do not retry on every status poll.
          // samplesError means the attempt finished; wait for manual Retry.
          const id = joinParentsKey;
          if (
            !samplesLoaded &&
            !samplesLoading &&
            !samplesError &&
            autoSamplesAttemptedRef.current !== id
          ) {
            autoSamplesAttemptedRef.current = id;
            void loadLinkedSamples({
              forcePrepared: true,
              reason: "auto",
            });
          }
        } else if (s.stale) {
          setPrepareHint("Outdated — Reload sides");
          setPrepared(false);
        } else {
          setPrepareHint(null);
        }
      })
      .catch(() => {
        setPrepareStatus(null);
        setPrepared(false);
        setPrepareHint(null);
      });
  }

  useEffect(() => {
    if (!enabled) return;
    refreshPrepareStatus();
    // joinParentsKey — not workspace/sources object identity.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [enabled, joinParentsKey]);

  const resultKeysFetchedRef = useRef("");
  const resultKeysStamp = useMemo(() => {
    const tuples = uniqueResultKeyTuples(rows, columns, leftOn);
    return `${tuples.length}:${JSON.stringify(tuples)}`;
  }, [rows, columns, leftOn]);

  useEffect(() => {
    autoDiagAttemptedRef.current = "";
    autoSamplesAttemptedRef.current = "";
    resultKeysFetchedRef.current = "";
  }, [hostQueryId, joinStepIndex]);

  // Re-fetch parents when the center result's join keys change (Inspect cohort,
  // filter, etc.) — keyed L/R load, not a blind LIMIT 50 head.
  useEffect(() => {
    if (!enabled || sideMode !== "linked" || !prepared) return;
    if (!hostQueryId || joinStepIndex < 1) return;
    if (rows.length === 0) return;
    if (resultKeysFetchedRef.current === resultKeysStamp) return;
    resultKeysFetchedRef.current = resultKeysStamp;
    void loadLinkedSamples({ forcePrepared: true, reason: "manual" });
    // eslint-disable-next-line react-hooks/exhaustive-deps -- one fetch per key set
  }, [
    enabled,
    sideMode,
    prepared,
    resultKeysStamp,
    hostQueryId,
    joinStepIndex,
    rows.length,
  ]);

  // Small joins / prepared sides: auto-load This-row parent samples.
  // Also recovers when an earlier attempt was aborted (gen bump) while the
  // attempt gate stayed set — otherwise UI sits on “loading parents…” forever.
  useEffect(() => {
    if (!enabled || sideMode !== "linked") return;
    if (!hostQueryId || joinStepIndex < 1) return;
    if (samplesLoaded || samplesLoading || samplesError) return;
    const preparedReady = !!prepareStatus?.prepared;
    const autoOk = shouldAutoLoadJoinParents(
      workspace,
      hostQueryId,
      joinStepIndex,
      prepareStatus,
    );
    if (!preparedReady && !autoOk) return;
    const id = joinParentsKey;
    // Do not clear-and-retry in the same effect: that re-fires forever when a
    // load aborts and leaves gen=0 with the attempt gate still set.
    if (autoSamplesAttemptedRef.current === id) return;
    autoSamplesAttemptedRef.current = id;
    void loadLinkedSamples({
      forcePrepared: preparedReady,
      reason: "auto",
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps -- loadLinkedSamples closes over latest prepared/inputs
  }, [
    enabled,
    sideMode,
    joinParentsKey,
    prepareStatus?.prepared,
    prepareStatus?.stale,
    samplesLoaded,
    samplesLoading,
    samplesError,
  ]);

  function runPrepare(force = false) {
    if (!hostQueryId || joinStepIndex < 1 || prepareRunRef.current) return;
    const run = { release: onPrepareStart?.() };
    prepareRunRef.current = run;
    setPrepareLoading(true);
    void cancelRunningQuery().catch(() => {});
    void prepareJoinInputs(
      workspace,
      hostQueryId,
      joinStepIndex,
      connections,
      sources,
      force,
      projectRef,
    )
      .then((r) => {
        if (prepareRunRef.current !== run) return;
        setPrepared(true);
        setPrepareHint(formatJoinPrepareHint(r));
        setPrepareStatus({
          prepared: true,
          fingerprint: r.fingerprint,
          host_query_id: r.host_query_id,
          join_step_index: r.join_step_index,
          left_rows: r.left_rows,
          right_rows: r.right_rows,
          left_expensive: r.left_expensive,
          right_expensive: r.right_expensive,
          left_materialized: r.left_materialized,
          right_materialized: r.right_materialized,
          stale: false,
        });
        // Allow auto-diag again after a fresh prepare (sizes may now qualify).
        autoDiagAttemptedRef.current = "";
        // Explicit prepare completion may refresh parents once.
        autoSamplesAttemptedRef.current = joinParentsKey;
        void loadLinkedSamples({ forcePrepared: true, reason: "prepare" });
      })
      .catch(() => {
        if (prepareRunRef.current === run) setPrepared(false);
      })
      .finally(() => {
        if (prepareRunRef.current !== run) return;
        releasePrepare();
        setPrepareLoading(false);
      });
  }

  // Mapping-quality Inspect (and similar): JoinLens mounts only after preview
  // rows exist, so starting Load sides here does not race the first preview.
  // Engine materializes expensive sides only (left for Derive/ApplyKeyMap; cheap
  // CSV right stays live).
  const autoPreparedForNonceRef = useRef(0);
  useEffect(() => {
    if (!enabled || !autoPrepareNonce) return;
    if (autoPreparedForNonceRef.current === autoPrepareNonce) return;
    if (!hostQueryId || joinStepIndex < 1) return;
    autoPreparedForNonceRef.current = autoPrepareNonce;
    runPrepare(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- one-shot per nonce
  }, [enabled, autoPrepareNonce, hostQueryId, joinStepIndex]);

  // Overview samples are commercial_sku values; Join ON is canonical_key after map.
  const focusHintAppliedRef = useRef("");
  useEffect(() => {
    if (!enabled || !focusResultHint || !rows.length || !columns.length) return;
    const stamp = `${hostQueryId}|${focusResultHint.column}|${focusResultHint.value}|${rows.length}`;
    if (focusHintAppliedRef.current === stamp) return;
    const col = columns.findIndex(
      (column) => column.name === focusResultHint.column,
    );
    if (col < 0) return;
    const want = focusResultHint.value;
    const idx = rows.findIndex((row) => String(row[col] ?? "") === want);
    if (idx < 0) return;
    focusHintAppliedRef.current = stamp;
    setActiveIndex(idx);
  }, [enabled, focusResultHint, rows, columns, hostQueryId]);

  function loadLinkedSamples(opts?: {
    forcePrepared?: boolean;
    /** auto = effect; prepare = after Prepare; manual = Show rows / Retry. */
    reason?: "auto" | "prepare" | "manual";
  }) {
    const reason = opts?.reason ?? "manual";
    // After Prepare / manual Retry, refresh even if an open-load is in flight.
    if (
      samplesLoading &&
      !opts?.forcePrepared &&
      reason !== "manual" &&
      reason !== "prepare"
    ) {
      return;
    }
    const usePrepared = opts?.forcePrepared || prepared;
    const gen = ++samplesLoadGenRef.current;
    activeSamplesGenRef.current = gen;
    setSamplesError(null);
    setSamplesLoading(true);
    setLeftSideLoading(true);
    setRightSideLoading(true);
    void (async () => {
      let ok = false;
      let errMsg: string | null = null;
      try {
        let left: { columns: ColumnMetadata[]; rows: unknown[][] } | null =
          null;
        let right: { columns: ColumnMetadata[]; rows: unknown[][] } | null =
          null;
        if (usePrepared) {
          // Prefer parents for keys present in the center result. Blind LIMIT 50
          // only covers early rows — Inspect cohorts (row 3+) looked empty.
          // Values come from result left_on; column names are side-specific ON.
          const keyTuples = uniqueResultKeyTuples(rows, columns, leftOn);
          const limit = Math.max(50, keyTuples.length);
          const leftFilter =
            keyTuples.length > 0 && leftOn.length > 0
              ? { keyColumns: leftOn, keyTuples }
              : undefined;
          const rightFilter =
            keyTuples.length > 0 && rightOn.length > 0
              ? { keyColumns: rightOn, keyTuples }
              : undefined;
          // Fetch both before writing — never leave "right only" mid-flight.
          left = await previewPreparedJoinSide("left", limit, leftFilter);
          if (gen !== samplesLoadGenRef.current) return;
          right = await previewPreparedJoinSide("right", limit, rightFilter);
        } else if (leftInputWs && rightInputWs) {
          left = await previewWorkspace(
            leftInputWs,
            connections,
            sources,
            projectRef,
          );
          if (gen !== samplesLoadGenRef.current) return;
          right = await previewWorkspace(
            rightInputWs,
            connections,
            sources,
            projectRef,
          );
        }
        if (gen !== samplesLoadGenRef.current) return;
        if (left && right) {
          setParentLeftCols(left.columns);
          setParentLeftRows(left.rows);
          setParentRightCols(right.columns);
          setParentRightRows(right.rows);
          ok = true;
        } else {
          errMsg = "Could not load left/right parent rows.";
        }
      } catch (e) {
        if (gen !== samplesLoadGenRef.current) return;
        setParentLeftRows([]);
        setParentRightRows([]);
        // Preview-lane newest-wins must not sticky as samplesError (ADR-0031).
        if (!isHostCancelled(e)) {
          errMsg =
            typeof e === "string"
              ? e
              : e instanceof Error
                ? e.message
                : "Failed to load parent rows.";
        }
        // Keep autoSamplesAttemptedRef — one auto try per Join revision.
      } finally {
        if (gen !== samplesLoadGenRef.current) {
          // Aborted (wipe/cancel/newer load). Free the auto-attempt gate only if
          // we were still the active starter — otherwise a newer load owns it.
          if (activeSamplesGenRef.current === gen) {
            activeSamplesGenRef.current = 0;
            autoSamplesAttemptedRef.current = "";
          }
          return;
        }
        activeSamplesGenRef.current = 0;
        setLeftSideLoading(false);
        setRightSideLoading(false);
        setSamplesLoading(false);
        if (ok) {
          setSamplesLoaded(true);
          setSamplesError(null);
        } else if (errMsg) {
          setSamplesLoaded(false);
          setSamplesError(errMsg);
        }
      }
    })();
  }

  function cancelHeavy() {
    // Invalidate in-flight parent preview without clearing the auto-attempt
    // gate (Cancel must not restart the same load).
    samplesLoadGenRef.current += 1;
    setSamplesLoading(false);
    setLeftSideLoading(false);
    setRightSideLoading(false);
    setNearMissLoading(false);
    releasePrepare();
    setPrepareLoading(false);
    if (!samplesLoaded) {
      setSamplesError("Load cancelled. Use Retry to load parent rows.");
    }
    // App-owned diagnosticsLoading must clear here — Host interrupt alone is not enough
    // if the heavy RPC never settles (stuck DuckDB / queued worker).
    if (onCancelDiagnostics) onCancelDiagnostics();
    else void cancelRunningQuery().catch(() => {});
  }

  function runNearMiss() {
    if (!hostQueryId || joinStepIndex < 1 || nearMissLoading) return;
    setNearMissLoading(true);
    setNearMissOpen(true);
    void joinKeyNearMiss(
      workspace,
      hostQueryId,
      joinStepIndex,
      connections,
      sources,
      projectRef,
    )
      .then((r) => setNearMiss(r))
      .catch(() => setNearMiss(null))
      .finally(() => setNearMissLoading(false));
  }

  useEffect(() => {
    samplesLoadGenRef.current += 1;
    setLeftSel((cur) => (cur == null ? cur : null));
    setRightSel((cur) => (cur == null ? cur : null));
    setSearchLeft((cur) => (cur === "" ? cur : ""));
    setSearchRight((cur) => (cur === "" ? cur : ""));
    setMatchesOnly((cur) => (cur ? false : cur));
    setActiveIndex((cur) => (cur === 0 ? cur : 0));
    setSideMode("linked");
    setKeyExplain((cur) => (cur == null ? cur : null));
    setKeyBlame((cur) => (cur == null ? cur : null));
    setKeyExplainError((cur) => (cur == null ? cur : null));
    setNearMiss((cur) => (cur == null ? cur : null));
    setNearMissOpen((cur) => (cur ? false : cur));
    setSamplesLoading((cur) => (cur ? false : cur));
    setSamplesLoaded((cur) => (cur ? false : cur));
    setSamplesError((cur) => (cur == null ? cur : null));
    setParentLeftRows((cur) => (cur.length === 0 ? cur : EMPTY_ROWS));
    setParentRightRows((cur) => (cur.length === 0 ? cur : EMPTY_ROWS));
    setPrepared((cur) => (cur ? false : cur));
    setPrepareHint((cur) => (cur == null ? cur : null));
  }, [hostQueryId, joinStepIndex, leftOn.join("\0"), rightOn.join("\0")]);

  // After join-identity reset — so return-from-KeyMap restore wins over linked default.
  useEffect(() => {
    if (!forceProbeNonce) return;
    setSideMode("probe");
    setMatchesOnly(false);
    setSearchLeft("");
    setSearchRight("");
    setKeyExplain(null);
    setKeyBlame(null);
    setKeyExplainError(null);
    setLeftSel(null);
    setRightSel(null);
  }, [forceProbeNonce]);

  const unmatchedLeft = joinDiag?.unmatched_left ?? null;
  const unmatchedRight = joinDiag?.unmatched_right ?? null;

  const joinMapCtx = useMemo(
    () => ({
      hostQueryId,
      joinStepIndex,
      rightQueryId,
      leftOn,
      rightOn,
    }),
    [hostQueryId, joinStepIndex, rightQueryId, leftOn, rightOn],
  );

  /** Only the ApplyKeyMap wired to this Join — a project KeyMap alone is not assigned. */
  const mappedKeys = useMemo(
    () => wiredMapKeyLabels(workspace, joinMapCtx, joinMapBindings),
    [workspace, joinMapCtx, joinMapBindings],
  );

  const probeLeftCols = useMemo(
    () => asColumns(unmatchedLeft),
    [unmatchedLeft],
  );
  const probeRightCols = useMemo(
    () => asColumns(unmatchedRight),
    [unmatchedRight],
  );
  // Stable empty fallback — `?? []` is a new identity every render and was
  // re-triggering explainFocus effects ("Maximum update depth exceeded").
  // Navigation is sourced from Rust's entire JOIN inputs. Parent samples are
  // only for detailed inspection, never a basis for key-list completeness.
  const leftCols = useMemo<ColumnMetadata[]>(() =>
    (leftKeyPage?.key_columns ?? []).map(name => ({ name, type: "VARCHAR" })), [leftKeyPage]);
  const rightCols = useMemo<ColumnMetadata[]>(() =>
    (rightKeyPage?.key_columns ?? []).map(name => ({ name, type: "VARCHAR" })), [rightKeyPage]);
  const leftRows = useMemo<unknown[][]>(() => leftKeyPage?.rows.map(r => r.parts) ?? EMPTY_ROWS, [leftKeyPage]);
  const rightRows = useMemo<unknown[][]>(() => rightKeyPage?.rows.map(r => r.parts) ?? EMPTY_ROWS, [rightKeyPage]);

  const pairMode = leftSel != null && rightSel != null;
  const sideProbe = leftSel != null || rightSel != null;

  // Full-input explain for the probe focus. Prefer left when both selected so
  // pair preview keeps the same left sample (right only fills right cols).
  const explainFocus = useMemo(() => {
    if (leftSel != null) {
      return { side: "left" as const, index: leftSel };
    }
    if (rightSel != null) {
      return { side: "right" as const, index: rightSel };
    }
    return null;
  }, [leftSel, rightSel]);

  const explainKeysStamp = useMemo(() => {
    if (!explainFocus) return "";
    const { side, index } = explainFocus;
    const row = side === "left" ? leftRows[index] : rightRows[index];
    const cols = side === "left" ? leftCols : rightCols;
    const keysOn = side === "left" ? leftOn : rightOn;
    if (!row) return "";
    const keys = keyValuesFromRow(row, cols, keysOn);
    if (keys.length === 0 || keys.every((v) => v == null)) return "";
    return `${side}:${index}:${JSON.stringify(keys)}:${projectIdentity}:${prepareContextRevision}:${JSON.stringify(workspace)}`;
  }, [
    explainFocus,
    leftRows,
    rightRows,
    leftCols,
    rightCols,
    leftOn,
    rightOn,
    projectIdentity,
    prepareContextRevision,
    workspace,
  ]);

  useEffect(() => {
    if (!enabled || !explainFocus || !explainKeysStamp) {
      // Guard: unconditional setState here + unstable leftOn/workspace identities
      // previously re-entered React ("Maximum update depth exceeded").
      setKeyExplain((cur) => (cur == null ? cur : null));
      setKeyBlame((cur) => (cur == null ? cur : null));
      setKeyExplainError((cur) => (cur == null ? cur : null));
      setKeyExplainLoading((cur) => (cur ? false : cur));
      return;
    }
    const { side, index } = explainFocus;
    const row = side === "left" ? leftRows[index] : rightRows[index];
    const cols = side === "left" ? leftCols : rightCols;
    const keysOn = side === "left" ? leftOn : rightOn;
    if (!row) return;
    const keys = keyValuesFromRow(row, cols, keysOn);
    if (keys.length === 0 || keys.every((v) => v == null)) return;
    let cancelled = false;
    setKeyExplainLoading(true);
    setKeyExplainError(null);
    setKeyBlame(null);
    void explainJoinKey(
      workspace,
      hostQueryId,
      joinStepIndex,
      side,
      keys,
      connections,
      sources,
      projectRef,
    )
      .then(async (ex) => {
        if (cancelled) return;
        setKeyExplain(ex);
        setMatchesOnly((m) => (m ? m : true));
        if (ex.result_match_count === 0) {
          try {
            const blame = await blameUnmatchedKey(
              workspace,
              hostQueryId,
              joinStepIndex,
              side,
              keys,
              connections,
              sources,
              projectRef,
            );
            if (!cancelled) setKeyBlame(blame);
          } catch (e) {
            if (!cancelled) {
              setKeyBlame(null);
              setKeyExplainError(typeof e === "string" ? e : String(e));
            }
          }
        } else {
          setKeyBlame(null);
        }
        setKeyExplainLoading(false);
      })
      .catch((e) => {
        if (cancelled) return;
        setKeyExplain(null);
        setKeyBlame(null);
        setKeyExplainLoading(false);
        setKeyExplainError(typeof e === "string" ? e : String(e));
      });
    return () => {
      cancelled = true;
    };
    // explainKeysStamp is the content key; live IR via closure on enabled fetch.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [enabled, explainKeysStamp, hostQueryId, joinStepIndex]);

  // RIGHT key may be entirely different from LEFT. Inspect its source rows
  // separately; do not try to recover them from the (unmatched) JOIN result.
  const rightPickedStamp = rightSel == null ? "" : JSON.stringify(keyValuesFromRow(
    rightRows[rightSel] ?? [], rightCols, rightOn));
  useEffect(() => {
    if (!enabled || rightSel == null || !rightPickedStamp) {
      setRightKeyExplain(prev => prev == null ? prev : null);
      return;
    }
    const parts = keyValuesFromRow(rightRows[rightSel] ?? [], rightCols, rightOn);
    if (parts.length !== rightOn.length) return;
    let cancelled = false;
    void explainJoinKey(workspace, hostQueryId, joinStepIndex, "right", parts,
      connections, sources, projectRef)
      .then(result => { if (!cancelled) setRightKeyExplain(result); })
      .catch(() => { if (!cancelled) setRightKeyExplain(null); });
    return () => { cancelled = true; };
    // Stamp captures key contents and current server-side page.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [enabled, rightPickedStamp, rightSel, projectIdentity, prepareContextRevision]);

  // Pair preview is not a blame context — drop blame when both sides selected.
  useEffect(() => {
    if (pairMode) setKeyBlame((cur) => (cur == null ? cur : null));
  }, [pairMode]);

  /** Result rows matching current side selection (one side or both). */
  const matchedIndices = useMemo(() => {
    if (!sideProbe) return [] as number[];

    if (pairMode) {
      const lRow = leftRows[leftSel!];
      if (!lRow) return [];
      // Base preview on left key. When keys ≠ right (map pair), right cols are
      // overlaid hypothetically in displayRows; when equal, these are real hits.
      return findResultMatches(
        rows,
        columns,
        leftOn,
        keyValuesFromRow(lRow, leftCols, leftOn),
      );
    }

    if (leftSel != null) {
      const row = leftRows[leftSel];
      if (!row) return [];
      return findResultMatches(
        rows,
        columns,
        leftOn,
        keyValuesFromRow(row, leftCols, leftOn),
      );
    }
    const row = rightRows[rightSel!];
    if (!row) return [];
    return findResultMatches(
      rows,
      columns,
      leftOn,
      keyValuesFromRow(row, rightCols, rightOn),
    );
  }, [
    sideProbe,
    pairMode,
    leftSel,
    rightSel,
    leftRows,
    rightRows,
    leftCols,
    rightCols,
    leftOn,
    rightOn,
    rows,
    columns,
  ]);

  /** Pair selected but keys differ → preview as if left mapped to right. */
  const pairHypothetical = useMemo(() => {
    if (!pairMode || leftSel == null || rightSel == null) return false;
    const lRow = leftRows[leftSel];
    const rRow = rightRows[rightSel];
    if (!lRow || !rRow) return false;
    return !keysEqual(
      keyValuesFromRow(lRow, leftCols, leftOn),
      keyValuesFromRow(rRow, rightCols, rightOn),
    );
  }, [
    pairMode,
    leftSel,
    rightSel,
    leftRows,
    rightRows,
    leftCols,
    rightCols,
    leftOn,
    rightOn,
  ]);

  // Keep Matches-only on when forming a map pair so the center stays focused.
  useEffect(() => {
    if (pairMode) setMatchesOnly(true);
  }, [pairMode]);

  const columnOrigins = useMemo(
    () =>
      classifyJoinColumnOrigins(
        columns.map((c) => c.name),
        leftOn,
        parentLeftCols.map((c) => c.name),
        parentRightCols.map((c) => c.name),
      ),
    [columns, leftOn, parentLeftCols, parentRightCols],
  );

  // Focus highlights the matching key wherever it occurs in the FULL page;
  // it never changes the set of keys shown in LEFT/RIGHT.
  const focusRow = rows[activeIndex];
  const linkedLeft = sideMode === "linked" && focusRow
    ? leftRows.map((_,i) => i).filter(i => keysEqual(
        keyValuesFromRow(leftRows[i]!, leftCols, leftOn),
        keyValuesFromRow(focusRow, columns, leftOn)))
    : EMPTY_SIDE_INDICES;
  const linkedRight = sideMode === "linked" && focusRow
    ? rightRows.map((_,i) => i).filter(i => keysEqual(
        keyValuesFromRow(rightRows[i]!, rightCols, rightOn),
        keyValuesFromRow(focusRow, columns, rightOn)))
    : EMPTY_SIDE_INDICES;

  /**
   * Linked: parents of center only (stable pin order) — no text filter
   * (usually 1 row; a search box felt broken).
   * Probe: unmatched diag sample, substring filter on cell values (L/R same).
   */
  const visibleLeft = useMemo(() => leftRows.map((_,i) => i), [leftRows]);

  const visibleRight = useMemo(() => rightRows.map((_,i) => i), [rightRows]);

  // After a key is mapped away, drop side highlight but keep the center result row.
  useEffect(() => {
    if (sideMode !== "probe") return;
    if (leftSel != null && !visibleLeft.includes(leftSel)) {
      setLeftSel(null);
      setKeyExplain(null);
      setKeyBlame(null);
      setKeyExplainError(null);
    }
  }, [sideMode, leftSel, visibleLeft]);

  useEffect(() => {
    if (sideMode !== "probe") return;
    if (rightSel != null && !visibleRight.includes(rightSel)) {
      setRightSel(null);
      if (leftSel == null) {
        setKeyExplain(null);
        setKeyBlame(null);
        setKeyExplainError(null);
      }
    }
  }, [sideMode, rightSel, leftSel, visibleRight]);

  /** A missing JOIN result is not a useful source-record preview. */
  const showingExplainSample =
    !!keyExplain &&
    !pairHypothetical &&
    sideProbe && keyExplain.result_match_count > 0 && matchesOnly;

  /** Pair map preview: same left explain sample, right cols overlaid. */
  const pairExplainPreview =
    pairHypothetical && !!keyExplain && leftSel != null && rightSel != null;

  const displayColumns = useMemo(() => {
    if ((showingExplainSample || pairExplainPreview) && keyExplain) {
      return keyExplain.result_columns.map((c) => ({
        name: c.name,
        type: c.type,
      })) as ColumnMetadata[];
    }
    return columns;
  }, [showingExplainSample, pairExplainPreview, keyExplain, columns]);

  const displayOrigins = useMemo(() => {
    if ((showingExplainSample || pairExplainPreview) && keyExplain) {
      return classifyJoinColumnOrigins(
        keyExplain.result_columns.map((c) => c.name),
        leftOn,
        parentLeftCols.map((c) => c.name),
        parentRightCols.map((c) => c.name),
      );
    }
    return columnOrigins;
  }, [
    showingExplainSample,
    pairExplainPreview,
    keyExplain,
    leftOn,
    parentLeftCols,
    parentRightCols,
    columnOrigins,
  ]);

  /** Result rows with no right-side partner (LEFT JOIN gaps). */
  const gapResultIndices = useMemo(() => {
    if (sideMode !== "probe") return [] as number[];
    const rightIdxs = columnOrigins
      .map((o, i) => (o === "right" ? i : -1))
      .filter((i) => i >= 0);
    const unmatchedLabels = keyLabelsFromSample(unmatchedLeft, leftOn);
    const out: number[] = [];
    rows.forEach((row, i) => {
      if (rightIdxs.length > 0) {
        const hasRight = rightIdxs.some((ci) => {
          const v = row[ci];
          if (v == null) return false;
          const s = String(v).trim();
          return s !== "" && s !== "∅";
        });
        if (!hasRight) out.push(i);
        return;
      }
      // Fallback before side schemas load: key still in unmatched-left sample.
      if (unmatchedLabels.size === 0) return;
      const label = keyValuesFromRow(row, columns, leftOn)
        .map((v) => cellStr(v))
        .join(" · ")
        .trim();
      if (label && unmatchedLabels.has(label)) out.push(i);
    });
    return out;
  }, [sideMode, columnOrigins, rows, unmatchedLeft, leftOn, columns]);

  /** Keep displayed positions separate from original preview row indices. */
  const displayResultIndices = useMemo(() => {
    const base = sideMode === "probe" ? gapResultIndices : rows.map((_, i) => i);
    if (!matchesOnly || !sideProbe || matchedIndices.length === 0) return base;
    const matched = new Set(matchedIndices);
    return base.filter((i) => matched.has(i));
  }, [sideMode, gapResultIndices, rows, matchesOnly, sideProbe, matchedIndices]);

  useEffect(() => {
    if (sideMode !== "probe" || showingExplainSample || pairExplainPreview) return;
    if (displayResultIndices.length > 0 && !displayResultIndices.includes(activeIndex)) {
      setActiveIndex(displayResultIndices[0]!);
    }
  }, [sideMode, showingExplainSample, pairExplainPreview, displayResultIndices, activeIndex]);

  const displayRows = useMemo(() => {
    if (pairExplainPreview && keyExplain && rightSel != null) {
      const explainCols = keyExplain.result_columns.map((c) => ({
        name: c.name,
        type: c.type,
      })) as ColumnMetadata[];
      return overlayRightOntoResultRows(
        keyExplain.result_rows,
        explainCols,
        displayOrigins,
        rightRows[rightSel]!,
        rightCols,
      );
    }
    if (showingExplainSample && keyExplain) {
      return keyExplain.result_rows;
    }
    const base = displayResultIndices.map((i) => rows[i]!);
    if (
      matchesOnly && sideProbe &&
      pairHypothetical &&
      rightSel != null &&
      rightRows[rightSel] &&
      columnOrigins.some((o) => o === "right")
    ) {
      return overlayRightOntoResultRows(
        base,
        columns,
        columnOrigins,
        rightRows[rightSel]!,
        rightCols,
      );
    }
    return base;
  }, [
    pairExplainPreview,
    showingExplainSample,
    keyExplain,
    matchesOnly,
    sideProbe,
    matchedIndices,
    rows,
    pairHypothetical,
    rightSel,
    rightRows,
    rightCols,
    columns,
    columnOrigins,
    displayOrigins,
    displayResultIndices,
  ]);

  const displayMatched = useMemo(() => {
    if (!sideProbe) return undefined;
    if ((showingExplainSample || pairExplainPreview) && keyExplain) {
      return keyExplain.result_rows.map((_, i) => i);
    }
    if (matchesOnly && matchedIndices.length > 0) {
      return displayRows.map((_, i) => i);
    }
    const matched = new Set(matchedIndices);
    return displayResultIndices.flatMap((original, i) => matched.has(original) ? [i] : []);
  }, [
    sideProbe,
    showingExplainSample,
    pairExplainPreview,
    keyExplain,
    matchesOnly,
    matchedIndices,
    displayRows,
    displayResultIndices,
  ]);

  const displayActive = useMemo(() => {
    if (showingExplainSample || pairExplainPreview) return 0;
    return displayResultIndices.indexOf(activeIndex);
  }, [
    showingExplainSample,
    pairExplainPreview,
    matchesOnly,
    matchedIndices,
    activeIndex,
    displayResultIndices,
  ]);

  // A selected LEFT/RIGHT pair must be inspectable even if the actual JOIN
  // produces zero rows. This is a *pair inspection*, not fabricated SQL output.
  // Only the real Mapping + query recompute can establish a successful JOIN.
  const selectionPreview = useMemo(() => {
    if (sideMode !== "probe") return null;
    if (pairMode && leftSel != null && rightSel != null) {
      const leftRow = leftRows[leftSel];
      const rightRow = rightRows[rightSel];
      if (!leftRow || !rightRow) return null;
      const lKey = keyValuesFromRow(leftRow, leftCols, leftOn);
      const rKey = keyValuesFromRow(rightRow, rightCols, rightOn);
      const leftReady = keyExplain && keysEqual(keyExplain.key_values, lKey);
      const rightReady = rightKeyExplain && keysEqual(rightKeyExplain.key_values, rKey);
      const detailLeftCols = leftReady ? keyExplain.left_columns : leftCols;
      const detailRightCols = rightReady ? rightKeyExplain.right_columns : rightCols;
      const leftPeers = leftReady && keyExplain.left_rows.length ? keyExplain.left_rows : [leftRow];
      const rightPeers = rightReady && rightKeyExplain.right_rows.length ? rightKeyExplain.right_rows : [rightRow];
      const base = pairPreview(detailLeftCols, leftPeers[0]!, leftOn, detailRightCols, rightPeers[0]!, rightOn);
      // Show affected source-row multiplicity (e.g. multiple months for one
      // product key) without claiming to have executed a rewritten SQL JOIN.
      // Cap Cartesian inspection to avoid exploding UI memory for nonunique RIGHT.
      const inspected: unknown[][] = [];
      for (const l of leftPeers) {
        for (const r of rightPeers) {
          inspected.push([...l, ...r]);
          if (inspected.length >= 200) break;
        }
        if (inspected.length >= 200) break;
      }
      return { ...base, rows: inspected };
    }
    if (pairMode || keyExplainLoading || keyExplain?.result_match_count !== 0) return null;
    if (leftSel != null && leftRows[leftSel]) {
      const key = keyValuesFromRow(leftRows[leftSel]!, leftCols, leftOn);
      const ready = keyExplain && keysEqual(keyExplain.key_values, key);
      const cols = ready ? keyExplain.left_columns : leftCols;
      const source = ready && keyExplain.left_rows.length ? keyExplain.left_rows : [leftRows[leftSel]!];
      const base = sourcePreview("left", cols, source[0]!, leftOn);
      return { ...base, rows: source };
    }
    if (rightSel != null && rightRows[rightSel]) {
      const key = keyValuesFromRow(rightRows[rightSel]!, rightCols, rightOn);
      const ready = rightKeyExplain && keysEqual(rightKeyExplain.key_values, key);
      const cols = ready ? rightKeyExplain.right_columns : rightCols;
      const source = ready && rightKeyExplain.right_rows.length ? rightKeyExplain.right_rows : [rightRows[rightSel]!];
      const base = sourcePreview("right", cols, source[0]!, rightOn);
      return { ...base, rows: source };
    }
    return null;
  }, [sideMode, pairHypothetical, pairMode, leftSel, rightSel, leftCols,
    rightCols, leftRows, rightRows, leftOn, rightOn, keyExplain,
    rightKeyExplain, keyExplainLoading]);

  const scrollToken = `${sideMode}|${activeIndex}|${linkedLeft.join(",")}|${linkedRight.join(",")}`;

  const leftListMode = leftKeyPage
    ? `${leftKeyPage.total_keys} unique ${sideMode === "probe" ? "unmatched " : ""}JOIN tuples · exact input count`
    : keyPageLoading ? "Loading key page…" : "Key page unavailable";
  const rightListMode = rightKeyPage
    ? `${rightKeyPage.total_keys} unique RIGHT JOIN tuples · exact input count`
    : keyPageLoading ? "Loading key page…" : "Key page unavailable";

  const autoLoadParents = shouldAutoLoadJoinParents(
    workspace,
    hostQueryId,
    joinStepIndex,
    prepareStatus,
  );
  const parentsPendingHint = samplesLoading
    ? "Loading parents…"
    : prepared
      ? "Prepared — click Show rows for parents"
      : autoLoadParents
        ? "Click Show rows for parents"
        : "Large join — Show rows or Load sides for parents";

  const leftEmpty =
    sideMode === "linked"
      ? samplesLoading
        ? "Loading left parents…"
        : samplesLoaded
          ? "Nothing on the left for this result row."
          : parentsPendingHint
      : joinDiagLoading
        ? "Looking for values that didn’t match…"
        : !joinDiag
          ? "Click Find gaps to list values that didn’t join."
          : searchLeft.trim()
            ? "No rows match the filter."
            : unmatchedLeft && unmatchedLeft.total_count === 0
              ? "Every left key found a match."
              : "No left gaps in this sample.";

  const rightEmpty =
    sideMode === "linked"
      ? samplesLoading
        ? "Loading right parents…"
        : samplesLoaded
          ? "Nothing on the right for this result row."
          : parentsPendingHint
      : joinDiagLoading
        ? "Looking for values that didn’t match…"
        : !joinDiag
          ? "Click Find gaps to list values that didn’t join."
          : searchRight.trim()
            ? "No rows match the filter."
            : unmatchedRight && unmatchedRight.total_count === 0
              ? "Use Suggest… to look for a right-side partner for the selected left key."
              : "No right gaps in this sample.";

  const leftStatus = useMemo(() => {
    if (!sideProbe) return null;
    if (pairMode) {
      return pairHypothetical
        ? `Pair preview · ${matchedIndices.length} left row(s)`
        : matchedIndices.length > 0
          ? `Pair → ${matchedIndices.length} in result`
          : "Pair not in result";
    }
    if (leftSel != null && keyExplain) {
      return `Full join · ${keyExplain.result_match_count} result · L${keyExplain.left_match_count}/R${keyExplain.right_match_count}`;
    }
    if (leftSel != null) {
      return keyExplainLoading ? "Explaining key…" : null;
    }
    return null;
  }, [
    sideProbe,
    pairMode,
    pairHypothetical,
    leftSel,
    matchedIndices,
    keyExplain,
    keyExplainLoading,
  ]);

  const rightStatus = useMemo(() => {
    if (!sideProbe) return null;
    if (pairMode) {
      return pairHypothetical
        ? `Pair preview · right → center`
        : matchedIndices.length > 0
          ? `Pair → ${matchedIndices.length} in result`
          : "Pair not in result";
    }
    if (rightSel != null && leftSel == null && keyExplain) {
      return `Full join · ${keyExplain.result_match_count} result · L${keyExplain.left_match_count}/R${keyExplain.right_match_count}`;
    }
    if (rightSel != null && leftSel == null) {
      return keyExplainLoading ? "Explaining key…" : null;
    }
    return null;
  }, [
    sideProbe,
    pairMode,
    pairHypothetical,
    rightSel,
    leftSel,
    matchedIndices,
    keyExplain,
    keyExplainLoading,
  ]);

  function keyLabelFor(side: JoinKeySide, rowIndex: number): string {
    const row = side === "left" ? leftRows[rowIndex] : rightRows[rowIndex];
    const cols = side === "left" ? leftCols : rightCols;
    const keys = side === "left" ? leftOn : rightOn;
    if (!row) return "";
    return keyValuesFromRow(row, cols, keys)
      .map((v) => cellStr(v))
      .join(" · ");
  }

  /** One string per Join ON column (same length/order). NULL/empty → "". */
  function keyValsFor(side: JoinKeySide, rowIndex: number): string[] {
    const row = side === "left" ? leftRows[rowIndex] : rightRows[rowIndex];
    const cols = side === "left" ? leftCols : rightCols;
    const keys = side === "left" ? leftOn : rightOn;
    if (!row) return [];
    return keyValuesFromRow(row, cols, keys).map((v) => {
      const s = cellStr(v);
      return s === "∅" ? "" : s;
    });
  }

  /** Keep the center result row on this join key after it leaves No match lists. */
  function pinCenterToFromKey(fromLabel: string) {
    const want = fromLabel.trim();
    if (!want) return;
    const idx = rows.findIndex((row) => {
      const label = keyValuesFromRow(row, columns, leftOn)
        .map((v) => cellStr(v))
        .join(" · ")
        .trim();
      return label === want;
    });
    if (idx >= 0) setActiveIndex(idx);
  }

  function emitMapKey(side: JoinKeySide, rowIndex: number) {
    if (!onMapKey) return;
    const vals = keyValsFor(side, rowIndex);
    if (!vals.some((v) => v.trim())) return;
    const fromLabel = vals
      .map((v) => v.trim() || "∅")
      .join(" · ");
    if (side === "left") pinCenterToFromKey(fromLabel);
    onMapKey(side, vals);
    const toast = `Opened mapping · ${fromLabel}`;
    setMapToast(toast);
    window.setTimeout(() => {
      setMapToast((cur) => (cur === toast ? null : cur));
    }, 3500);
  }

  /** Left unmatched → From, right unmatched → To / named output cells (ADR-0037). */
  function emitMapPair() {
    if (!onMapKey || leftSel == null || rightSel == null) return;
    const fromVals = keyValsFor("left", leftSel);
    const toVals = keyValsFor("right", rightSel);
    if (!fromVals.some((v) => v.trim()) || !toVals.some((v) => v.trim())) {
      return;
    }
    const fromLabel = fromVals.map((v) => v.trim() || "∅").join(" · ");
    if (leftOn.length > 1) {
      // The selection is one ordered, complete tuple. The scalar path loses
      // all RIGHT columns except the first one.
      const tuple = confirmTupleMapping(leftOn, rightOn, fromVals, toVals);
      if ("error" in tuple) {
        setKeyExplainError(tuple.error);
        return;
      }
      // Reuse the same Rust tuple plan and Apply bindings as Suggest Right.
      onMapKey("left", [fromVals[0]!], { tupleMapping: tuple });
    } else {
      // Single-key Mapping keeps the existing descriptive-cell enrichment.
      const row = rightRows[rightSel];
      const cellPatches =
        row && rightCols.length
          ? [
              rightCols
                .map((c, i) => ({
                  column: c.name,
                  value: String(row[i] ?? "").trim(),
                }))
                .filter((c) => c.column.trim() && c.value),
            ]
          : undefined;
      onMapKey("left", fromVals, {
        toValues: [toVals[0] ?? ""],
        fromParts: [fromVals],
        cellPatches,
      });
    }
    pinCenterToFromKey(fromLabel);
    const toast = `Opened mapping · ${fromLabel} → ${toVals.map((v) => v.trim() || "∅").join(" · ")}`;
    setMapToast(toast);
    window.setTimeout(() => {
      setMapToast((cur) => (cur === toast ? null : cur));
    }, 3500);
  }

  function openFindRight(parts: TupleParts | null | undefined) {
    if (!parts?.length) return;
    setFindRightOwner(findRightContext);
    setFindRightParts([...parts]);
  }

  function saveCandidateDraft() {
    if (!onMapKey || !activeCandidateDraft || sideMode !== "probe") return;
    // Sending to Mapping Editor does not discard proposals for other LEFTs.
    // Rust remains responsible for validation, conflicts and persistence.
    onMapKey("left", [activeCandidateDraft.fromParts[0]!], {
      fromParts: [activeCandidateDraft.fromParts],
      tupleMapping: activeCandidateDraft,
    });
  }

  function acceptFindRight(mapping: LensTupleMapping) {
    if (!onMapKey || findRightOwner !== findRightContext) return;
    const parts = mapping.fromParts;
    const fromLabel = parts.map(tupleCell).join(" · ");
    pinCenterToFromKey(fromLabel);
    onMapKey("left", [parts[0]!], {
      fromParts: [parts],
      tupleMapping: mapping,
    });
    const toast = `Opened mapping · ${fromLabel} → ${mapping.outputValues.map(tupleCell).join(" · ")}`;
    setMapToast(toast);
    window.setTimeout(() => {
      setMapToast((cur) => (cur === toast ? null : cur));
    }, 3500);
  }

  const pairFromLabel =
    pairMode && leftSel != null ? keyLabelFor("left", leftSel) : null;
  const pairToLabel =
    pairMode && rightSel != null ? keyLabelFor("right", rightSel) : null;
  const pairWorkflowStatus = (() => {
    if (!pairMode || leftSel == null || rightSel == null) return null;
    const from = keyValsFor("left", leftSel);
    const to = keyValsFor("right", rightSel);
    const entryExists = (workspace.key_maps ?? []).some(map => map.entries.some(entry =>
      JSON.stringify(entry.from_parts) === JSON.stringify(from) &&
      JSON.stringify(entry.output_values) === JSON.stringify(to)));
    if (!entryExists) return "Proposed" as const;
    const fromLabel = from.map(p => p.trim() || "∅").join(" · ");
    if (!mappedKeys.from.has(fromLabel)) return "Saved" as const;
    const rightVerified = keyExplain &&
      keysEqual(keyExplain.key_values, from) &&
      keyExplain.right_rows.some(row => keysEqual(
        keyValuesFromRow(row, keyExplain.right_columns, rightOn), to));
    if (rightVerified && keyExplain.result_match_count > 0 && !pairHypothetical) {
      return "Verified" as const; // a fresh Rust explain observed the specific RIGHT tuple
    }
    return "Applied" as const;
  })();

  const switchMode = (next: SideMode) => {
    if (next === sideMode) return;
    setSideMode(next);
    setLeftOffset(0);
    setRightOffset(0);
    setMatchesOnly(false);
    setSearchLeft("");
    setSearchRight("");
    setKeyExplain(null);
    setKeyBlame(null);
    setKeyExplainError(null);
    setLeftSel(null);
    setRightSel(null);
    setNearMissOpen(false);
  };

  // Small joins: auto-run diagnostics when entering Probe (manual for large).
  useEffect(() => {
    if (!enabled || sideMode !== "probe") return;
    if (!hostQueryId || joinStepIndex < 1) return;
    if (!onRunDiagnostics || joinDiag || joinDiagLoading) return;
    const id = `${hostQueryId}#${joinStepIndex}`;
    if (autoDiagAttemptedRef.current === id) return;
    if (
      !shouldAutoRunJoinDiagnostics(
        workspace,
        hostQueryId,
        joinStepIndex,
        prepareStatus,
      )
    ) {
      return;
    }
    autoDiagAttemptedRef.current = id;
    onRunDiagnostics();
  }, [
    enabled,
    sideMode,
    hostQueryId,
    joinStepIndex,
    workspace,
    prepareStatus,
    joinDiag,
    joinDiagLoading,
    onRunDiagnostics,
  ]);

  const dismissFirstUseHint = () => {
    setShowFirstUseHint(false);
    try {
      localStorage.setItem(FIRST_USE_HINT_KEY, "1");
    } catch {
      /* ignore */
    }
  };

  // Badge = full diagnostic totals (stable across mode switches). Probe lists
  // are samples (± mapped-key hide / search) — their length must not drive this.
  const unmatchedTotal =
    (joinDiag?.unmatched_left_count ?? 0) +
    (joinDiag?.unmatched_right_count ?? 0);

  const selectedProbeSide: JoinKeySide | null =
    sideMode === "probe"
      ? leftSel != null
        ? "left"
        : rightSel != null
          ? "right"
          : null
      : null;

  const selectedProbeIndex =
    selectedProbeSide === "left"
      ? leftSel
      : selectedProbeSide === "right"
        ? rightSel
        : null;

  const selectedKeyDisplay =
    selectedProbeSide != null && selectedProbeIndex != null
      ? keyLabelFor(selectedProbeSide, selectedProbeIndex)
      : null;

  /** Join key parts on the highlighted center result row (No match → Suggest). */
  const centerFromParts = useMemo(() => {
    const row = rows[activeIndex];
    if (!row || leftOn.length === 0) return null;
    // Aligned to leftOn — empty string for NULL (do not filter; Find Right uses column index).
    const vals = keyValuesFromRow(row, columns, leftOn).map((v) => {
      const s = cellStr(v);
      return s === "∅" ? "" : s;
    });
    return vals.some((v) => v.trim()) ? vals : null;
  }, [rows, activeIndex, columns, leftOn]);
  const centerFromKey = centerFromParts
    ? centerFromParts.map((v) => v.trim() || "∅").join(" · ")
    : null;

  const centerIsGap = gapResultIndices.includes(activeIndex);

  /** From already present in some project KeyMap (may or may not be Apply'd). */
  const centerInMap = useMemo(() => {
    if (!centerFromKey) return false;
    const want = centerFromKey.trim();
    for (const m of workspace.key_maps ?? []) {
      for (const e of m.entries) {
        if (mapEntryFromLabel(e) === want) return true;
      }
    }
    return false;
  }, [centerFromKey, workspace.key_maps]);

  const leftContextIndices = useMemo(() => {
    const row = rows[activeIndex];
    if (sideMode !== "probe" || !row || leftOn.length === 0) return EMPTY_SIDE_INDICES;
    const key = keyValuesFromRow(row, columns, leftOn);
    if (key.every((v) => v == null)) return EMPTY_SIDE_INDICES;
    return visibleLeft.filter((i) =>
      keysEqual(keyValuesFromRow(leftRows[i]!, leftCols, leftOn), key),
    );
  }, [sideMode, rows, activeIndex, columns, leftOn, visibleLeft, leftRows, leftCols]);

  // The LEFT source stays the same even when a RIGHT was selected. Previous
  // !pairMode guard lost the source and hid its saved draft while revisiting.
  const suggestFromParts = sideMode === "probe"
    ? leftSel != null
      ? keyValuesFromRow(leftRows[leftSel] ?? [], leftCols, leftOn).map((v) => v == null ? null : String(v))
      : !sideProbe && centerIsGap && rows[activeIndex]
        ? keyValuesFromRow(rows[activeIndex]!, columns, leftOn).map((v) => v == null ? null : String(v))
        : null
    : null;

  // Missing columns are not a selected NULL value: require every ordered key.
  const candidateSourceColumns = leftSel != null ? leftCols : columns;
  const candidateFromParts = suggestFromParts && leftOn.every((name) =>
    candidateSourceColumns.some((c) => fold(c.name) === fold(name))) ? suggestFromParts : null;
  // Scope excludes LEFT selection, pages, mode and current active result row.
  // Switching among LEFTs restores drafts; changing project/Join cannot leak one.
  const candidateDraftScope = JSON.stringify({
    projectIdentity, prepareContextRevision, hostQueryId, joinStepIndex,
    rightQueryId, leftOn, rightOn,
  });
  const currentDrafts = candidateDrafts?.scope === candidateDraftScope
    ? candidateDrafts.byLeft : null;
  const draftKey = (parts: readonly (string | null)[]) => JSON.stringify(parts);
  const activeCandidateDraft = candidateFromParts && currentDrafts
    ? currentDrafts[draftKey(candidateFromParts)] ?? null : null;
  const draftCount = Object.keys(currentDrafts ?? {}).length;
  function selectDraft(mapping: LensTupleMapping) {
    // Every proposal is keyed by the FULL ordered LEFT tuple; no label joining
    // ("a·bc" vs "ab·c"), no first-field collisions, no implicit acceptance.
    const key = draftKey(mapping.fromParts);
    setCandidateDrafts(prev => ({
      scope: candidateDraftScope,
      byLeft: { ...(prev?.scope === candidateDraftScope ? prev.byLeft : {}), [key]: mapping },
    }));
  }

  // Matching returns candidate JOIN keys, not RIGHT source records.
  // Fetch both original inputs by complete tuple before building a draft preview;
  // never invent descriptive RIGHT fields or reduce the center to key columns.
  const candidateDetailContext = activeCandidateDraft
    ? JSON.stringify({ candidateDraftScope, fromParts: activeCandidateDraft.fromParts,
      outputValues: activeCandidateDraft.outputValues,
      workspace, connections, sources, projectRef })
    : "";
  const [candidateDetail, setCandidateDetail] = useState<{
    context: string; loading: boolean; error: string | null;
    left: ExplainJoinKeyResult | null; right: ExplainJoinKeyResult | null;
  } | null>(null);
  const currentCandidateDetail = candidateDetail?.context === candidateDetailContext
    ? candidateDetail : null;
  useEffect(() => {
    if (!enabled || !activeCandidateDraft || sideMode !== "probe") return;
    let cancelled = false;
    const source = [...activeCandidateDraft.fromParts];
    const target = [...activeCandidateDraft.outputValues];
    setCandidateDetail({ context: candidateDetailContext, loading: true,
      error: null, left: null, right: null });
    const read = async (side: "left" | "right", parts: string[]) => {
      for (let attempt = 0; attempt < 4; attempt++) {
        if (cancelled) return null;
        try {
          return await explainJoinKey(workspace, hostQueryId, joinStepIndex,
            side, parts, connections, sources, projectRef);
        } catch (e) {
          if (cancelled) return null;
          if (!String(e).includes("Preview superseded.") || attempt === 3) throw e;
          await new Promise<void>(resolve => window.setTimeout(resolve, 100 * (attempt + 1)));
        }
      }
      return null;
    };
    // Serial calls: Rust Host has a single pending Analysis slot.
    void (async () => {
      try {
        const left = await read("left", source);
        if (cancelled || !left) return;
        const right = await read("right", target);
        if (cancelled || !right) return;
        if (!left.left_rows.length || !right.right_rows.length) {
          throw new Error("Selected tuple has no source rows; cannot construct a full preview.");
        }
        setCandidateDetail({ context: candidateDetailContext, loading: false,
          error: null, left, right });
      } catch (e) {
        if (!cancelled) setCandidateDetail({ context: candidateDetailContext,
          loading: false, error: String(e), left: null, right: null });
      }
    })();
    return () => { cancelled = true; };
    // Context includes all inputs, current project revision and the candidate.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [candidateDetailContext]);

  const candidatePreview = useMemo(() => {
    if (!activeCandidateDraft || sideMode !== "probe" || !currentCandidateDetail) return null;
    const { left, right, loading, error } = currentCandidateDetail;
    if (loading || error || !left || !right) return null;
    const base = pairPreview(left.left_columns, left.left_rows[0]!, leftOn,
      right.right_columns, right.right_rows[0]!, rightOn);
    const inspected: unknown[][] = [];
    for (const l of left.left_rows) {
      for (const r of right.right_rows) {
        inspected.push([...l, ...r]);
        if (inspected.length >= 200) break;
      }
      if (inspected.length >= 200) break;
    }
    return { ...base, rows: inspected };
  }, [activeCandidateDraft, sideMode, currentCandidateDetail, leftOn, rightOn]);


  const draftRightIndex = activeCandidateDraft
    ? rightRows.findIndex(row => keysEqual(row, activeCandidateDraft.outputValues)) : -1;

  const findRightContext = JSON.stringify({ enabled, workspace, hostQueryId, joinStepIndex,
    connections, sources, projectRef, leftOn, rightOn, activeIndex, leftSel, sideMode, rows, suggestFromParts });
  useEffect(() => {
    if (findRightOwner != null && findRightOwner !== findRightContext) {
      setFindRightParts(null);
      setFindRightOwner(null);
    }
  }, [findRightOwner, findRightContext]);

  const statusLine = (() => {
    if (sideMode === "linked") {
      return `Result row ${activeIndex + 1} of ${rows.length} · matching left/right rows highlighted`;
    }
    if (sideMode === "probe" && joinDiagLoading) {
      return "Finding gaps… Cancel in the toolbar if this takes too long";
    }
    if (sideMode === "probe" && !joinDiag && leftKeyPage) {
      return `${leftKeyPage.total_keys} unmatched LEFT keys from full inputs · choose one to inspect`;
    }
    if (sideMode === "probe" && !joinDiag) {
      return "Loading unmatched JOIN keys…";
    }
    if (!sideProbe) {
      if (centerFromKey && centerIsGap) {
        return centerInMap
          ? `Unmatched “${centerFromKey}” · in a mapping but still no join — Change… or Suggest…`
          : `Unmatched “${centerFromKey}” · Suggest… a right partner or Save mapping…`;
      }
      if (centerFromKey) {
        return `Joined “${centerFromKey}” · already has a right partner`;
      }
      return unmatchedTotal > 0
        ? `Pick a result row or a value on Left/Right (${unmatchedTotal} with no partner)`
        : "No gaps in this sample — keys already match";
    }
    if (pairMode && pairFromLabel && pairToLabel) {
      if (pairHypothetical) {
        return `Selected pair “${pairFromLabel}” → “${pairToLabel}” · not joined yet · save and apply Mapping, then recompute`;
      }
      const inResult =
        matchedIndices.length > 0
          ? `${matchedIndices.length} result row(s) (already equal)`
          : "not in the result yet";
      return `Pair “${pairFromLabel}” → “${pairToLabel}” · ${inResult}`;
    }
    if (keyBlame) return blameLabel(keyBlame);
    // Errors have their own prominent alert, never masquerade as status text.
    if (keyExplainError) return "Unable to inspect the selected value";
    if (keyExplainLoading) return "Checking this value…";
    if (keyExplain && selectedKeyDisplay) {
      return `“${selectedKeyDisplay}” · ${keyExplain.result_match_count} in result · left ${keyExplain.left_match_count} / right ${keyExplain.right_match_count}`;
    }
    if (selectedKeyDisplay) {
      return `Selected “${selectedKeyDisplay}” · pick a partner on the other side, or Suggest… / Save mapping…`;
    }
    return "Select a result row or a Left/Right value";
  })();

  const leftPanelLoading = keyPageLoading;
  const rightPanelLoading = keyPageLoading;

  const nearMissCount = nearMiss?.hypotheses.length ?? 0;
  const showNearMissChrome = nearMissOpen;

  // Stay mounted when disabled (Mapping tab open) so mode/selection survive.
  return (
    <div
      className={`relative flex h-full min-h-0 gap-2 p-1 ${enabled ? "" : "hidden"}`}
      aria-hidden={!enabled}
    >
      <SidePanel
        title="Left"
        mode={sideMode}
        columns={leftCols}
        rows={leftRows}
        visibleIndices={visibleLeft}
        keyNames={leftOn}
        loading={leftPanelLoading}
        draftLabelForRow={(index) => {
          const parts = keyValuesFromRow(leftRows[index] ?? [], leftCols, leftOn)
            .map(value => value == null ? null : String(value));
          const draft = currentDrafts?.[draftKey(parts)];
          return draft ? `→ ${draft.outputValues.map(tupleCell).join(" · ")} · proposed` : null;
        }}
        search={searchLeft}
        onSearch={(q) => { setSearchLeft(q); setLeftOffset(0); setLeftSel(null); }}
        rowCounts={leftKeyPage?.rows.map(r => r.source_rows)}
        pageNav={leftKeyPage ? { offset: leftOffset, limit: 50, total: leftKeyPage.total_keys,
          onPrevious: () => { setLeftOffset(v => Math.max(0,v-50)); setLeftSel(null); },
          onNext: () => { setLeftOffset(v => v+50); setLeftSel(null); } } : undefined}
        selectedIndex={leftSel}
        linkedIndices={linkedLeft}
        listModeLabel={leftListMode}
        statusHint={draftCount ? `${draftCount} proposed key pair(s) · not saved` : leftStatus}
        emptyHint={leftEmpty}
        scrollToken={`L:${scrollToken}`}
        contextIndices={leftContextIndices}
        selectedKeyLabel={
          leftSel != null ? keyLabelFor("left", leftSel) : null
        }
        onSelect={(index) => {
          // Change focus, not proposals. Each LEFT restores its own draft.
          if (sideMode === "probe") pinCenterToFromKey(keyLabelFor("left", index));
          setRightSel(null); // Never reuse the previous LEFT's current RIGHT.
          setLeftSel((prev) => (prev === index ? null : index));
        }}
        mapButtonLabel={pairMode ? "Save mapping…" : "Save mapping…"}
        onAddToMap={
          onMapKey && sideMode === "probe" && leftSel != null
            ? pairMode
              ? () => emitMapPair()
              : () => emitMapKey("left", leftSel)
            : undefined
        }
      />

      <div className="relative flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-lg border border-slate-800/80">
        {/* Layer 1: investigate modes + Suggest all action */}
        <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-slate-800/80 bg-[#071018]/95 px-2 py-2">
          <span className="text-[11px] font-semibold uppercase tracking-wide text-teal-300/90">
            Join Lens
          </span>
          <div
            className="flex overflow-hidden rounded border border-slate-700"
            role="group"
            aria-label="Investigate"
          >
            <button
              type="button"
              onClick={() => switchMode("linked")}
              title="Show all result rows; sides show parents of the active row"
              className={`px-2 py-1 text-[11px] ${
                sideMode === "linked"
                  ? "bg-teal-500/20 text-teal-200"
                  : "text-slate-500 hover:text-slate-300"
              }`}
            >
              All rows
            </button>
            <button
              type="button"
              onClick={() => switchMode("probe")}
              data-ui-anchor="join-lens-no-match"
              data-testid="join-lens-no-match"
              aria-pressed={sideMode === "probe"}
              title="Values that didn’t find a partner in the join"
              className={`${noMatchAccessory ? "outline outline-1 outline-teal-400 outline-offset-[-1px]" : ""} px-2 py-1 text-[11px] ${
                sideMode === "probe"
                  ? "bg-teal-500/20 text-teal-200"
                  : "text-slate-500 hover:text-slate-300"
              }`}
            >
              No match
              {unmatchedTotal > 0 && (
                <span className="ml-1 text-amber-300/90">·{unmatchedTotal}</span>
              )}
            </button>
          </div>
          {noMatchAccessory}
          {!onOpenMatching && <button
            type="button"
            disabled
            title="Matching workspace is unavailable in this context"
            className="rounded border border-slate-700 px-2 py-1 text-[11px] font-medium text-slate-400"
          >
            Find Matches
          </button>}
          {onOpenMatching && (
            <button
              type="button"
              data-testid="lens-open-matching"
              onClick={() =>
                onOpenMatching({
                  scope: "full",
                  hostQueryId,
                  joinStepIndex,
                  leftOn,
                  rightOn,
                  rightQueryId,
                  leftSourceQueryId: resolveLeftSourceQueryId(
                    workspace,
                    hostQueryId,
                    joinStepIndex,
                  ),
                  sourceColumns: (parentLeftCols.length
                    ? parentLeftCols
                    : probeLeftCols
                  ).map((c) => c.name),
                  targetColumns: (parentRightCols.length
                    ? parentRightCols
                    : probeRightCols
                  ).map((c) => c.name),
                })
              }
              title="Review bounded unmatched keys from the full JOIN input in Matching (not just selected Lens rows)"
              className="rounded border border-slate-700 px-2 py-1 text-[11px] font-medium text-slate-300 hover:border-teal-700/70 hover:text-teal-100"
            >
              Find Matches
            </button>
          )}
          <span
            className="min-w-0 flex-1 text-[11px] leading-snug text-slate-400"
            title={
              sideMode === "linked"
                ? "Which left/right rows built this result row?"
                : "Values that didn’t find a partner"
            }
          >
            {sideMode === "linked"
              ? "Where this result came from"
              : "Values that didn’t join"}
          </span>
        </div>

        {keyExplainError && (
          <div className="shrink-0 border-b border-rose-900/70 bg-rose-950/20 px-2 py-2" data-testid="join-lens-error">
            <ErrorBanner message={keyExplainError} onDismiss={() => setKeyExplainError(null)} />
          </div>
        )}

        {showFirstUseHint && (
          <div className="shrink-0 border-b border-teal-950/50 bg-teal-950/25 px-2 py-2 text-[11px] leading-relaxed text-teal-100/90">
            <div className="flex items-start justify-between gap-2">
              <ol className="list-decimal space-y-1 pl-3.5">
                <li>
                  <span className="font-semibold text-amber-200">
                    Find Matches
                  </span>{" "}
                  — current Lens fields, one batch →{" "}
                  <span className="font-semibold text-amber-200">
                    Write Mapping
                  </span>
                </li>
                <li>Advanced fields and constraints are available inside the same Matching tab.</li>
                <li>
                  <span className="font-semibold text-teal-200">No match</span> —
                  one key at a time if you prefer manual pick
                </li>
              </ol>
              <button
                type="button"
                onClick={dismissFirstUseHint}
                className="shrink-0 rounded border border-slate-700 px-2 py-1 text-[11px] text-slate-400 hover:text-slate-200"
              >
                Got it
              </button>
            </div>
          </div>
        )}

        {keyPageError && <div role="alert" className="shrink-0 border-b border-rose-800 bg-rose-950/40 px-2 py-1.5 text-xs text-rose-200">JOIN key catalog failed: {keyPageError}</div>}
        {mapToast && (
          <div className="shrink-0 border-b border-amber-900/40 bg-amber-950/30 px-2 py-1.5 text-[11px] text-amber-100/90">
            {mapToast}
          </div>
        )}

        <>
        {/* Layer 2: status */}
        <div className="min-h-6 shrink-0 border-b border-slate-800/60 bg-slate-950/50 px-2 py-1.5 text-[11px] leading-snug text-slate-400">
          {statusLine}
        </div>

        {/* Layer 3: secondary controls */}
        <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-slate-800/80 bg-[#071018]/80 px-2 py-1.5">
          <span className="text-[11px] text-teal-300/80" title="Result columns">
            result
          </span>
          <span className="text-[11px] text-sky-300/80" title="Left table">
            left
          </span>
          <span className="text-[11px] text-amber-300/80" title="Right table">
            right
          </span>
          <button
            type="button"
            disabled={prepareLoading}
            onClick={() => runPrepare(!!prepared)}
            className="rounded border border-slate-700 px-2 py-1 text-[11px] text-slate-300 hover:border-teal-800 hover:text-teal-200 disabled:opacity-40"
            title={
              prepared
                ? "Force rebuild prepared sides (picks up file/data changes)"
                : "Load left/right once so later checks reuse them (faster on big joins)"
            }
          >
            {prepareLoading
              ? "Loading sides…"
              : prepared
                ? "Reload sides"
                : "Load sides"}
          </button>
          {prepareHint && !prepareLoading && (
            <span className="text-[11px] text-slate-500">{prepareHint}</span>
          )}
          {(prepareLoading || joinDiagLoading) && (
            <div
              className="flex min-w-[10rem] max-w-xs flex-1 flex-col gap-0.5"
              role="status"
              aria-live="polite"
            >
              <div className="flex items-baseline justify-between gap-2 text-[11px] text-slate-400">
                <span className="truncate">
                  {prepareLoading
                    ? (preparePhase ?? "Loading sides…")
                    : "Finding gaps…"}
                </span>
                {prepareLoading && preparePct != null && (
                  <span className="shrink-0 font-mono text-slate-500">
                    {preparePct}%
                  </span>
                )}
              </div>
              <div className="h-1 overflow-hidden rounded-full bg-slate-800">
                <div
                  className={`h-full rounded-full bg-teal-400/90 ${
                    prepareLoading
                      ? "transition-[width] duration-300 ease-out"
                      : "op-progress-indeterminate w-1/3"
                  }`}
                  style={
                    prepareLoading
                      ? {
                          width: `${preparePct != null ? preparePct : 8}%`,
                        }
                      : undefined
                  }
                />
              </div>
            </div>
          )}
          {sideMode === "probe" &&
            !joinDiag &&
            !joinDiagLoading &&
            onRunDiagnostics && (
            <button
              type="button"
              onClick={() => {
                if (hostQueryId) {
                  autoDiagAttemptedRef.current = `${hostQueryId}#${joinStepIndex}`;
                }
                onRunDiagnostics();
              }}
              className="rounded border border-teal-800/70 px-2 py-1 text-[11px] text-teal-200 hover:bg-teal-500/10"
              title="List values that didn’t join — runs automatically on small joins"
            >
              Find gaps
            </button>
          )}
          {sideMode === "linked" && (
            <button
              type="button"
              disabled={samplesLoading}
              onClick={() => loadLinkedSamples({ reason: "manual" })}
              className="rounded border border-slate-700 px-2 py-1 text-[11px] text-slate-300 hover:border-teal-800 hover:text-teal-200 disabled:opacity-40"
              title={
                samplesError
                  ? "Retry loading left/right parent sample"
                  : autoLoadParents
                    ? "Reload left/right parent sample (auto on small joins)"
                    : "Load left/right parent sample for the active row"
              }
            >
              {samplesLoading
                ? "Loading rows…"
                : samplesError
                  ? "Retry"
                  : samplesLoaded
                    ? "Reload rows"
                    : "Show rows"}
            </button>
          )}
          {sideMode === "linked" && samplesError && !samplesLoading && (
            <span
              className="max-w-[14rem] truncate text-[11px] text-rose-300/90"
              title={samplesError}
            >
              {samplesError}
            </span>
          )}
          {(samplesLoading ||
            prepareLoading ||
            nearMissLoading ||
            joinDiagLoading) && (
            <button
              type="button"
              onClick={() => cancelHeavy()}
              className="rounded border border-amber-800/70 px-2 py-1 text-[11px] text-amber-200/90 hover:bg-amber-500/10"
            >
              Cancel
            </button>
          )}
          {sideProbe &&
            (keyExplain
              ? keyExplain.result_match_count > 0
              : matchedIndices.length > 0) && (
              <button
                type="button"
                onClick={() => setMatchesOnly((v) => !v)}
                className="rounded border border-slate-700 px-2 py-1 text-[11px] text-slate-400 hover:border-teal-800 hover:text-teal-200"
              >
                {matchesOnly || showingExplainSample
                  ? "Show all rows"
                  : "Matching only"}
              </button>
            )}
          {sideProbe && (
            <button
              type="button"
              onClick={() => {
                setLeftSel(null);
                setRightSel(null);
                setMatchesOnly(false);
                setKeyExplain(null);
                setKeyBlame(null);
                setKeyExplainError(null);
              }}
              className="rounded border border-slate-700 px-2 py-1 text-[11px] text-slate-500 hover:text-slate-300"
            >
              Clear selection
            </button>
          )}
          <button
            type="button"
            disabled={nearMissLoading}
            onClick={() => {
              if (!nearMiss && !nearMissLoading) {
                runNearMiss();
              } else {
                setNearMissOpen((v) => !v);
              }
            }}
            className="rounded border border-teal-800/70 px-2 py-1 text-[11px] font-medium text-teal-200/90 hover:bg-teal-500/10 disabled:opacity-40"
            title="Near-miss: try trim/case/zeros → insert NormalizeKey before Join"
          >
            {nearMissLoading
              ? "Checking cleanup…"
              : nearMiss
                ? `Clean up join keys · ${nearMissCount} · ${nearMissOpen ? "▾" : "▸"}`
                : "Clean up join keys…"}
          </button>
        </div>

        {showNearMissChrome && nearMissOpen && (
          <div className="shrink-0 space-y-1.5 border-b border-teal-950/60 bg-teal-950/20 px-2 py-2">
            <div className="text-[11px] font-semibold uppercase tracking-wide text-teal-400/85">
              Cleanup ideas
              <span className="ml-1.5 font-mono text-[10px] normal-case tracking-normal text-slate-500">
                NormalizeKey
              </span>
            </div>
            {(nearMiss?.hypotheses ?? []).slice(0, 3).map((h, i) => (
              <div
                key={i}
                className="flex flex-wrap items-center gap-1.5 text-[11px] text-slate-300"
              >
                <span className="font-mono text-teal-200/90">
                  {h.ops.join("→")}
                </span>
                <span className="text-slate-500">on {h.apply_on}</span>
                <span className="text-slate-500">Δ+{h.delta_matches}</span>
                {onApplyNearMiss && (
                  <button
                    type="button"
                    onClick={() => onApplyNearMiss(h)}
                    className="rounded border border-teal-800/80 px-1.5 py-0.5 text-[11px] text-teal-200 hover:bg-teal-500/10"
                  >
                    Apply cleanup
                  </button>
                )}
              </div>
            ))}
            {!nearMissLoading && nearMissCount === 0 && (
              <div className="text-[11px] text-slate-500">
                No trim/case/zeros cleanup would add matches on this Join
              </div>
            )}
          </div>
        )}

        {/* Key card: single side or L→R pair → Map */}
        {sideMode === "probe" && pairMode && pairFromLabel && pairToLabel && (
          <div className="shrink-0 border-b border-amber-950/40 bg-gradient-to-r from-amber-950/35 via-slate-950/40 to-amber-950/20 px-2 py-2">
            <div className="flex flex-wrap items-center gap-3">
              <div className="min-w-0 flex-1">
                <div className="text-[11px] uppercase tracking-wide text-amber-200/70">
                  Mapping · left → right
                </div>
                <div className="truncate font-mono text-xs text-amber-50">
                  {pairFromLabel}
                </div>
                <div className="truncate font-mono text-xs text-teal-100/90">
                  → {pairToLabel}
                </div>
              </div>
              {onMapKey && (
                <button
                  type="button"
                  data-testid="join-lens-save-pair"
                  onClick={() => emitMapPair()}
                  className="shrink-0 rounded border border-amber-600/80 bg-amber-500/25 px-3 py-1.5 text-[11px] font-semibold text-amber-50 hover:bg-amber-500/35"
                >
                  Save mapping…
                </button>
              )}
            </div>
          </div>
        )}
        {sideMode === "probe" &&
          !pairMode &&
          selectedProbeSide != null &&
          selectedProbeIndex != null && (
            <div className="shrink-0 border-b border-amber-950/40 bg-gradient-to-r from-amber-950/30 via-slate-950/40 to-slate-950/20 px-2 py-2">
              <div className="flex flex-wrap items-center gap-3">
                <div className="min-w-0 flex-1">
                  <div className="text-[11px] uppercase tracking-wide text-amber-200/70">
                    Selected · {selectedProbeSide}
                  </div>
                  <div className="truncate font-mono text-xs text-amber-50">
                    {selectedKeyDisplay || "∅"}
                  </div>
                  <div className="text-[11px] text-slate-500">
                    <span className="italic text-slate-600">
                      Pick a partner on the other side, or Suggest…
                    </span>
                  </div>
                </div>
                <div className="flex shrink-0 flex-wrap gap-1.5">
                  {onMapKey && (
                    <button
                      type="button"
                      onClick={() =>
                        emitMapKey(selectedProbeSide, selectedProbeIndex)
                      }
                      className="rounded border border-amber-600/80 bg-amber-500/25 px-3 py-1.5 text-[11px] font-semibold text-amber-50 hover:bg-amber-500/35"
                    >
                      Save mapping…
                    </button>
                  )}
                </div>
              </div>
            </div>
          )}

        {sideMode === "probe" && !sideProbe && onMapKey && (
          <div
            className={`flex min-h-[3.75rem] shrink-0 items-center border-b px-2 py-1.5 ${
              centerFromKey && centerIsGap
                ? "border-amber-950/40 bg-gradient-to-r from-amber-950/40 via-slate-950/40 to-slate-950/20"
                : centerFromKey
                  ? "border-teal-950/40 bg-gradient-to-r from-teal-950/35 via-slate-950/40 to-slate-950/20"
                  : "border-amber-950/40 bg-gradient-to-r from-amber-950/30 via-slate-950/40 to-slate-950/20"
            }`}
          >
            {centerFromKey && centerIsGap ? (
              <div className="flex min-w-0 flex-1 flex-wrap items-center gap-3">
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-1.5 text-[11px] uppercase tracking-wide text-amber-200/80">
                    Unmatched result row
                    {centerInMap && (
                      <span className="rounded bg-rose-500/20 px-1.5 py-0.5 text-[10px] normal-case tracking-normal text-rose-100">
                        in mapping · no join
                      </span>
                    )}
                  </div>
                  <div className="truncate font-mono text-xs text-amber-50">
                    {centerFromKey}
                  </div>
                  <div className="truncate text-[11px] text-slate-500">
                    {centerInMap
                      ? "Pair exists in a mapping but this Join still has no partner — Change… or Suggest…"
                      : "Suggest a right-side partner, or pick the same key on Left"}
                  </div>
                </div>
                <div className="flex shrink-0 flex-wrap gap-1.5">
                  <button
                    type="button"
                    onClick={() => {
                      pinCenterToFromKey(centerFromKey);
                      onMapKey("left", [centerFromKey]);
                      const toast = `Opened mapping · ${centerFromKey}`;
                      setMapToast(toast);
                      window.setTimeout(() => {
                        setMapToast((cur) => (cur === toast ? null : cur));
                      }, 3500);
                    }}
                    className="rounded border border-amber-600/80 bg-amber-500/25 px-3 py-1.5 text-[11px] font-semibold text-amber-50 hover:bg-amber-500/35"
                  >
                    {centerInMap ? "Change…" : "Save mapping…"}
                  </button>
                </div>
              </div>
            ) : centerFromKey ? (
              <div className="flex min-w-0 flex-1 flex-wrap items-center gap-3">
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-1.5 text-[11px] uppercase tracking-wide text-teal-200/80">
                    Joined result row
                    {centerInMap && (
                      <span className="rounded bg-teal-500/20 px-1.5 py-0.5 text-[10px] normal-case tracking-normal text-teal-100">
                        in mapping
                      </span>
                    )}
                  </div>
                  <div className="truncate font-mono text-xs text-teal-50">
                    {centerFromKey}
                  </div>
                  <div className="truncate text-[11px] text-slate-500">
                    Already has a right partner — pick an amber (unmatched) row
                    to map
                  </div>
                </div>
                {centerInMap && (
                  <button
                    type="button"
                    onClick={() => {
                      pinCenterToFromKey(centerFromKey);
                      onMapKey("left", [centerFromKey]);
                    }}
                    className="shrink-0 rounded border border-slate-600 px-3 py-1.5 text-[11px] text-slate-200 hover:border-teal-700 hover:text-teal-100"
                  >
                    Open mapping…
                  </button>
                )}
              </div>
            ) : unmatchedTotal > 0 ? (
              <div className="text-[11px] text-amber-100/80">
                Click an unmatched (amber) result row — Left highlights the same
                key → Suggest… on Right / Save mapping…
              </div>
            ) : null}
          </div>
        )}

        <div className="min-h-0 flex flex-1 flex-col">
          {selectionPreview && !activeCandidateDraft && (
            <div role="status" data-testid="join-lens-selection-preview"
              className="shrink-0 border-b border-amber-700/60 bg-amber-950/30 px-3 py-2 text-xs text-amber-100">
              {selectionPreview.kind === "pair"
                ? `${pairWorkflowStatus ?? "Proposed"} · LEFT → RIGHT tuple · ${selectionPreview.rows.length} inspected source-row pairs (max 200). This is not a fabricated SQL result. Saved → Apply → Recompute → Verify.`
                : `Selected ${selectionPreview.side.toUpperCase()} JOIN key · ${selectionPreview.rows.length} source rows in sample. Select the opposite side to preview a Mapping pair.`}
            </div>
          )}
          {candidatePreview && <div role="status" data-testid="join-lens-candidate-preview"
            className="shrink-0 border-b border-amber-700/60 bg-amber-950/30 px-3 py-2 text-xs text-amber-100">
            {currentCandidateDetail?.loading || !currentCandidateDetail
              ? "Loading complete LEFT and RIGHT source rows…"
              : currentCandidateDetail.error
                ? `Unable to inspect complete source rows: ${currentCandidateDetail.error}`
                : `Proposed LEFT → RIGHT tuple · ${candidatePreview?.rows.length ?? 0} inspected source-row pairs (bounded preview). Not saved, NOT an executed JOIN. Save mapping, Apply and Recompute to verify.`}
          </div>}
          <div className="min-h-0 flex-1">
            <PreviewTable
              columns={candidatePreview?.columns ?? selectionPreview?.columns ?? displayColumns}
              rows={candidatePreview?.rows ?? selectionPreview?.rows ?? displayRows}
              highlightKeys={candidatePreview?.highlightKeys ?? selectionPreview?.highlightKeys ?? leftOn}
              columnOrigins={candidatePreview?.origins ?? selectionPreview?.origins ?? displayOrigins}
              activeRowIndex={candidatePreview || selectionPreview ? 0 : displayActive}
              // No match: click sticks the row while the pointer moves to actions.
              selectOnHover={sideMode !== "probe"}
              onActiveRowChange={(i) => {
                if (candidatePreview || selectionPreview || showingExplainSample || pairExplainPreview) return;
                const next = displayResultIndices[i];
                if (next != null) setActiveIndex(next);
              }}
              matchedRowIndices={candidatePreview || selectionPreview ? undefined : displayMatched}
              gapRowIndices={
                candidatePreview || selectionPreview ? undefined :
                sideMode === "probe" && !showingExplainSample && !pairExplainPreview
                  ? displayRows.map((_, i) => i)
                  : undefined
              }
            />
          </div>
        </div>
          </>
      </div>

      <SidePanel
        title="Right"
        mode={sideMode}
        probeAccessory={sideMode === "probe" ? <div role="group" aria-label="Right panel view" className="flex gap-1">
          <button type="button" aria-pressed={rightView === "no-match"} onClick={() => setRightView("no-match")} className={`rounded border px-2 py-1 text-[11px] ${rightView === "no-match" ? "border-teal-600 bg-teal-500/20 text-teal-100" : "border-slate-700 text-slate-400"}`}>All RIGHT</button>
          <button type="button" aria-pressed={rightView === "candidates"} onClick={() => setRightView("candidates")} className={`rounded border px-2 py-1 text-[11px] ${rightView === "candidates" ? "border-teal-600 bg-teal-500/20 text-teal-100" : "border-slate-700 text-slate-400"}`}>Suggested</button>
        </div> : null}
        showProbeContent={sideMode === "probe" && rightView === "candidates"}
        probeContent={<JoinLensCandidates active={enabled && sideMode === "probe" && rightView === "candidates"}
          sourceParts={candidateFromParts} workspace={workspace} hostQueryId={hostQueryId} joinStepIndex={joinStepIndex}
          leftOn={leftOn} rightOn={rightOn} connections={connections} sources={sources} projectRef={projectRef}
          projectIdentity={projectIdentity} sessionContext={JSON.stringify([enabled, rightQueryId, forceProbeNonce, autoPrepareNonce])}
          selectedMapping={activeCandidateDraft}
          onSelectCandidate={(mapping) => {
            // Retain the choice for this LEFT even while selecting other LEFTs.
            setRightSel(null);
            selectDraft(mapping);
          }}
          onSaveCandidate={saveCandidateDraft} />}
        columns={rightCols}
        rows={rightRows}
        visibleIndices={visibleRight}
        keyNames={rightOn}
        loading={rightPanelLoading}
        search={searchRight}
        onSearch={(q) => { setSearchRight(q); setRightOffset(0); setRightSel(null); }}
        rowCounts={rightKeyPage?.rows.map(r => r.source_rows)}
        pageNav={rightKeyPage ? { offset: rightOffset, limit: 50, total: rightKeyPage.total_keys,
          onPrevious: () => { setRightOffset(v => Math.max(0,v-50)); setRightSel(null); },
          onNext: () => { setRightOffset(v => v+50); setRightSel(null); } } : undefined}
        selectedIndex={rightSel ?? (draftRightIndex >= 0 ? draftRightIndex : null)}
        linkedIndices={linkedRight}
        listModeLabel={rightListMode}
        statusHint={rightStatus}
        emptyHint={rightEmpty}
        scrollToken={`R:${scrollToken}`}
        suggestFromLabel={suggestFromParts?.map(tupleCell).join(" · ")}
        onFindRight={
          onMapKey && suggestFromParts
            ? () => openFindRight(suggestFromParts)
            : undefined
        }
        selectedKeyLabel={
          rightSel != null ? keyLabelFor("right", rightSel) : null
        }
        onSelect={(index) => {
          // A RIGHT selected through All RIGHT is also a persistent proposal
          // for the active LEFT, not an ephemeral global rightSel.
          const activeLeft = leftSel ?? leftContextIndices.find(i => visibleLeft.includes(i));
          if (sideMode === "probe" && activeLeft != null) {
            if (leftSel == null) setLeftSel(activeLeft);
            const from = keyValsFor("left", activeLeft);
            const to = keyValsFor("right", index);
            const validated = confirmTupleMapping(leftOn, rightOn, from, to);
            if ("error" in validated) {
              setKeyExplainError(validated.error);
              return;
            }
            selectDraft(validated);
          }
          setRightSel(index);
        }}
        mapButtonLabel="Save mapping…"
        onAddToMap={
          onMapKey && sideMode === "probe" && rightSel != null
            ? pairMode
              ? () => emitMapPair()
              : () => emitMapKey("right", rightSel)
            : undefined
        }
      />

      {findRightParts != null && findRightOwner === findRightContext && hostQueryId && (
        <FindRightDialog
          open
          fromParts={findRightParts}
          workspace={workspace}
          hostQueryId={hostQueryId}
          joinStepIndex={joinStepIndex}
          connections={connections}
          sources={sources}
          projectRef={projectRef}
          onClose={() => setFindRightParts(null)}
          onAccept={acceptFindRight}
        />
      )}
    </div>
  );
}

export const JoinLens = memo(JoinLensImpl);
